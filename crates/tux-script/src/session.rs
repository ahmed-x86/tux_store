//! One running script: a blocking state machine on its own thread.
//!
//! The session publishes a [`ScriptViewData`] for every screen and then waits
//! for the UI's [`Message::ScriptAction`] (matched by `seq`, so a stale click
//! on an old screen is ignored).

use crate::clock;
use crate::logfile::{self, LogFile};
use crate::output::Output;
use crate::runner::{run_check, run_visible};
use crossbeam_channel::Receiver;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tux_abi::receipt::{self, Receipt};
use tux_abi::script::{
    eval, interpolate, option_icon_key, skipped_var_name, Button, ButtonStyle, CheckStep, ChoiceStep, CommandSpec,
    DialogStep, FinishStep, InputKind, InputRules, LoadedScript, Mark, Origin, PathPickerStep, ProgressMode,
    RecordStep, RunStep, Step, TextInputStep, Tone, Vars,
};
use tux_abi::text::is_valid_package_name;
use tux_abi::{Bus, Message, ScriptButtonView, ScriptInputView, ScriptOptionView, ScriptViewData};

/// Protection against endless `goto` loops in a faulty script.
const MAX_HOPS: usize = 2_000;
const MAX_VAR_LEN: usize = 4_096;

pub struct Input {
    pub seq: u64,
    pub button: usize,
    /// The chosen option of a radio list.
    pub selected: Option<usize>,
    /// The ticked options of a check-box list.
    pub checked: Vec<usize>,
    /// What is in the text box of a `text_input` / `path_picker` screen.
    pub text: String,
}

/// What the UI sends while a screen is up: a button press, or — on a
/// text-input screen — the box's *current* text after an edit, so the engine
/// can re-validate it (rules + `validate` command) at once instead of
/// trusting a value picked or typed earlier.
pub enum InputMsg {
    Action(Input),
    Edited { seq: u64, text: String },
}

/// How waiting on a text-input screen ended: a button press, a re-judgement
/// of edited text (re-publish the screen with the new verdict), or shutdown.
enum CheckOutcome {
    Action(Input),
    Republish(String, String, bool),
    Shutdown,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Install,
    Update,
    Uninstall,
}

pub struct Session {
    bus: Bus,
    /// Console + log file: everything the commands print goes through here.
    out: Arc<Output>,
    mode: Mode,
    loaded: LoadedScript,
    vars: Vars,
    rx: Receiver<InputMsg>,
    seq: u64,
    /// Overall progress of the add-on, 0.0–1.0; never goes backwards.
    progress: f64,
    /// The newer version the page showed when the user pressed Update. Used
    /// when the flow finishes without capturing `installed_version` itself.
    target_version: String,
}

fn clip(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_string();
    }
    let mut cut = max;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s[..cut].to_string()
}

impl Session {
    pub fn new(bus: Bus, loaded: LoadedScript, rx: Receiver<InputMsg>, mode: Mode, target_version: String) -> Self {
        let mut vars = loaded.script.vars.clone();
        if matches!(mode, Mode::Uninstall | Mode::Update) {
            // Uninstall and update see what the install chose and recorded.
            // An update reuses those answers instead of asking them again.
            if let Some(r) = receipt::load(&loaded.script.id) {
                vars.extend(r.vars.clone());
                vars.extend(r.values.clone());
                if mode == Mode::Uninstall {
                    vars.insert("installed_version".into(), r.installed_version.clone());
                } else {
                    // The flow may capture the newly installed version in
                    // `installed_version`; keep the old one for comparison.
                    vars.insert("previous_version".into(), r.installed_version.clone());
                }
                vars.insert("recorded_packages".into(), r.packages.join(" "));
                vars.insert("recorded_files".into(), r.files.join("\n"));
            }
        }
        vars.insert("script_id".into(), loaded.script.id.clone());

        // The log of this run: `tux-store-<time>-<date>-<add-on name>.log`.
        let stamp = clock::now();
        let s = &loaded.script;
        let action = match mode {
            Mode::Install => "install",
            Mode::Update => "update",
            Mode::Uninstall => "uninstall",
        };
        let header = format!(
            "Tux Store {} — add-on log\nAdd-on  : {} ({})\nAction  : {}\nOrigin  : {}\nStarted : {}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            s.title,
            s.id,
            action,
            if loaded.origin == Origin::User { "user script" } else { "shipped with the store" },
            stamp.pretty(),
            "-".repeat(60),
        );
        let log = LogFile::new(tux_abi::paths::logs_dir(), &stamp, &logfile::safe_name(&s.title, &s.id), header);
        let out = Arc::new(Output::new(bus, log));
        Session { bus, out, mode, loaded, vars, rx, seq: 0, progress: 0.0, target_version }
    }

    /// Runs to completion. `Some(success)`, or `None` when the host shut down.
    /// Whatever happens, a log file is left behind if anything was run or failed.
    pub fn run(mut self) -> Option<bool> {
        let result = self.run_flow();
        let footer = format!(
            "{}\nFinished: {}",
            match result {
                Some(true) => "Result  : success",
                Some(false) => "Result  : not completed (failed or cancelled)",
                None => "Result  : interrupted (Tux Store was closed)",
            },
            clock::now().pretty()
        );
        if let Some(path) = self.out.finish(&footer) {
            log::info!("add-on log saved: {}", path.display());
            self.out.console(&format!("\n[log saved: {}]\n", path.display()));
        }
        result
    }

    fn run_flow(&mut self) -> Option<bool> {
        if self.loaded.origin == Origin::User && !self.trust_gate()? {
            return Some(false);
        }
        let mut cur = match self.mode {
            Mode::Install => self.loaded.script.start.clone(),
            Mode::Update => self
                .loaded
                .script
                .update
                .clone()
                .unwrap_or_else(|| self.loaded.script.start.clone()),
            Mode::Uninstall => match self.loaded.script.uninstall.clone() {
                Some(u) => u,
                None => return self.fail_screen("Cannot uninstall", "This add-on package has no uninstall flow."),
            },
        };
        for _ in 0..MAX_HOPS {
            let Some(step) = self.loaded.script.steps.get(&cur).cloned() else {
                return self.fail_screen("Script error", &format!("Unknown step “{cur}”."));
            };
            log::debug!("script {}: step {cur}", self.loaded.script.id);
            let next = match step {
                Step::Dialog(d) => {
                    if self.replaying() {
                        self.replay_dialog(&d)
                    } else {
                        self.dialog(&d)?
                    }
                }
                Step::Choice(c) => {
                    if self.replaying() {
                        self.replay_choice(&c)
                    } else {
                        self.choice(&c)?
                    }
                }
                Step::TextInput(t) => {
                    if self.replaying() {
                        self.replay_input(&t.title, t.store_as.as_str(), t.rules().skippable, t.default.as_deref(), &t.next)
                    } else {
                        self.text_input(&t)?
                    }
                }
                Step::PathPicker(p) => {
                    if self.replaying() {
                        self.replay_input(&p.title, p.store_as.as_str(), p.rules().skippable, p.default.as_deref(), &p.next)
                    } else {
                        self.path_picker(&p)?
                    }
                }
                Step::Check(c) => self.check(&c),
                Step::Run(r) => self.run_step(&r),
                Step::Branch(b) => {
                    let hit = b.cases.iter().find(|c| eval(&c.when, &self.vars));
                    Next::Goto(hit.map(|c| c.goto.clone()).unwrap_or(b.default))
                }
                Step::Set(s) => {
                    for (k, v) in &s.vars {
                        let v = interpolate(v, &self.vars);
                        self.vars.insert(k.clone(), clip(&v, MAX_VAR_LEN));
                    }
                    Next::Goto(s.next)
                }
                Step::Print(p) => {
                    // Goes to the terminal Tux Store was started from, at any log level.
                    eprintln!("[add-on {}] {}", self.loaded.script.id, self.txt(&p.text.joined()));
                    Next::Goto(p.next)
                }
                Step::Record(r) => match self.record(&r) {
                    Ok(()) => Next::Goto(r.next),
                    Err(e) => return self.fail_screen("Could not save the install record", &e),
                },
                Step::Finish(f) => return self.finish(&f),
            };
            match next {
                Next::Goto(s) => cur = s,
                Next::Exit => return Some(false),
                Next::Shutdown => return None,
            }
        }
        self.fail_screen("Script error", "The script looped too many times and was stopped.")
    }

    // ───────────────────────── screens ─────────────────────────

    fn txt(&self, s: &str) -> String {
        interpolate(s, &self.vars)
    }

    fn publish(&mut self, mut view: ScriptViewData) -> u64 {
        self.seq += 1;
        view.seq = self.seq;
        view.script_id = self.loaded.script.id.clone();
        view.script_title = self.loaded.script.title.clone();
        self.bus.publish(&Message::ScriptView { view });
        self.seq
    }

    fn base_view(&self, title: &str, message: &str, tone: Tone) -> ScriptViewData {
        let top = self.loaded.script.top_button.as_ref();
        ScriptViewData {
            script_id: String::new(),
            script_title: String::new(),
            seq: 0,
            title: self.txt(title),
            message: self.txt(message),
            tone,
            options: Vec::new(),
            preselected: None,
            multi: false,
            min_select: 0,
            buttons: Vec::new(),
            busy: false,
            link_label: top.map(|b| b.label.clone()).unwrap_or_default(),
            link_url: top.map(|b| b.url.clone()).unwrap_or_default(),
            input: None,
        }
    }

    /// `message` plus, when a log file exists, where it is.
    fn with_log_note(&self, message: &str) -> String {
        match self.out.log_path() {
            Some(p) => {
                let sep = if message.is_empty() { "" } else { "\n\n" };
                format!("{message}{sep}Log: {}", p.display())
            }
            None => message.to_string(),
        }
    }

    /// Wait for an action on screen `seq`; `None` = the host is shutting down.
    fn wait(&self, seq: u64) -> Option<Input> {
        loop {
            // Live edits only matter on a text-input screen (handled there);
            // anywhere else they are stale by definition — ignore them.
            if let InputMsg::Action(input) = self.rx.recv().ok()? {
                if input.seq == seq {
                    return Some(input);
                }
            }
        }
    }

    /// The "Skip" button of a `skippable` field, always right after Continue.
    fn skip_button_view() -> ScriptButtonView {
        ScriptButtonView { label: "Skip".into(), style: ButtonStyle::Secondary, needs_selection: false }
    }

    /// Record a field's answer: the value itself, plus — for a `skippable`
    /// field only — `<store_as>_skipped` = `"true"`/`"false"`, so later
    /// steps can branch on whether the user skipped it.
    fn store_answer(&mut self, store_as: &str, value: &str, skippable: bool, skipped: bool) {
        self.vars.insert(store_as.to_string(), clip(value, MAX_VAR_LEN));
        if skippable {
            self.vars.insert(skipped_var_name(store_as), if skipped { "true".into() } else { "false".into() });
        }
    }

    /// Run a field's `validate` command on one candidate value. `Ok` = the
    /// exit code was 0; `Err` is the message to show (the step's
    /// `error_validate`, else the command's first output line, else a
    /// built-in text). The candidate travels as environment data
    /// (`$TUX_VAR_<STORE_AS>`, `$TUX_VAR_VALUE`, `$TUX_VAR_INPUT_VALUE`)
    /// and `${store_as}` in `args` — never pasted into a shell line.
    fn run_validate(
        &self,
        cmd: &CommandSpec,
        error_validate: Option<&str>,
        store_as: &str,
        candidate: &str,
    ) -> Result<(), String> {
        let mut vars = self.vars.clone();
        vars.insert(store_as.to_string(), candidate.to_string());
        vars.insert("input_value".into(), candidate.to_string());
        vars.insert("value".into(), candidate.to_string());
        let out = match crate::addonscript::resolve(cmd, &self.loaded.path, &vars) {
            Ok(spec) => run_check(&spec, &vars),
            Err(e) => crate::runner::Outcome { code: -1, stdout: e, timed_out: false },
        };
        if out.code == 0 && !out.timed_out {
            return Ok(());
        }
        Err(match error_validate {
            Some(m) => interpolate(m, &vars),
            None => out
                .stdout
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| "The validation script rejected this value.".to_string()),
        })
    }

    /// Judge one candidate the way a Continue press would: blank-on-a-
    /// skippable field passes outright; otherwise the declarative rules and
    /// then the `validate` command (if any) must pass.
    fn check_candidate(
        &self,
        rules: &InputRules,
        validate: Option<&CommandSpec>,
        error_validate: Option<&str>,
        store_as: &str,
        candidate: &str,
    ) -> Result<(), String> {
        if rules.skippable && rules.is_blank(candidate) {
            return Ok(());
        }
        rules.validate(candidate)?;
        if let Some(cmd) = validate {
            self.run_validate(cmd, error_validate, store_as, candidate)?;
        }
        Ok(())
    }

    /// Wait for the next button press on screen `seq`, re-judging the current
    /// text whenever the box changes. Edits are drained to the *latest* one
    /// before judging, so a fast typist costs one validation run, not one
    /// per keystroke; anything still arriving afterwards is judged in the
    /// next round. The `validate` command runs here, on the new value —
    /// never again on the value from before the edit.
    #[allow(clippy::too_many_arguments)]
    fn recv_input(
        &self,
        seq: u64,
        rules: &InputRules,
        validate: Option<&CommandSpec>,
        error_validate: Option<&str>,
        store_as: &str,
        normalize: &dyn Fn(&str) -> String,
        kind_name: &str,
        view_title: &str,
    ) -> CheckOutcome {
        loop {
            match self.rx.recv() {
                Ok(InputMsg::Action(a)) if a.seq == seq => return CheckOutcome::Action(a),
                Ok(InputMsg::Action(_)) => continue,
                Err(_) => return CheckOutcome::Shutdown,
                Ok(InputMsg::Edited { seq: s, text }) if s == seq => {
                    // No `validate` command: the UI already checked the
                    // declarative rules live; nothing to round-trip.
                    let Some(cmd) = validate else { continue };
                    let mut candidate = normalize(&text);
                    while let Ok(m) = self.rx.try_recv() {
                        if let InputMsg::Edited { seq: s2, text: t2 } = m {
                            if s2 == seq {
                                candidate = normalize(&t2);
                            }
                        }
                        // A drained action belongs to the screen about to be
                        // re-published (new seq) — stale and dropped; the
                        // button was disabled while the value was unchecked.
                    }
                    return match self.check_candidate(rules, Some(cmd), error_validate, store_as, &candidate) {
                        Ok(()) => CheckOutcome::Republish(candidate, String::new(), true),
                        Err(e) => {
                            self.out.note(&format!("[{kind_name}] {view_title}: refused ({e})"));
                            CheckOutcome::Republish(candidate, e, false)
                        }
                    };
                }
                Ok(InputMsg::Edited { .. }) => continue,
            }
        }
    }

    fn busy_screen(&mut self, title: &str, message: &str) {
        let mut v = self.base_view(title, message, Tone::Info);
        v.busy = true;
        self.publish(v);
        self.bus.publish(&Message::ScriptProgress { fraction: self.progress, label: self.txt(title) });
    }

    fn button_views(&self, buttons: &[Button]) -> Vec<ScriptButtonView> {
        buttons
            .iter()
            .map(|b| ScriptButtonView { label: self.txt(&b.label), style: b.style, needs_selection: false })
            .collect()
    }

    fn press(&mut self, b: &Button) -> Next {
        for (k, v) in &b.set {
            let v = interpolate(v, &self.vars);
            self.vars.insert(k.clone(), clip(&v, MAX_VAR_LEN));
        }
        match (&b.goto, b.exit) {
            (Some(g), _) => Next::Goto(g.clone()),
            _ => Next::Exit,
        }
    }

    // ───────────────────────── update replay ─────────────────────────

    /// An update without an explicit `update` step replays the install flow:
    /// every question is answered from the install receipt instead of asking.
    fn replaying(&self) -> bool {
        self.mode == Mode::Update && self.loaded.script.update.is_none()
    }

    /// Continue through a dialog: its primary button, else the first button
    /// that goes somewhere (a "Cancel" that exits is only used when nothing
    /// else exists).
    fn replay_dialog(&mut self, d: &DialogStep) -> Next {
        let idx = d
            .buttons
            .iter()
            .position(|b| b.style == ButtonStyle::Primary && b.goto.is_some())
            .or_else(|| d.buttons.iter().position(|b| b.goto.is_some()))
            .unwrap_or(0);
        let Some(b) = d.buttons.get(idx).cloned() else {
            return Next::Exit;
        };
        self.out.note(&format!(
            "[update] {} → {} (install flow replay)",
            self.txt(&d.title),
            self.txt(&b.label)
        ));
        self.press(&b)
    }

    /// Replay a choice with the value saved in the receipt. A value that no
    /// longer exists falls back to `default`, then to the first option; a
    /// `multiple` choice keeps the saved values that still exist.
    fn replay_choice(&mut self, c: &ChoiceStep) -> Next {
        let visible: Vec<usize> = c
            .options
            .iter()
            .enumerate()
            .filter(|(_, o)| o.visible_if.as_ref().map_or(true, |w| eval(w, &self.vars)))
            .map(|(i, _)| i)
            .collect();
        let title = self.txt(&c.title);
        let saved = self.vars.get(&c.store_as).cloned().unwrap_or_default();
        let skipped = self.vars.get(&skipped_var_name(&c.store_as)).is_some_and(|v| v == "true");

        if c.skippable && (skipped || saved.is_empty()) {
            self.store_answer(&c.store_as, "", true, true);
            self.out.note(&format!("[update] {title}: {} skipped (saved answer)", c.store_as));
            return Next::Goto(c.next.clone());
        }

        if c.multiple {
            let mut wanted: Vec<String> = saved.split_whitespace().map(str::to_string).collect();
            if wanted.is_empty() {
                if let Some(d) = &c.default {
                    wanted = self.txt(d).split_whitespace().map(str::to_string).collect();
                }
            }
            let mut picked: Vec<usize> = visible
                .iter()
                .copied()
                .filter(|&i| wanted.iter().any(|w| *w == c.options[i].value))
                .collect();
            // A saved selection can be smaller than `min_select` (an option
            // was removed): add the first remaining options so the replay can
            // go on, exactly as a fresh install would have to.
            if (picked.len() as u32) < c.min_select {
                for &i in &visible {
                    if !picked.contains(&i) {
                        picked.push(i);
                        if picked.len() as u32 >= c.min_select {
                            break;
                        }
                    }
                }
            }
            let joined = picked
                .iter()
                .map(|&i| c.options[i].value.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            self.store_answer(&c.store_as, &joined, c.skippable, joined.is_empty());
            for &i in &picked {
                for (k, v) in &c.options[i].set {
                    let v = interpolate(v, &self.vars);
                    self.vars.insert(k.clone(), clip(&v, MAX_VAR_LEN));
                }
            }
            self.out.note(&format!("[update] {title}: {} = {joined:?} (saved answer)", c.store_as));
            return Next::Goto(c.next.clone());
        }

        let default = c.default.as_ref().map(|d| self.txt(d));
        let picked = visible
            .iter()
            .copied()
            .find(|&i| c.options[i].value == saved)
            .or_else(|| {
                default
                    .as_deref()
                    .and_then(|d| visible.iter().copied().find(|&i| c.options[i].value == d))
            })
            .or_else(|| visible.first().copied());
        let Some(i) = picked else {
            self.store_answer(&c.store_as, "", c.skippable, c.skippable);
            self.out.note(&format!("[update] {title}: no option left, continuing"));
            return Next::Goto(c.next.clone());
        };
        let opt = c.options[i].clone();
        self.store_answer(&c.store_as, &opt.value, c.skippable, false);
        for (k, v) in &opt.set {
            let v = interpolate(v, &self.vars);
            self.vars.insert(k.clone(), clip(&v, MAX_VAR_LEN));
        }
        self.out.note(&format!("[update] {title}: {} = {:?} (saved answer)", c.store_as, opt.value));
        Next::Goto(opt.goto.clone().unwrap_or_else(|| c.next.clone()))
    }

    /// Replay a text or path field with the answer saved in the receipt.
    fn replay_input(&mut self, title: &str, store_as: &str, skippable: bool, default: Option<&str>, next: &str) -> Next {
        let title = self.txt(title);
        let saved = self.vars.get(store_as).cloned();
        let skipped = self.vars.get(&skipped_var_name(store_as)).is_some_and(|v| v == "true");
        let value = match saved.as_deref() {
            Some(v) if !v.is_empty() && !skipped => v.to_string(),
            Some(_) if skippable => {
                self.store_answer(store_as, "", true, true);
                self.out.note(&format!("[update] {title}: {store_as} skipped (saved answer)"));
                return Next::Goto(next.to_string());
            }
            _ => default.map(|d| self.txt(d)).unwrap_or_default(),
        };
        if value.is_empty() && skippable {
            self.store_answer(store_as, "", true, true);
            self.out.note(&format!("[update] {title}: {store_as} skipped (saved answer)"));
        } else {
            self.store_answer(store_as, &value, skippable, false);
            self.out.note(&format!("[update] {title}: {store_as} = {value:?} (saved answer)"));
        }
        Next::Goto(next.to_string())
    }

    fn dialog(&mut self, d: &DialogStep) -> Option<Next> {
        let mut v = self.base_view(&d.title, &d.message.joined(), d.tone);
        if d.tone == Tone::Error {
            // A failure screen: keep a log of it and say where it is.
            self.out.note(&format!("[error] {}: {}", v.title, v.message));
            self.out.ensure_log();
            v.message = self.with_log_note(&v.message);
        }
        v.buttons = self.button_views(&d.buttons);
        let title = v.title.clone();
        let seq = self.publish(v);
        loop {
            let input = self.wait(seq)?;
            if let Some(b) = d.buttons.get(input.button) {
                let b = b.clone();
                self.out.note(&format!("[button] {title} → {}", self.txt(&b.label)));
                return Some(self.press(&b));
            }
        }
    }

    fn choice(&mut self, c: &ChoiceStep) -> Option<Next> {
        // visible options, remembering their index in the definition
        let visible: Vec<usize> = c
            .options
            .iter()
            .enumerate()
            .filter(|(_, o)| o.visible_if.as_ref().map_or(true, |w| eval(w, &self.vars)))
            .map(|(i, _)| i)
            .collect();
        // a `multiple` choice may start with some boxes ticked: `default` lists their values
        let ticked: Vec<String> = match (&c.default, c.multiple) {
            (Some(d), true) => self.txt(d).split_whitespace().map(str::to_string).collect(),
            _ => Vec::new(),
        };
        let script_id = self.loaded.script.id.clone();
        let options: Vec<ScriptOptionView> = visible
            .iter()
            .map(|&i| {
                let o = &c.options[i];
                let mut hint = self.txt(&o.hint.joined());
                for n in o.notes.iter().filter(|n| n.when.as_ref().map_or(true, |w| eval(w, &self.vars))) {
                    if !hint.is_empty() {
                        hint.push('\n');
                    }
                    hint.push_str(&self.txt(&n.text));
                }
                ScriptOptionView {
                    label: self.txt(&o.label),
                    hint,
                    icon: o.icon.as_ref().map(|ic| option_icon_key(&script_id, ic)).unwrap_or_default(),
                    checked: ticked.iter().any(|t| *t == o.value),
                }
            })
            .collect();
        let preselected = match (&c.default, c.multiple) {
            (Some(d), false) => {
                let d = self.txt(d);
                visible.iter().position(|&i| c.options[i].value == d)
            }
            _ => None,
        };

        let mut v = self.base_view(&c.title, &c.message.joined(), c.tone);
        v.options = options;
        v.preselected = preselected;
        v.multi = c.multiple;
        v.min_select = c.min_select;
        v.buttons.push(ScriptButtonView {
            label: self.txt(c.continue_label.as_deref().unwrap_or("Continue")),
            style: ButtonStyle::Primary,
            needs_selection: true,
        });
        if c.skippable {
            v.buttons.push(Self::skip_button_view());
        }
        v.buttons.extend(self.button_views(&c.buttons));
        let title = v.title.clone();
        let seq = self.publish(v);
        // Button layout: 0 = Continue, 1 = Skip (skippable fields only),
        // then the step's own buttons.
        let extra_offset = 1 + usize::from(c.skippable);
        loop {
            let input = self.wait(seq)?;
            if c.skippable && input.button == 1 {
                self.store_answer(&c.store_as, "", true, true);
                self.out.note(&format!("[choice] {title}: {} skipped", c.store_as));
                return Some(Next::Goto(c.next.clone()));
            }
            if input.button == 0 {
                if c.multiple {
                    // the ticked boxes, in the order of the options, each once
                    let mut picked: Vec<usize> = input.checked.iter().copied().filter(|&n| n < visible.len()).collect();
                    picked.sort_unstable();
                    picked.dedup();
                    if (picked.len() as u32) < c.min_select {
                        continue; // not enough ticked: ignore
                    }
                    let opts: Vec<_> = picked.iter().map(|&n| c.options[visible[n]].clone()).collect();
                    let joined = opts.iter().map(|o| o.value.as_str()).collect::<Vec<_>>().join(" ");
                    self.store_answer(&c.store_as, &joined, c.skippable, false);
                    for o in &opts {
                        for (k, val) in &o.set {
                            let val = interpolate(val, &self.vars);
                            self.vars.insert(k.clone(), clip(&val, MAX_VAR_LEN));
                        }
                    }
                    self.out.note(&format!("[choice] {title}: {} = {joined:?}", c.store_as));
                    return Some(Next::Goto(c.next.clone()));
                }
                let Some(opt) = input.selected.and_then(|s| visible.get(s)).map(|&i| c.options[i].clone()) else {
                    continue; // nothing selected: ignore
                };
                self.store_answer(&c.store_as, &opt.value.clone(), c.skippable, false);
                for (k, val) in &opt.set {
                    let val = interpolate(val, &self.vars);
                    self.vars.insert(k.clone(), clip(&val, MAX_VAR_LEN));
                }
                self.out.note(&format!("[choice] {title}: {} = {:?}", c.store_as, opt.value));
                return Some(Next::Goto(opt.goto.clone().unwrap_or_else(|| c.next.clone())));
            }
            if let Some(b) = input.button.checked_sub(extra_offset).and_then(|i| c.buttons.get(i)) {
                let b = b.clone();
                self.out.note(&format!("[button] {title} → {}", self.txt(&b.label)));
                return Some(self.press(&b));
            }
        }
    }

    fn text_input(&mut self, t: &TextInputStep) -> Option<Next> {
        self.input_step(
            &t.title,
            &t.message.joined(),
            t.tone,
            &t.rules(),
            t.default.as_deref(),
            t.placeholder.as_deref(),
            t.validate.as_ref(),
            t.error_validate.as_deref(),
            &t.store_as,
            &t.next,
            t.continue_label.as_deref(),
            &t.buttons,
        )
    }

    fn path_picker(&mut self, p: &PathPickerStep) -> Option<Next> {
        self.input_step(
            &p.title,
            &p.message.joined(),
            p.tone,
            &p.rules(),
            p.default.as_deref(),
            p.placeholder.as_deref(),
            p.validate.as_ref(),
            p.error_validate.as_deref(),
            &p.store_as,
            &p.next,
            p.continue_label.as_deref(),
            &p.buttons,
        )
    }

    /// Shared screen of `text_input` and `path_picker`: a text box, the
    /// declarative [`InputRules`] checked on every attempt (the UI checks them
    /// while typing; the engine is the authority and shows the refusal under
    /// the box, keeping what was typed), then the optional `validate`
    /// command — a silent check in the `check` step's sense (exit 0 =
    /// accepted, never root), with the candidate as `$TUX_VAR_<STORE_AS>`
    /// and `$TUX_VAR_VALUE` so it can never be pasted into a shell line.
    #[allow(clippy::too_many_arguments)]
    fn input_step(
        &mut self,
        title: &str,
        message: &str,
        tone: Tone,
        rules: &InputRules,
        default: Option<&str>,
        placeholder: Option<&str>,
        validate: Option<&CommandSpec>,
        error_validate: Option<&str>,
        store_as: &str,
        next: &str,
        continue_label: Option<&str>,
        buttons: &[Button],
    ) -> Option<Next> {
        let kind_name = if rules.kind == InputKind::Path { "path_picker" } else { "text_input" };
        let normalize = |raw: &str| -> String {
            if rules.kind == InputKind::Path {
                raw.trim().to_string()
            } else {
                raw.to_string()
            }
        };
        let mut value = default.map(|d| self.txt(d)).unwrap_or_default();
        let mut error = String::new();
        // The `validate` command has accepted exactly this value (no command
        // = trivially verified). Any edit clears it until the engine checks
        // the new text — Continue is gated on the *current* value, never on
        // one picked or typed earlier.
        let mut verified = validate.is_none();
        let mut verified_value: Option<String> = None;
        // Button layout: 0 = Continue, 1 = Skip (skippable fields only),
        // then the step's own buttons.
        let extra_offset = 1 + usize::from(rules.skippable);
        'publish: loop {
            let mut v = self.base_view(title, message, tone);
            let view_title = v.title.clone();
            v.input = Some(ScriptInputView {
                rules: rules.clone(),
                value: value.clone(),
                placeholder: placeholder.map(|p| self.txt(p)).unwrap_or_default(),
                error: error.clone(),
                has_validate: validate.is_some(),
                verified,
            });
            v.buttons.push(ScriptButtonView {
                label: self.txt(continue_label.unwrap_or("Continue")),
                style: ButtonStyle::Primary,
                needs_selection: true,
            });
            if rules.skippable {
                v.buttons.push(Self::skip_button_view());
            }
            v.buttons.extend(self.button_views(buttons));
            let seq = self.publish(v);
            let input = match self.recv_input(seq, rules, validate, error_validate, store_as, &normalize, &kind_name, &view_title) {
                // The box was edited and re-judged: show the fresh verdict.
                CheckOutcome::Republish(new_value, new_error, ok) => {
                    value = new_value;
                    error = new_error;
                    verified = ok;
                    verified_value = if ok { Some(value.clone()) } else { None };
                    continue 'publish;
                }
                CheckOutcome::Action(a) => a,
                CheckOutcome::Shutdown => return None,
            };
            if rules.skippable && input.button == 1 {
                self.store_answer(store_as, "", true, true);
                self.out.note(&format!("[{kind_name}] {view_title}: {store_as} skipped"));
                return Some(Next::Goto(next.to_string()));
            }
            if input.button == 0 {
                let candidate = normalize(&input.text);
                if rules.skippable && rules.is_blank(&candidate) {
                    self.store_answer(store_as, "", true, true);
                    self.out.note(&format!("[{kind_name}] {view_title}: {store_as} skipped (left empty)"));
                    return Some(Next::Goto(next.to_string()));
                }
                if let Err(e) = rules.validate(&candidate) {
                    self.out.note(&format!("[{kind_name}] {view_title}: refused ({e})"));
                    value = candidate;
                    verified = false;
                    verified_value = None;
                    error = e;
                    continue 'publish;
                }
                if let Some(cmd) = validate {
                    let already = verified && verified_value.as_deref() == Some(candidate.as_str());
                    if !already {
                        let label = if cmd.label.is_empty() {
                            "Checking…".to_string()
                        } else {
                            self.txt(&cmd.label)
                        };
                        self.busy_screen(&label, "");
                        if let Err(e) = self.run_validate(cmd, error_validate, store_as, &candidate) {
                            self.out.note(&format!("[{kind_name}] {view_title}: validation script refused it ({e})"));
                            value = candidate;
                            verified = false;
                            verified_value = None;
                            error = e;
                            continue 'publish;
                        }
                    }
                }
                self.store_answer(store_as, &candidate, rules.skippable, false);
                self.out.note(&format!("[{kind_name}] {view_title}: {store_as} = {candidate:?}"));
                return Some(Next::Goto(next.to_string()));
            }
            if let Some(b) = input.button.checked_sub(extra_offset).and_then(|i| buttons.get(i)) {
                let b = b.clone();
                self.out.note(&format!("[button] {view_title} → {}", self.txt(&b.label)));
                return Some(self.press(&b));
            }
        }
    }

    fn finish(&mut self, f: &FinishStep) -> Option<bool> {
        if f.success {
            if let Some(mark) = f.mark {
                if let Err(e) = self.apply_mark(mark) {
                    return self.fail_screen("Could not update the install record", &e);
                }
            }
        }
        let tone = if f.success { Tone::Success } else { Tone::Error };
        if f.success {
            self.progress = 1.0;
            self.bus.publish(&Message::ScriptProgress { fraction: 1.0, label: String::new() });
        }
        let mut v = self.base_view(&f.title, &f.message.joined(), tone);
        self.out.note(&format!("[finish] {} ({})", v.title, if f.success { "success" } else { "failure" }));
        if !f.success {
            self.out.ensure_log();
        }
        v.message = self.with_log_note(&v.message);
        v.buttons = vec![ScriptButtonView {
            label: self.txt(f.button.as_deref().unwrap_or("Close")),
            style: ButtonStyle::Primary,
            needs_selection: false,
        }];
        let seq = self.publish(v);
        self.wait(seq)?;
        Some(f.success)
    }

    // ───────────────────────── install record ─────────────────────────

    /// The record of this add-on, or a fresh one.
    fn receipt(&self) -> Receipt {
        let s = &self.loaded.script;
        receipt::load(&s.id).unwrap_or_else(|| Receipt { id: s.id.clone(), title: s.title.clone(), ..Default::default() })
    }

    /// Variables worth keeping: the user's choices, not engine bookkeeping.
    fn snapshot_vars(&self) -> Vars {
        self.vars
            .iter()
            .filter(|(k, _)| {
                !k.starts_with("last_")
                    && !k.starts_with("recorded_")
                    && k.as_str() != "script_id"
                    && k.as_str() != "installed_version"
                    && k.as_str() != "previous_version"
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// The version this run installed, when it is known: the variable a
    /// `check` captured, else the script's written `version`, else the newer
    /// version the page sent with the update request.
    fn known_installed_version(&self) -> Option<String> {
        if let Some(v) = self.vars.get("installed_version").map(|v| v.trim()).filter(|v| !v.is_empty()) {
            return Some(v.to_string());
        }
        let written = self.loaded.script.version.fixed();
        if !written.trim().is_empty() {
            return Some(written);
        }
        let target = self.target_version.trim();
        (!target.is_empty()).then(|| target.to_string())
    }

    fn record(&mut self, r: &RecordStep) -> Result<(), String> {
        let mut rc = self.receipt();
        rc.title = self.loaded.script.title.clone();
        for (k, v) in &r.set {
            let v = clip(&interpolate(v, &self.vars), MAX_VAR_LEN);
            self.vars.insert(k.clone(), v.clone());
            rc.values.insert(k.clone(), v);
        }
        // After `set`: a step may store `installed_version` there.
        if let Some(v) = self.known_installed_version() {
            rc.installed_version = v;
        }
        for p in &r.packages {
            for word in interpolate(p, &self.vars).split_whitespace() {
                if !is_valid_package_name(word) {
                    return Err(format!("“{word}” is not a valid package name."));
                }
                if !rc.packages.iter().any(|x| x == word) {
                    rc.packages.push(word.to_string());
                }
            }
        }
        let home = tux_abi::paths::home();
        for f in &r.files {
            let raw = interpolate(f, &self.vars);
            let clean = receipt::clean_recorded_path(&raw, &home).ok_or_else(|| format!("“{raw}” is not a usable absolute path."))?;
            if !rc.files.contains(&clean) {
                rc.files.push(clean);
            }
        }
        rc.vars = self.snapshot_vars();
        rc.script_version = self.loaded.script.version.fixed();
        receipt::save(&rc).map_err(|e| e.to_string())
    }

    fn apply_mark(&mut self, mark: Mark) -> Result<(), String> {
        match mark {
            Mark::Installed => {
                let mut rc = self.receipt();
                rc.title = self.loaded.script.title.clone();
                rc.complete = true;
                rc.installed_at = receipt::now();
                rc.script_version = self.loaded.script.version.fixed();
                // Never erase a version we already knew with an empty one.
                if let Some(v) = self.known_installed_version() {
                    rc.installed_version = v;
                }
                rc.vars = self.snapshot_vars();
                receipt::save(&rc).map_err(|e| e.to_string())
            }
            Mark::Uninstalled => receipt::remove(&self.loaded.script.id).map_err(|e| e.to_string()),
        }
    }

    /// A one-button error screen that ends the script.
    fn fail_screen(&mut self, title: &str, message: &str) -> Option<bool> {
        let mut v = self.base_view(title, message, Tone::Error);
        self.out.note(&format!("[error] {}: {}", v.title, v.message));
        self.out.ensure_log();
        v.message = self.with_log_note(&v.message);
        v.buttons = vec![ScriptButtonView { label: "Close".into(), style: ButtonStyle::Primary, needs_selection: false }];
        let seq = self.publish(v);
        self.wait(seq)?;
        Some(false)
    }

    /// Scripts from the user's own config directory are not vetted by the
    /// distribution: say what is about to happen and ask first.
    fn trust_gate(&mut self) -> Option<bool> {
        let s = &self.loaded.script;
        let root_cmds = s.root_command_summaries();
        let mut msg = format!(
            "This script is not part of Tux Store. It was loaded from:\n{}\n",
            self.loaded.path.display()
        );
        if !s.author.is_empty() {
            msg.push_str(&format!("Author: {}\n", s.author));
        }
        if root_cmds.is_empty() {
            msg.push_str("\nIt does not ask for administrator rights.");
        } else {
            msg.push_str(&format!(
                "\nIt will run {} command(s) with ADMINISTRATOR rights:\n",
                root_cmds.len()
            ));
            for c in root_cmds.iter().take(15) {
                msg.push_str(&format!("  • {c}\n"));
            }
            if root_cmds.len() > 15 {
                msg.push_str(&format!("  …and {} more\n", root_cmds.len() - 15));
            }
        }
        msg.push_str("\nOnly continue if you wrote it yourself or trust its author.");
        let title = format!("Run “{}”?", s.title);
        let mut v = self.base_view(&title, &msg, Tone::Warning);
        v.buttons = vec![
            ScriptButtonView { label: "Cancel".into(), style: ButtonStyle::Secondary, needs_selection: false },
            ScriptButtonView { label: "I trust this script — run it".into(), style: ButtonStyle::Danger, needs_selection: false },
        ];
        let seq = self.publish(v);
        let input = self.wait(seq)?;
        Some(input.button == 1)
    }

    // ───────────────────────── commands ─────────────────────────

    fn set_last(&mut self, code: i32, output: &str, failed: &str) {
        self.vars.insert("last_exit_code".into(), code.to_string());
        self.vars.insert("last_output".into(), clip(output, 2_000));
        self.vars.insert("last_failed".into(), failed.to_string());
    }

    /// A `script` command becomes a plain `argv` command (see `addonscript`).
    fn resolve(&self, c: &CommandSpec) -> Result<CommandSpec, String> {
        crate::addonscript::resolve(c, &self.loaded.path, &self.vars)
    }

    fn command_runs(&self, c: &CommandSpec) -> bool {
        c.when.as_ref().map_or(true, |w| eval(w, &self.vars))
    }

    fn check(&mut self, c: &CheckStep) -> Next {
        if !self.command_runs(&c.command) {
            return Next::Goto(c.on_success.clone());
        }
        let title = if c.command.label.is_empty() { "Checking…".to_string() } else { c.command.label.clone() };
        self.busy_screen(&title, "");
        let out = match self.resolve(&c.command) {
            Ok(spec) => run_check(&spec, &self.vars),
            Err(e) => crate::runner::Outcome { code: -1, stdout: e, timed_out: false },
        };
        let ok = out.code == 0 && !out.timed_out;
        if let Some(name) = &c.capture {
            self.vars.insert(name.clone(), clip(&out.stdout, MAX_VAR_LEN));
        }
        let label = c.command.describe();
        self.set_last(out.code, &out.stdout, &label);
        if ok || c.command.ignore_failure {
            Next::Goto(c.on_success.clone())
        } else {
            log::info!("script check failed ({}): code {}", label, out.code);
            let why = if out.timed_out { "timed out".to_string() } else { format!("exit code {}", out.code) };
            let first = out.stdout.lines().next().unwrap_or("");
            self.out.note(&format!("[check failed] {label} ({why}) {first}"));
            Next::Goto(c.on_failure.clone())
        }
    }

    fn run_step(&mut self, r: &RunStep) -> Next {
        let todo: Vec<&CommandSpec> = r.commands.iter().filter(|c| self.command_runs(c)).collect();
        self.busy_screen(&r.title, &r.message.joined());
        // Something is about to run: from here on there is a log to keep.
        self.out.ensure_log();

        // Where each command ends on the overall bar (absolute 0.0–1.0).
        // Commands with `percent` say it themselves; the others share the
        // distance up to the step's highest explicit percent (or 100 %) by weight.
        let start0 = self.progress;
        let step_end = todo
            .iter()
            .filter_map(|c| c.percent)
            .map(|p| f64::from(p) / 100.0)
            .fold(None, |m: Option<f64>, p| Some(m.map_or(p, |m| m.max(p))))
            .unwrap_or(1.0)
            .max(start0);
        let total_w: f64 = todo.iter().map(|c| f64::from(c.weight)).sum::<f64>().max(1.0);
        let mut cum = 0.0;
        let mut last = start0;
        let ends: Vec<f64> = todo
            .iter()
            .map(|c| {
                cum += f64::from(c.weight);
                let e = c.percent.map_or(start0 + (step_end - start0) * (cum / total_w), |p| f64::from(p) / 100.0);
                last = e.max(last).min(1.0);
                last
            })
            .collect();

        // The command's own progress (tenths of a percent + 1, 0 = none yet),
        // filled in by the threads that read its output.
        let real = Arc::new(AtomicU32::new(0));
        // While a command runs the bar moves between `from` and `to`:
        // with the command's real progress when it reports one, otherwise it
        // creeps toward `to` (and, for `"progress": "percent"` commands, waits
        // for the real numbers instead of pretending).
        let state = Arc::new(Mutex::new(Tick {
            from: start0,
            to: start0,
            started: Instant::now(),
            expected: 30.0,
            label: String::new(),
            waits_for_real: false,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let ticker = {
            let (state, stop, real, bus) = (state.clone(), stop.clone(), real.clone(), self.bus);
            thread::spawn(move || {
                let mut shown = start0; // the bar never goes backwards
                while !stop.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(400));
                    let t = tux_abi::sync::lock(&state);
                    let reported = real.load(Ordering::Relaxed);
                    let fraction = if reported > 0 {
                        t.from + (t.to - t.from) * (f64::from(reported - 1) / 1000.0)
                    } else if t.waits_for_real {
                        t.from
                    } else {
                        t.from + (t.to - t.from) * 0.95 * (1.0 - (-t.started.elapsed().as_secs_f64() / t.expected).exp())
                    };
                    shown = fraction.clamp(0.0, 0.99).max(shown);
                    bus.publish(&Message::ScriptProgress { fraction: shown, label: t.label.clone() });
                }
            })
        };

        let mut failure: Option<(i32, String)> = None;
        for (c, end) in todo.into_iter().zip(ends) {
            let label = c.describe();
            {
                let mut t = tux_abi::sync::lock(&state);
                t.from = self.progress;
                t.to = end;
                t.started = Instant::now();
                t.expected = c.expected_secs.unwrap_or(30).max(1) as f64;
                t.label = label.clone();
                t.waits_for_real = c.progress == ProgressMode::Percent;
                real.store(0, Ordering::Relaxed); // under the lock: the ticker never mixes two commands
            }
            // the name of the operation is on screen at once, not at the next tick
            self.bus.publish(&Message::ScriptProgress { fraction: self.progress.min(0.99), label: label.clone() });
            self.out.text(&format!("\n==> {label}\n"));
            if r.echo {
                eprintln!("[add-on {}] ==> {label}", self.loaded.script.id);
            }
            let code = match self.resolve(c) {
                Ok(spec) => run_visible(&spec, &self.vars, &self.out, r.echo, &real),
                Err(e) => {
                    self.out.text(&format!("{e}\n"));
                    -1
                }
            };
            if code == 0 || c.ignore_failure {
                self.progress = self.progress.max(end);
                {
                    let mut t = tux_abi::sync::lock(&state);
                    t.from = self.progress;
                    t.to = self.progress;
                    t.waits_for_real = false;
                    real.store(0, Ordering::Relaxed);
                }
                // a finished command is reported at once, not at the next tick
                self.bus.publish(&Message::ScriptProgress { fraction: self.progress.min(0.99), label: label.clone() });
            }
            if code != 0 && !c.ignore_failure {
                self.out.text(&format!("\n[{label}: exit code {code}]\n"));
                failure = Some((code, label));
                break;
            }
        }
        stop.store(true, Ordering::Relaxed);
        let _ = ticker.join();

        match failure {
            None => {
                self.set_last(0, "", "");
                self.bus.publish(&Message::ScriptProgress { fraction: self.progress, label: String::new() });
                Next::Goto(r.on_success.clone())
            }
            Some((code, label)) => {
                self.set_last(code, "", &label);
                match &r.on_failure {
                    Some(f) => Next::Goto(f.clone()),
                    None => match self.fail_screen(
                        "Something went wrong",
                        &format!("“{label}” failed (exit code {code}). Use “Show details” to read the output."),
                    ) {
                        Some(_) => Next::Exit,
                        None => Next::Shutdown,
                    },
                }
            }
        }
    }
}

struct Tick {
    from: f64,
    to: f64,
    started: Instant,
    expected: f64,
    label: String,
    /// The running command reports its own percentage: do not creep ahead of it.
    waits_for_real: bool,
}

enum Next {
    Goto(String),
    Exit,
    Shutdown,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::unbounded;
    use std::ffi::c_void;
    use std::path::PathBuf;
    use tux_abi::script::Script;
    use tux_abi::HostApi;

    type Log = Mutex<Vec<Message>>;

    unsafe extern "C" fn publish(ctx: *mut c_void, data: *const u8, len: usize) {
        let log = &*(ctx as *const Log);
        let bytes = std::slice::from_raw_parts(data, len);
        if let Ok(m) = Message::decode(bytes) {
            log.lock().unwrap().push(m);
        }
    }
    unsafe extern "C" fn nolog(_: *mut c_void, _: u32, _: *const u8, _: usize, _: *const u8, _: usize) {}

    /// Plays the UI: answers every screen with `answer(view) -> (button, selected)`.
    fn play(json: &str, origin: Origin, answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>) + Send + 'static) -> (Option<bool>, Vec<Message>) {
        play_mode(json, origin, Mode::Install, answer)
    }

    fn play_mode(json: &str, origin: Origin, mode: Mode, answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>) + Send + 'static) -> (Option<bool>, Vec<Message>) {
        play_full(json, origin, mode, move |v| {
            let (button, selected) = answer(v);
            (button, selected, Vec::new(), String::new())
        })
    }

    /// An update run that knows the newer version the page showed.
    fn play_update(json: &str, target: &str, answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>) + Send + 'static) -> (Option<bool>, Vec<Message>) {
        play_impl_version(
            json,
            Origin::System,
            Mode::Update,
            target.to_string(),
            move |v| {
                let (button, selected) = answer(v);
                (button, selected, Vec::new(), String::new())
            },
            |_| None,
        )
    }

    /// Where the install records of the tests go (never the real `~/.local/share`).
    fn isolate_data() -> PathBuf {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let d = std::env::temp_dir().join(format!("tux-engine-data-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::env::set_var("XDG_DATA_HOME", &d);
            d
        })
        .clone()
    }

    /// Where the logs of the tests go (never the real `~/.local/state`).
    fn isolate_logs() -> PathBuf {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let d = std::env::temp_dir().join(format!("tux-engine-state-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::env::set_var("XDG_STATE_HOME", &d);
            d.join("tux-store").join("logs")
        })
        .clone()
    }

    /// Like `play_mode`, and the answer may also tick check boxes and type
    /// into a text box.
    fn play_full(
        json: &str,
        origin: Origin,
        mode: Mode,
        answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>, Vec<usize>, String) + Send + 'static,
    ) -> (Option<bool>, Vec<Message>) {
        play_impl(json, origin, mode, answer, |_| None)
    }

    /// Like `play_full`, plus live edits: on each screen `edits(view)`
    /// returning `Some(text)` sends that text as an edit (instead of a
    /// button press) — the engine re-judges it and re-publishes the screen.
    fn play_edits(
        json: &str,
        origin: Origin,
        mode: Mode,
        answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>, Vec<usize>, String) + Send + 'static,
        edits: impl Fn(&ScriptViewData) -> Option<String> + Send + 'static,
    ) -> (Option<bool>, Vec<Message>) {
        play_impl(json, origin, mode, answer, edits)
    }

    fn play_impl<E>(
        json: &str,
        origin: Origin,
        mode: Mode,
        answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>, Vec<usize>, String) + Send + 'static,
        edits: E,
    ) -> (Option<bool>, Vec<Message>)
    where
        E: Fn(&ScriptViewData) -> Option<String> + Send + 'static,
    {
        play_impl_version(json, origin, mode, String::new(), answer, edits)
    }

    fn play_impl_version<E>(
        json: &str,
        origin: Origin,
        mode: Mode,
        target_version: String,
        answer: impl Fn(&ScriptViewData) -> (usize, Option<usize>, Vec<usize>, String) + Send + 'static,
        edits: E,
    ) -> (Option<bool>, Vec<Message>)
    where
        E: Fn(&ScriptViewData) -> Option<String> + Send + 'static,
    {
        isolate_logs();
        let log: &'static Log = Box::leak(Box::new(Mutex::new(Vec::new())));
        let api = HostApi { abi_version: 1, log_level: 0, ctx: log as *const Log as *mut c_void, publish, log: nolog };
        let script: Script = serde_json::from_str(json).unwrap();
        script.validate().unwrap();
        let loaded = LoadedScript { script, origin, path: PathBuf::from("/tmp/test.json") };
        let (tx, rx) = unbounded();
        let done = Arc::new(AtomicBool::new(false));
        let ui = {
            let done = done.clone();
            thread::spawn(move || {
                let mut answered = 0u64;
                while !done.load(Ordering::SeqCst) {
                    let next = log.lock().unwrap().iter().rev().find_map(|m| match m {
                        Message::ScriptView { view } if view.seq > answered && !view.busy => Some(view.clone()),
                        _ => None,
                    });
                    if let Some(v) = next {
                        answered = v.seq;
                        if let Some(text) = edits(&v) {
                            let _ = tx.send(InputMsg::Edited { seq: v.seq, text });
                        } else {
                            let (button, selected, checked, text) = answer(&v);
                            let _ = tx.send(InputMsg::Action(Input { seq: v.seq, button, selected, checked, text }));
                        }
                    }
                    thread::sleep(Duration::from_millis(10));
                }
            })
        };
        let result = Session::new(Bus::new(api), loaded, rx, mode, target_version).run();
        done.store(true, Ordering::SeqCst);
        ui.join().unwrap();
        let msgs = log.lock().unwrap().clone();
        (result, msgs)
    }

    const FLOW: &str = r#"{
      "schema":1,"id":"flow-1","title":"Flow","start":"hello",
      "steps":{
        "hello":{"type":"dialog","title":"Hello","buttons":[{"label":"Go","goto":"detect"},{"label":"Later","exit":true}]},
        "detect":{"type":"check","command":{"shell":"echo open"},"capture":"gpu","on_success":"pick","on_failure":"bad"},
        "pick":{"type":"choice","title":"Pick","store_as":"driver","default":"${gpu}","next":"gate",
          "options":[
            {"value":"open","label":"Latest","hint":"new","notes":[{"when":{"var":"gpu","eq":"open"},"text":"Recommended"}],"set":{"label":"Latest driver"}},
            {"value":"old","label":"Old","visible_if":{"var":"gpu","eq":"never"}}]},
        "gate":{"type":"branch","cases":[{"when":{"var":"driver","ne":"${gpu}"},"goto":"bad"}],"default":"work"},
        "work":{"type":"run","title":"Working","message":"Do not turn off","commands":[
            {"label":"say hi","shell":"echo installing $TUX_VAR_DRIVER","weight":2},
            {"label":"ignored","shell":"exit 9","ignore_failure":true}],
          "on_success":"done","on_failure":"bad"},
        "done":{"type":"finish","title":"Done ${label}","message":"ok"},
        "bad":{"type":"finish","title":"Bad","success":false}
      }}"#;

    fn titles(msgs: &[Message]) -> Vec<String> {
        msgs.iter().filter_map(|m| match m { Message::ScriptView { view } if !view.busy => Some(view.title.clone()), _ => None }).collect()
    }

    #[test]
    fn full_flow_with_choice_check_and_run() {
        let (res, msgs) = play(FLOW, Origin::System, |v| match v.title.as_str() {
            "Pick" => {
                assert_eq!(v.options.len(), 1, "visible_if hides the second option");
                assert_eq!(v.preselected, Some(0), "default preselects the detected value");
                assert!(v.options[0].hint.contains("Recommended"));
                assert!(v.buttons[0].needs_selection);
                (0, Some(0))
            }
            _ => (0, None),
        });
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs), ["Hello", "Pick", "Done Latest driver"]);
        let out: String = msgs.iter().filter_map(|m| match m { Message::ScriptOutput { text } => Some(text.as_str()), _ => None }).collect();
        assert!(out.contains("installing open"), "output was: {out:?}");
        assert!(msgs.iter().any(|m| matches!(m, Message::ScriptProgress { fraction, .. } if *fraction >= 1.0)));
    }

    #[test]
    fn percent_is_absolute_across_steps_and_never_goes_back() {
        let json = r#"{"schema":2,"id":"p-1","title":"P","start":"one","steps":{
          "one":{"type":"run","title":"1","commands":[{"label":"a","shell":"true","percent":30},{"label":"b","shell":"true","percent":60}],"on_success":"two"},
          "two":{"type":"run","title":"2","commands":[{"label":"c","shell":"true","percent":50},{"label":"d","shell":"true"}],"on_success":"end"},
          "end":{"type":"finish","title":"ok"}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(true));
        let fr: Vec<f64> = msgs.iter().filter_map(|m| match m { Message::ScriptProgress { fraction, .. } => Some(*fraction), _ => None }).collect();
        // the bar passes 0.30, 0.60 and never decreases (0.50 < 0.60 is clamped)
        assert!(fr.iter().any(|f| (*f - 0.30).abs() < 1e-9), "{fr:?}");
        assert!(fr.iter().any(|f| (*f - 0.60).abs() < 1e-9), "{fr:?}");
        assert!(fr.windows(2).all(|w| w[1] + 1e-9 >= w[0]), "progress went backwards: {fr:?}");
        assert_eq!(*fr.last().unwrap(), 1.0);
    }

    #[test]
    fn install_leaves_a_record_and_uninstall_uses_and_removes_it() {
        isolate_data();
        let json = r#"{"schema":2,"id":"rec-test-1","title":"Rec","version":"1.0","start":"go","uninstall":"bye",
          "vars":{"choice":"blue"},
          "steps":{
            "go":{"type":"record","set":{"launcher":"v7"},"packages":["pkg-a pkg-b","pkg-a"],"files":["~/games/rec"],"next":"fin"},
            "fin":{"type":"finish","title":"Installed","mark":"installed"},
            "bye":{"type":"check","command":{"shell":"printf '%s|%s|%s' \"$TUX_VAR_CHOICE\" \"$TUX_VAR_RECORDED_PACKAGES\" \"$TUX_VAR_LAUNCHER\""},"capture":"seen","on_success":"gone","on_failure":"gone"},
            "gone":{"type":"finish","title":"Removed ${seen}","mark":"uninstalled"}
          }}"#;
        let (res, _) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(true));
        let rc = tux_abi::receipt::load("rec-test-1").expect("a record was written");
        assert!(rc.complete);
        assert_eq!(rc.installed_version, "1.0");
        assert_eq!(rc.packages, ["pkg-a", "pkg-b"], "deduplicated");
        assert!(rc.files[0].ends_with("/games/rec"));
        assert_eq!(rc.values.get("launcher").map(String::as_str), Some("v7"));
        assert_eq!(rc.vars.get("choice").map(String::as_str), Some("blue"));

        // the uninstall flow sees the choices and the recorded packages
        let (res, msgs) = play_mode(json, Origin::System, Mode::Uninstall, |_| (0, None));
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs), ["Removed blue|pkg-a pkg-b|v7"]);
        assert!(tux_abi::receipt::load("rec-test-1").is_none(), "record removed after uninstall");
    }

    #[test]
    fn update_replays_the_install_flow_with_saved_answers() {
        isolate_data();
        let mut rc = Receipt {
            id: "upd-test-1".into(),
            title: "Upd".into(),
            installed_version: "1.0".into(),
            complete: true,
            ..Default::default()
        };
        rc.vars.insert("driver".into(), "saved".into());
        rc.vars.insert("answer".into(), "typed answer".into());
        receipt::save(&rc).unwrap();

        let json = r#"{
          "schema":2,"id":"upd-test-1","title":"Upd","version":"2.0",
          "vars":{"driver":"default","answer":""},
          "start":"welcome",
          "steps":{
            "welcome":{"type":"dialog","title":"Welcome","buttons":[
              {"label":"Cancel","style":"secondary","exit":true},
              {"label":"Install","style":"primary","goto":"pick"}]},
            "pick":{"type":"choice","title":"Pick","store_as":"driver","next":"type",
              "options":[{"value":"default","label":"Default"},{"value":"saved","label":"Saved"}]},
            "type":{"type":"text_input","title":"Type","store_as":"answer","next":"work"},
            "work":{"type":"run","title":"Working","commands":[
              {"label":"echo","shell":"printf '%s|%s' \"$TUX_VAR_DRIVER\" \"$TUX_VAR_ANSWER\""}],
              "on_success":"remember"},
            "remember":{"type":"record","next":"done"},
            "done":{"type":"finish","title":"Updated","mark":"installed"}
          }}"#;
        let (res, msgs) = play_update(json, "2.0", |v| {
            assert_eq!(v.title, "Updated", "the replay must not ask any question again");
            (0, None)
        });
        assert_eq!(res, Some(true));
        let out: String = msgs.iter().filter_map(|m| match m { Message::ScriptOutput { text } => Some(text.as_str()), _ => None }).collect();
        assert!(out.contains("saved|typed answer"), "output was: {out:?}");
        let rc = receipt::load("upd-test-1").unwrap();
        assert_eq!(rc.installed_version, "2.0", "the update records the new version");
        assert!(rc.complete);
    }

    #[test]
    fn explicit_update_flow_runs_its_own_steps() {
        isolate_data();
        let mut rc = Receipt {
            id: "upd-test-2".into(),
            title: "Upd2".into(),
            installed_version: "1.0".into(),
            complete: true,
            ..Default::default()
        };
        rc.vars.insert("kept".into(), "yes".into());
        receipt::save(&rc).unwrap();

        let json = r#"{
          "schema":2,"id":"upd-test-2","title":"Upd2","version":"3.0","start":"install","update":"up",
          "steps":{
            "install":{"type":"run","title":"Fresh install","commands":[{"label":"wrong","shell":"exit 1"}],"on_success":"end"},
            "up":{"type":"run","title":"Updating","commands":[
              {"label":"echo","shell":"printf 'update|%s|%s' \"$TUX_VAR_KEPT\" \"$TUX_VAR_PREVIOUS_VERSION\""}],
              "on_success":"end"},
            "end":{"type":"finish","title":"Updated","mark":"installed"}
          }}"#;
        let (res, msgs) = play_update(json, "3.0", |_| (0, None));
        assert_eq!(res, Some(true));
        let out: String = msgs.iter().filter_map(|m| match m { Message::ScriptOutput { text } => Some(text.as_str()), _ => None }).collect();
        assert!(out.contains("update|yes|1.0"), "output was: {out:?}");
        assert!(!titles(&msgs).contains(&"Fresh install".to_string()));
        assert_eq!(receipt::load("upd-test-2").unwrap().installed_version, "3.0");
    }

    #[test]
    fn a_bad_recorded_path_stops_the_script() {
        let json = r#"{"schema":2,"id":"rec-test-2","title":"R","start":"go","steps":{
          "go":{"type":"record","files":["relative/path"],"next":"fin"},
          "fin":{"type":"finish","title":"ok"}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(false));
        assert_eq!(titles(&msgs), ["Could not save the install record"]);
    }

    #[test]
    fn exit_button_ends_unsuccessfully() {
        let (res, _) = play(FLOW, Origin::System, |_| (1, None));
        assert_eq!(res, Some(false));
    }

    #[test]
    fn failing_run_without_handler_shows_error() {
        let json = r#"{"schema":1,"id":"f-1","title":"F","start":"r","steps":{
          "r":{"type":"run","title":"R","commands":[{"label":"boom","shell":"exit 4"}],"on_success":"ok"},
          "ok":{"type":"finish","title":"ok"}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(false));
        assert_eq!(titles(&msgs), ["Something went wrong"]);
    }

    #[test]
    fn user_scripts_need_the_trust_gate() {
        let json = r#"{"schema":1,"id":"u-1","title":"U","start":"a","steps":{
          "a":{"type":"run","title":"R","commands":[{"label":"Danger","shell":"true","root":true}],"on_success":"ok"},
          "ok":{"type":"finish","title":"ok"}}}"#;
        // Cancel at the gate: nothing runs.
        let (res, msgs) = play(json, Origin::User, |_| (0, None));
        assert_eq!(res, Some(false));
        assert_eq!(titles(&msgs), ["Run “U”?"]);
        let gate = msgs.iter().find_map(|m| match m { Message::ScriptView { view } => Some(view.clone()), _ => None }).unwrap();
        assert!(gate.message.contains("Danger"), "root commands must be listed: {}", gate.message);
    }

    #[test]
    fn endless_loop_is_stopped() {
        let json = r#"{"schema":1,"id":"l-1","title":"L","start":"a","steps":{
          "a":{"type":"set","vars":{"x":"1"},"next":"a"}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(false));
        assert_eq!(titles(&msgs), ["Script error"]);
    }

    // ───────────────────────── check boxes, real progress, logs ─────────────────────────

    const MULTI: &str = r#"{"schema":2,"id":"multi-test-1","title":"Multi","start":"pick","steps":{
      "pick":{"type":"choice","title":"Pick some","multiple":true,"min_select":1,"store_as":"chosen","default":"b c","next":"show",
        "options":[
          {"value":"a","label":"A","set":{"pa":"yes"}},
          {"value":"b","label":"B","icon":{"theme":"firefox"}},
          {"value":"c","label":"C"}]},
      "show":{"type":"check","command":{"shell":"printf '%s|%s' \"$TUX_VAR_CHOSEN\" \"$TUX_VAR_PA\""},"capture":"seen","on_success":"end","on_failure":"end"},
      "end":{"type":"finish","title":"Got ${seen}"}}}"#;

    #[test]
    fn multiple_choice_collects_every_ticked_option_in_order() {
        let (res, msgs) = play_full(MULTI, Origin::System, Mode::Install, |v| match v.title.as_str() {
            "Pick some" => {
                assert!(v.multi);
                assert_eq!(v.min_select, 1);
                assert_eq!(v.preselected, None, "check boxes use `checked`, not `preselected`");
                let checked: Vec<bool> = v.options.iter().map(|o| o.checked).collect();
                assert_eq!(checked, [false, true, true], "`default` lists the values ticked at the start");
                assert!(v.options[1].icon.starts_with("multi-test-1.opt-"), "{:?}", v.options[1].icon);
                assert!(v.options[0].icon.is_empty() && v.options[2].icon.is_empty());
                // ticked out of order, one twice, one that does not exist
                (0, None, vec![2, 0, 0, 9], String::new())
            }
            _ => (0, None, Vec::new(), String::new()),
        });
        assert_eq!(res, Some(true));
        // option order, each once, and the `set` of every ticked option applied
        assert_eq!(titles(&msgs), ["Pick some", "Got a c|yes"]);
    }

    #[test]
    fn multiple_choice_may_end_empty_when_min_select_is_zero() {
        let json = MULTI.replace(r#""min_select":1,"#, "").replace(r#""default":"b c","#, "");
        let (res, msgs) = play_full(&json, Origin::System, Mode::Install, |_| (0, None, Vec::new(), String::new()));
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs), ["Pick some", "Got |"]);
    }

    const REAL: &str = r#"{"schema":2,"id":"real-test-1","title":"Real","start":"go","steps":{
      "go":{"type":"run","title":"Working","commands":[
         {"label":"download","shell":"echo TUX_PROGRESS=50; sleep 1","percent":80},
         {"label":"meter","shell":"printf '30%%\\n'; sleep 1","percent":100,"progress":"percent"}],
       "on_success":"end"},
      "end":{"type":"finish","title":"ok"}}}"#;

    #[test]
    fn the_bar_follows_the_commands_own_progress() {
        let (res, msgs) = play(REAL, Origin::System, |_| (0, None));
        assert_eq!(res, Some(true));
        let fr: Vec<(f64, String)> = msgs
            .iter()
            .filter_map(|m| match m {
                Message::ScriptProgress { fraction, label } => Some((*fraction, label.clone())),
                _ => None,
            })
            .collect();
        let near = |want: f64| fr.iter().any(|(f, _)| (f - want).abs() < 1e-9);
        // 50 % of the first command's 0 → 80 % share, then 30 % of the 80 → 100 % share
        assert!(near(0.4), "{fr:?}");
        assert!(near(0.8 + 0.2 * 0.3), "{fr:?}");
        assert!(fr.windows(2).all(|w| w[1].0 + 1e-9 >= w[0].0), "progress went backwards: {fr:?}");
        assert!(fr.iter().any(|(_, l)| l == "download") && fr.iter().any(|(_, l)| l == "meter"), "operation names are published");
        // the marker line is not shown (nor logged), the percentage line is
        let out: String = msgs.iter().filter_map(|m| match m { Message::ScriptOutput { text } => Some(text.as_str()), _ => None }).collect();
        assert!(!out.contains("TUX_PROGRESS"), "{out:?}");
        assert!(out.contains("30%"), "{out:?}");
    }

    fn find_log(dir: &std::path::Path, name: &str) -> Option<PathBuf> {
        let suffix = format!("-{name}.log");
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&suffix)))
    }

    #[test]
    fn a_successful_install_leaves_a_clean_log() {
        let dir = isolate_logs();
        let json = r#"{"schema":2,"id":"log-ok-1","title":"Log OK Demo","start":"go","steps":{
          "go":{"type":"run","title":"R","commands":[{"label":"say","shell":"echo hello-from-the-command; printf 'p 10%%\\rp 100%%\\n'"}],"on_success":"end"},
          "end":{"type":"finish","title":"Done"}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(true));
        let path = find_log(&dir, "Log-OK-Demo").expect("a log file was written");
        // tux-store-<HH-MM-SS>-<YYYY-MM-DD>-<name>.log
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let stamp = name.strip_prefix("tux-store-").unwrap().strip_suffix("-Log-OK-Demo.log").unwrap();
        let digits: Vec<bool> = stamp.chars().map(|c| c.is_ascii_digit()).collect();
        assert_eq!(stamp.len(), "09-05-07-2026-11-11".len(), "{name}");
        assert!(digits[0] && digits[1] && stamp.as_bytes()[2] == b'-' && stamp.as_bytes()[8] == b'-', "{name}");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Add-on  : Log OK Demo (log-ok-1)"), "{text}");
        assert!(text.contains("==> say"), "{text}");
        assert!(text.contains("hello-from-the-command"), "{text}");
        assert!(text.contains("p 100%") && !text.contains("p 10%"), "progress redraws collapse: {text}");
        assert!(text.contains("Result  : success"), "{text}");
        let out: String = msgs.iter().filter_map(|m| match m { Message::ScriptOutput { text } => Some(text.as_str()), _ => None }).collect();
        assert!(out.contains("[log saved:") && out.contains(&name), "the console says where the log is: {out:?}");
        let done = msgs.iter().rev().find_map(|m| match m { Message::ScriptView { view } if view.title == "Done" => Some(view.clone()), _ => None }).unwrap();
        assert!(done.message.contains(&name), "the last screen says where the log is: {:?}", done.message);
    }

    #[test]
    fn a_failed_install_leaves_a_log_too() {
        let dir = isolate_logs();
        let json = r#"{"schema":2,"id":"log-bad-1","title":"Log Bad Demo","start":"go","steps":{
          "go":{"type":"run","title":"R","commands":[{"label":"boom","shell":"echo about-to-fail; exit 3"}],"on_success":"end","on_failure":"bad"},
          "end":{"type":"finish","title":"Done"},
          "bad":{"type":"dialog","title":"It failed","tone":"error","message":"exit ${last_exit_code}","buttons":[{"label":"Close","exit":true}]}}}"#;
        let (res, msgs) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(false));
        let path = find_log(&dir, "Log-Bad-Demo").expect("a log file was written");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("about-to-fail"), "{text}");
        assert!(text.contains("[boom: exit code 3]"), "{text}");
        assert!(text.contains("[error] It failed: exit 3"), "{text}");
        assert!(text.contains("Result  : not completed"), "{text}");
        let shown = msgs.iter().find_map(|m| match m { Message::ScriptView { view } if view.title == "It failed" => Some(view.clone()), _ => None }).unwrap();
        assert!(shown.message.starts_with("exit 3") && shown.message.contains("Log: "), "{:?}", shown.message);
    }

    #[test]
    fn the_top_button_rides_on_every_screen_and_is_absent_without_one() {
        let with = r#"{"schema":2,"id":"top-btn-1","title":"Top","start":"hi",
          "top_button":{"label":"Arch Wiki - NVIDIA","url":"https://wiki.archlinux.org/title/NVIDIA"},
          "steps":{"hi":{"type":"dialog","title":"Hi","buttons":[{"label":"Go","goto":"end"}]},
                   "end":{"type":"finish","title":"Done"}}}"#;
        let (_, msgs) = play(with, Origin::System, |_| (0, None));
        let views: Vec<_> = msgs.iter().filter_map(|m| match m { Message::ScriptView { view } => Some(view), _ => None }).collect();
        assert!(views.len() >= 2);
        assert!(views.iter().all(|v| v.link_label == "Arch Wiki - NVIDIA" && v.link_url == "https://wiki.archlinux.org/title/NVIDIA"));

        let without = r#"{"schema":2,"id":"top-btn-2","title":"Top","start":"hi","steps":{
          "hi":{"type":"dialog","title":"Hi","buttons":[{"label":"Cancel","exit":true}]}}}"#;
        let (_, msgs) = play(without, Origin::System, |_| (0, None));
        assert!(msgs.iter().all(|m| match m { Message::ScriptView { view } => view.link_label.is_empty() && view.link_url.is_empty(), _ => true }));
    }

    #[test]
    fn cancelling_before_anything_ran_leaves_no_log() {
        let dir = isolate_logs();
        let json = r#"{"schema":2,"id":"log-none-1","title":"Log None Demo","start":"hi","steps":{
          "hi":{"type":"dialog","title":"Hi","buttons":[{"label":"Cancel","exit":true}]}}}"#;
        let (res, _) = play(json, Origin::System, |_| (0, None));
        assert_eq!(res, Some(false));
        assert!(find_log(&dir, "Log-None-Demo").is_none());
    }

    // ───────────────────────── text_input / path_picker ─────────────────────────

    const INPUTS: &str = r#"{"schema":2,"id":"inputs-1","title":"Inputs","start":"name","steps":{
      "name":{"type":"text_input","title":"Code name","store_as":"code_name","required":true,
        "forbidden_characters":"/ ","starts_with":"hey-","ends_with":"!",
        "validate":{"shell":"case \"$TUX_VAR_VALUE\" in *secret*) echo \"No secrets here.\"; exit 1;; *) exit 0;; esac"},
        "next":"colour"},
      "colour":{"type":"text_input","title":"Colour word","store_as":"colour","exact_match":["blue","sky"],"next":"folder"},
      "folder":{"type":"path_picker","title":"Folder","store_as":"dest","target":"folder","must_exist":false,"next":"photo"},
      "photo":{"type":"path_picker","title":"Photo","store_as":"photo","target":"file","extensions":".jpg","must_exist":false,"next":"app"},
      "app":{"type":"path_picker","title":"Installer","store_as":"app","target":"file","extensions":[".AppImage",".deb"],"must_exist":false,"next":"end"},
      "end":{"type":"finish","title":"Got ${code_name}|${colour}|${dest}|${photo}|${app}"}}}"#;

    #[test]
    fn text_and_path_inputs_refuse_then_accept_and_are_stored() {
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
        let tries = Arc::new(AtomicUsize::new(0));
        let tries2 = tries.clone();
        let (res, msgs) = play_full(INPUTS, Origin::System, Mode::Install, move |v| {
            let input = v.input.as_ref().cloned().unwrap_or_default();
            match v.title.as_str() {
                // first: wrong start; then a value the validate script refuses; then good
                "Code name" => {
                    let n = tries2.fetch_add(1, AtomicOrdering::SeqCst);
                    let text = match n {
                        0 => "me!".to_string(),
                        1 => {
                            assert!(input.error.contains("start with"), "error shown: {:?}", input.error);
                            assert_eq!(input.value, "me!", "the refused text is kept");
                            "hey-secret!".to_string()
                        }
                        _ => {
                            assert!(input.error.contains("No secrets"), "script message shown: {:?}", input.error);
                            "hey-me@tux!".to_string()
                        }
                    };
                    (0, None, Vec::new(), text)
                }
                "Colour word" => {
                    let text = if input.error.is_empty() { "green".to_string() } else { "sky".to_string() };
                    (0, None, Vec::new(), text)
                }
                "Folder" => (0, None, Vec::new(), "  /some/future/folder  ".to_string()),
                "Photo" => {
                    let text = if input.error.is_empty() {
                        "/tmp/pic.png".to_string()
                    } else {
                        "/tmp/pic.JPG".to_string()
                    };
                    (0, None, Vec::new(), text)
                }
                _ => (0, None, Vec::new(), "/tmp/tool.AppImage".to_string()),
            }
        });
        assert_eq!(res, Some(true));
        assert_eq!(
            titles(&msgs).last().map(String::as_str),
            Some("Got hey-me@tux!|sky|/some/future/folder|/tmp/pic.JPG|/tmp/tool.AppImage")
        );
        // the refused screens really were shown again with their errors
        let errors: Vec<String> = msgs
            .iter()
            .filter_map(|m| match m {
                Message::ScriptView { view } => view.input.as_ref().map(|i| i.error.clone()),
                _ => None,
            })
            .filter(|e| !e.is_empty())
            .collect();
        assert!(errors.iter().any(|e| e.contains("start with")), "{errors:?}");
        assert!(errors.iter().any(|e| e.contains("No secrets")), "{errors:?}");
        assert!(errors.iter().any(|e| e.contains(".jpg")), "{errors:?}");
    }

    #[test]
    fn input_back_button_leaves_without_storing() {
        let json = r#"{"schema":2,"id":"inputs-2","title":"Inputs","start":"ask","steps":{
          "ask":{"type":"text_input","title":"Name","store_as":"name","next":"end",
            "buttons":[{"label":"Back","goto":"end"}]},
          "end":{"type":"finish","title":"Name is [${name}]"}}}"#;
        let (res, msgs) = play_full(json, Origin::System, Mode::Install, |v| {
            if v.title == "Name" {
                (1, None, Vec::new(), "typed but abandoned".to_string())
            } else {
                (0, None, Vec::new(), String::new())
            }
        });
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs), ["Name", "Name is []"]);
    }

    #[test]
    fn edits_are_rejudged_live_against_current_text() {
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
        let step = Arc::new(AtomicUsize::new(0));
        let step2 = step.clone();
        let json = r#"{"schema":2,"id":"inputs-3","title":"Inputs","start":"name","steps":{
          "name":{"type":"text_input","title":"Code name","store_as":"code_name","required":true,
            "starts_with":"hey-","ends_with":"!",
            "validate":{"shell":"case \"$TUX_VAR_VALUE\" in *secret*) echo \"No secrets here.\"; exit 1;; *) exit 0;; esac"},
            "next":"end"},
          "end":{"type":"finish","title":"Got ${code_name}"}}}"#;
        let (res, msgs) = play_edits(
            json,
            Origin::System,
            Mode::Install,
            |v| {
                match &v.input {
                    Some(input) => {
                        assert!(input.verified, "Continue is only answered once the current text verified");
                        (0, None, Vec::new(), input.value.clone())
                    }
                    None => (0, None, Vec::new(), String::new()),
                }
            },
            move |v| {
                if v.title != "Code name" {
                    return None;
                }
                match step2.fetch_add(1, AtomicOrdering::SeqCst) {
                    0 => Some("me!".to_string()),
                    1 => {
                        let i = v.input.as_ref().unwrap();
                        assert!(!i.verified && i.error.contains("start with"), "{i:?}");
                        Some("hey-secret!".to_string())
                    }
                    2 => {
                        let i = v.input.as_ref().unwrap();
                        assert!(!i.verified && i.error.contains("No secrets"), "{i:?}");
                        Some("hey-me!".to_string())
                    }
                    _ => None,
                }
            },
        );
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs).last().map(String::as_str), Some("Got hey-me!"));
        let verdicts: Vec<(bool, String)> = msgs
            .iter()
            .filter_map(|m| match m {
                Message::ScriptView { view } => view.input.as_ref().map(|i| (i.verified, i.error.clone())),
                _ => None,
            })
            .collect();
        assert!(verdicts.iter().any(|(ok, e)| !ok && e.contains("start with")), "{verdicts:?}");
        assert!(verdicts.iter().any(|(ok, e)| !ok && e.contains("No secrets")), "{verdicts:?}");
        assert_eq!(verdicts.last().map(|(ok, _)| *ok), Some(true));
    }

    #[test]
    fn skippable_choice_text_and_path_skip_with_marker() {
        let json = r#"{"schema":2,"id":"inputs-4","title":"Inputs","start":"pick","steps":{
          "pick":{"type":"choice","title":"Pick","store_as":"flavour","skippable":true,"next":"nick",
            "options":[{"value":"a","label":"A"},{"value":"b","label":"B"}],
            "buttons":[{"label":"Back","goto":"end"}]},
          "nick":{"type":"text_input","title":"Nickname","store_as":"nickname","skippable":true,"next":"dest"},
          "dest":{"type":"path_picker","title":"Folder","store_as":"dest","target":"folder","skippable":true,"next":"end"},
          "end":{"type":"finish","title":"f=[${flavour}]/${flavour_skipped} n=${nickname}/${nickname_skipped} d=[${dest}]/${dest_skipped}"}}}"#;
        let (res, msgs) = play_full(json, Origin::System, Mode::Install, |v| match v.title.as_str() {
            "Pick" => {
                let labels: Vec<&str> = v.buttons.iter().map(|b| b.label.as_str()).collect();
                assert_eq!(labels, ["Continue", "Skip", "Back"]);
                (1, None, Vec::new(), String::new()) // Skip
            }
            "Nickname" => {
                let labels: Vec<&str> = v.buttons.iter().map(|b| b.label.as_str()).collect();
                assert_eq!(labels, ["Continue", "Skip"]);
                (0, None, Vec::new(), "bob".to_string())
            }
            _ => (1, None, Vec::new(), String::new()), // Skip the folder
        });
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs).last().map(String::as_str), Some("f=[]/true n=bob/false d=[]/true"));
    }

    #[test]
    fn skippable_field_still_validates_when_filled() {
        let json = r#"{"schema":2,"id":"inputs-5","title":"Inputs","start":"photo","steps":{
          "photo":{"type":"path_picker","title":"Photo","store_as":"photo","target":"file","extensions":".jpg","must_exist":false,"skippable":true,"next":"end"},
          "end":{"type":"finish","title":"p=[${photo}] skipped=${photo_skipped}"}}}"#;
        let (res, msgs) = play_full(json, Origin::System, Mode::Install, |v| {
            let error = v.input.as_ref().map(|i| i.error.clone()).unwrap_or_default();
            if error.is_empty() {
                (0, None, Vec::new(), "/tmp/x.png".to_string())
            } else {
                assert!(error.contains(".jpg"), "{error}");
                (1, None, Vec::new(), String::new()) // Skip instead
            }
        });
        assert_eq!(res, Some(true));
        assert_eq!(titles(&msgs).last().map(String::as_str), Some("p=[] skipped=true"));
    }

    #[test]
    fn nonexistent_path_cannot_continue_by_default() {
        // The reported bug: pick a file, edit the name into a path that does
        // not exist — Continue must refuse (must_exist defaults to true),
        // until an existing path is entered.
        let real = std::env::temp_dir().join("tux-picked-real-file.pptx");
        std::fs::write(&real, "x").unwrap();
        let json = r#"{"schema":2,"id":"inputs-6","title":"Inputs","start":"any","steps":{
          "any":{"type":"path_picker","title":"Pick any file","store_as":"picked","target":"file","extensions":"*","next":"end"},
          "end":{"type":"finish","title":"Got ${picked}"}}}"#;
        let real_s = real.to_string_lossy().into_owned();
        let (res, msgs) = play_full(json, Origin::System, Mode::Install, move |v| {
            let input = v.input.as_ref().cloned().unwrap_or_default();
            if input.error.is_empty() {
                // as if the picked name was edited into a typo
                (0, None, Vec::new(), "/definitely/not/here.pptx".to_string())
            } else {
                assert!(input.error.contains("does not exist"), "{:?}", input.error);
                (0, None, Vec::new(), real_s.clone())
            }
        });
        assert_eq!(res, Some(true));
        let expected = format!("Got {}", real.to_string_lossy());
        assert_eq!(titles(&msgs).last().map(String::as_str), Some(expected.as_str()));
        let _ = std::fs::remove_file(&real);
    }
}
