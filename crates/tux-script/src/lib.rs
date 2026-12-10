//! `libtux_script.so` — the interactive script engine.
//!
//! Handles: `ScriptStartRequested`, `ScriptAction`.
//! Emits: `ScriptView`, `ScriptOutput`, `ScriptProgress`, `ScriptEnded`.
//!
//! Besides running the script, a session keeps a log file of every install /
//! uninstall (see `logfile`) and follows the real progress of the commands
//! (see `progress`).
//!
//! Scripts are JSON files (see `tux_abi::script` and `DOCS/SCRIPTS_SYSTEM.md`).
//! One session runs at a time, on its own thread; the UI only renders the
//! screens the session publishes and reports button clicks.

mod addonscript;
mod clock;
mod eval;
mod logfile;
mod output;
mod progress;
mod runner;
mod session;

use crossbeam_channel::{unbounded, Sender};
use session::{Input, InputMsg, Mode, Session};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::script::load_all_for;
use tux_abi::sync::lock;
use tux_abi::{Bus, Message, Module};

pub struct ScriptModule {
    bus: Bus,
    busy: Arc<AtomicBool>,
    input: Arc<Mutex<Option<Sender<InputMsg>>>>,
}

impl Module for ScriptModule {
    fn create(bus: Bus) -> Self {
        ScriptModule { bus, busy: Arc::default(), input: Arc::default() }
    }

    fn on_message(&self, msg: Message) {
        match msg {
            Message::ScriptStartRequested { id } => self.start(id, Mode::Install, String::new()),
            Message::ScriptUpdateRequested { id, version } => self.start(id, Mode::Update, version),
            Message::ScriptUninstallRequested { id } => self.start(id, Mode::Uninstall, String::new()),
            Message::ScriptEvalRequested { id, confirmed } => {
                let bus = self.bus;
                thread::spawn(move || eval::run(bus, &id, confirmed));
            }
            Message::ScriptAction { seq, button, selected, checked, text } => {
                if let Some(tx) = lock(&self.input).as_ref() {
                    let _ = tx.send(InputMsg::Action(Input { seq, button, selected, checked, text }));
                }
            }
            Message::ScriptInputEdited { seq, text } => {
                if let Some(tx) = lock(&self.input).as_ref() {
                    let _ = tx.send(InputMsg::Edited { seq, text });
                }
            }
            _ => {}
        }
    }
}

impl ScriptModule {
    fn start(&self, id: String, mode: Mode, target_version: String) {
        if self.busy.swap(true, Ordering::SeqCst) {
            log::warn!("script {id}: another script is already running");
            return;
        }
        let (bus, busy, input_slot) = (self.bus, self.busy.clone(), self.input.clone());
        let spawned = thread::Builder::new().name(format!("script-{id}")).spawn({
            let id = id.clone();
            move || {
                // Re-read the files on every start: edits apply without a restart.
                let loaded = load_all_for(tux_prime_package_manager::detect_cached().kind)
                    .into_iter()
                    .find(|s| s.script.id == id);
                let (tx, rx) = unbounded();
                *lock(&input_slot) = Some(tx);

                let outcome = match loaded {
                    Some(loaded) => {
                        log::info!("starting script {id} ({})", loaded.path.display());
                        Session::new(bus, loaded, rx, mode, target_version).run()
                    }
                    None => {
                        log::warn!("script {id} not found or invalid");
                        Some(false)
                    }
                };
                *lock(&input_slot) = None;
                busy.store(false, Ordering::SeqCst); // before Ended: UI may start the next one
                if let Some(success) = outcome {
                    bus.publish(&Message::ScriptEnded { id, success });
                }
            }
        });
        if let Err(e) = spawned {
            log::error!("cannot start script thread: {e}");
            self.busy.store(false, Ordering::SeqCst);
        }
    }
}

tux_abi::export_module!(ScriptModule, "script");
