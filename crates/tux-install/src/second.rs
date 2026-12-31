//! Secondary-manager transactions (Flatpak, …): one busy lock shared with
//! primary transactions, one operation id per request, cancellation, and
//! streamed output/progress events.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::package_engine::{OperationHandle, TxEmitter};
use tux_abi::second_package_manager::{
    SecondManagerError, SecondPackageManager, SecondPackageScope, SecondPackageTarget,
};
use tux_abi::sync::lock;
use tux_abi::{Bus, Message};

pub type Managers = Vec<Arc<dyn SecondPackageManager>>;

pub fn registry() -> Managers {
    tux_prime_package_manager::second_package_manager_registry()
        .into_iter()
        .map(Arc::from)
        .collect()
}

/// Shared state needed by the worker threads and the cancel handler.
pub struct SecondTx {
    pub managers: Managers,
    pub busy: Arc<AtomicBool>,
    pub next_op: AtomicU64,
    pub cancels: Arc<Mutex<HashMap<u64, tux_abi::package_engine::CancelHandle>>>,
}

impl SecondTx {
    pub fn new(busy: Arc<AtomicBool>) -> Self {
        Self {
            managers: registry(),
            busy,
            next_op: AtomicU64::new(0),
            cancels: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn find(&self, id: &str) -> Option<Arc<dyn SecondPackageManager>> {
        self.managers.iter().find(|m| m.id() == id).cloned()
    }
}

/// Handle a message; returns `true` when it belonged to a secondary manager.
pub fn handle(tx: &SecondTx, bus: Bus, msg: Message) -> bool {
    match msg {
        Message::SecondInstallRequested {
            manager,
            request,
            options,
        } => {
            let scope = options.scope.clone().or_else(|| request.scope.clone());
            run_tx(
                tx,
                bus,
                manager,
                "install",
                request.native_id.clone(),
                scope,
                move |m, emit| m.install_with(&request, &options, emit),
            );
        }
        Message::SecondRemoveRequested {
            manager,
            target,
            options,
        } => {
            let scope = options.scope.clone().or_else(|| target.scope.clone());
            run_tx(
                tx,
                bus,
                manager,
                "remove",
                target.native_id.clone(),
                scope,
                move |m, emit| m.remove_with(&target, &options, emit),
            );
        }
        Message::SecondUpdateRequested { manager, target } => {
            let scope = target.scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "update",
                target.native_id.clone(),
                scope,
                move |m, emit| m.update(&target, emit),
            );
        }
        Message::SecondUpgradeRequested { manager, scope } => {
            let s = scope.clone();
            run_tx(tx, bus, manager, "upgrade", String::new(), scope, move |m, emit| {
                m.upgrade_all(s.as_ref(), emit)
            });
        }
        Message::SecondRefreshCatalogsRequested { manager, scope } => {
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "refresh-catalogs",
                String::new(),
                scope,
                move |m, emit| m.refresh_catalogs(s.as_ref(), emit),
            );
        }
        Message::SecondRemoteAddRequested {
            manager,
            name,
            url,
            scope,
            gpg_verify,
        } => {
            let target = name.clone();
            let s = scope.clone();
            run_tx(tx, bus, manager, "add-remote", target, Some(scope), move |m, emit| {
                m.add_remote(&name, &url, &s, gpg_verify, emit)
            });
        }
        Message::SecondRemoteRemoveRequested {
            manager,
            name,
            scope,
            force,
        } => {
            let target = name.clone();
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "remove-remote",
                target,
                Some(scope),
                move |m, emit| m.remove_remote(&name, &s, force, emit),
            );
        }
        Message::SecondRemoteModifyUrlRequested {
            manager,
            name,
            new_url,
            scope,
        } => {
            let target = name.clone();
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "modify-remote",
                target,
                Some(scope),
                move |m, emit| m.modify_remote_url(&name, &new_url, &s, emit),
            );
        }
        Message::SecondRemoteModifyRequested {
            manager,
            name,
            new_name,
            new_url,
            gpg_verify,
            scope,
        } => {
            let target = name.clone();
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "modify-remote",
                target,
                Some(scope),
                move |m, emit| {
                    m.modify_remote(&name, &new_name, &new_url, &s, gpg_verify, emit)
                },
            );
        }
        Message::SecondLocalInstallRequested {
            manager,
            path,
            options,
        } => {
            let scope = options.scope.clone();
            let target = path.clone();
            let p = path.clone();
            run_tx(
                tx,
                bus,
                manager,
                "local-install",
                target,
                scope,
                move |m, emit| m.local_install(Path::new(&p), &options, emit),
            );
        }
        Message::SecondRepairRequested { manager, scope } => {
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "repair",
                String::new(),
                Some(scope),
                move |m, emit| m.repair(&s, emit),
            );
        }
        Message::SecondCleanupRequested { manager, scope } => {
            let s = scope.clone();
            run_tx(
                tx,
                bus,
                manager,
                "cleanup",
                String::new(),
                Some(scope),
                move |m, emit| m.cleanup_unused(&s, emit),
            );
        }
        Message::SecondRunRequested { manager, target } => {
            run_simple(tx, bus, manager, target, "run", false);
        }
        Message::SecondKillRequested { manager, target } => {
            run_simple(tx, bus, manager, target, "kill", true);
        }
        Message::SecondCancelRequested { operation_id } => {
            if let Some(h) = lock(&tx.cancels).get(&operation_id) {
                h.cancel();
            }
        }
        _ => return false,
    }
    true
}

fn reject(
    bus: &Bus,
    manager: String,
    operation_id: u64,
    action: &str,
    target: String,
    why: &str,
    error: SecondManagerError,
) {
    bus.publish(&Message::SecondOperationOutput {
        manager: manager.clone(),
        operation_id,
        text: format!("{why}\n"),
    });
    bus.publish(&Message::SecondOperationFinished {
        manager,
        operation_id,
        action: action.into(),
        target,
        success: false,
        exit_code: -1,
        error: Some(error),
    });
}

fn run_tx<F>(
    tx: &SecondTx,
    bus: Bus,
    manager: String,
    action: &'static str,
    target: String,
    scope: Option<SecondPackageScope>,
    start: F,
) where
    F: FnOnce(Arc<dyn SecondPackageManager>, TxEmitter) -> OperationHandle + Send + 'static,
{
    let Some(m) = tx.find(&manager) else {
        reject(
            &bus,
            manager,
            0,
            action,
            target,
            "This secondary package manager is not available in this build.",
            SecondManagerError::Unsupported,
        );
        return;
    };
    if tx.busy.swap(true, Ordering::SeqCst) {
        reject(
            &bus,
            manager,
            0,
            action,
            target,
            "another operation is already running",
            SecondManagerError::CommandFailed {
                detail: "another operation is already running".into(),
            },
        );
        return;
    }
    let operation_id = tx.next_op.fetch_add(1, Ordering::SeqCst) + 1;
    let busy = tx.busy.clone();
    let cancels = tx.cancels.clone();
    let action_owned = action.to_string();
    let mgr = manager.clone();
    let target_for_worker = target.clone();
    let emit_bus = bus;
    thread::spawn(move || {
        bus.publish(&Message::SecondOperationStarted {
            manager: manager.clone(),
            operation_id,
            action: action_owned.clone(),
            target: target_for_worker.clone(),
            scope,
        });
        let emit_bus = emit_bus;
        let emit: TxEmitter = Arc::new(move |event| match event {
            tux_abi::package_engine::TxEvent::Output(text) => {
                emit_bus.publish(&Message::SecondOperationOutput {
                    manager: mgr.clone(),
                    operation_id,
                    text,
                });
            }
            tux_abi::package_engine::TxEvent::Progress(fraction) => {
                emit_bus.publish(&Message::SecondOperationProgress {
                    manager: mgr.clone(),
                    operation_id,
                    fraction,
                });
            }
        });
        let handle = start(m, emit);
        let cancel = handle.cancel_handle();
        lock(&cancels).insert(operation_id, cancel);
        let (code, error) = handle.wait_result();
        lock(&cancels).remove(&operation_id);
        let success = code == 0;
        busy.store(false, Ordering::SeqCst);
        if success {
            bus.publish(&Message::SecondOperationProgress {
                manager: manager.clone(),
                operation_id,
                fraction: 1.0,
            });
        }
        bus.publish(&Message::SecondOperationFinished {
            manager,
            operation_id,
            action: action_owned,
            target: target_for_worker,
            success,
            exit_code: code,
            error,
        });
    });
}

fn run_simple(
    tx: &SecondTx,
    bus: Bus,
    manager: String,
    target: SecondPackageTarget,
    action: &'static str,
    kill: bool,
) {
    let Some(m) = tx.find(&manager) else {
        bus.publish(&Message::SecondLaunchFinished {
            manager,
            target,
            action: action.into(),
            success: false,
            error: Some(SecondManagerError::Unsupported),
        });
        return;
    };
    thread::spawn(move || {
        let result = if kill {
            m.kill(&target)
        } else {
            m.launch(&target)
        };
        let (success, error) = match result {
            Ok(()) => (true, None),
            Err(e) => (false, Some(e)),
        };
        bus.publish(&Message::SecondLaunchFinished {
            manager,
            target,
            action: action.into(),
            success,
            error,
        });
    });
}

