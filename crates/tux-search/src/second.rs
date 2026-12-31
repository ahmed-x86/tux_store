//! Read-only handlers for secondary package managers (Flatpak, …).
//!
//! Every request runs on a short-lived worker thread and publishes a typed
//! answer. Nothing is spawned during module creation.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use tux_abi::second_package_manager::{
    SecondLocalFile, SecondManagerCapabilities, SecondManagerError, SecondPackageManager,
};
use tux_abi::{Bus, Message};

pub type Managers = Vec<Arc<dyn SecondPackageManager>>;

pub fn registry() -> Managers {
    tux_prime_package_manager::second_package_manager_registry()
        .into_iter()
        .map(Arc::from)
        .collect()
}

pub fn find(managers: &Managers, id: &str) -> Option<Arc<dyn SecondPackageManager>> {
    managers.iter().find(|m| m.id() == id).cloned()
}

fn spawn<F: FnOnce() + Send + 'static>(f: F) {
    let _ = thread::Builder::new().name("second-query".into()).spawn(f);
}

pub fn handle(managers: &Managers, bus: Bus, msg: Message) {
    match msg {
        Message::SecondSearchRequested {
            manager,
            query,
            generation,
            remote,
            scope,
        } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondSearchReady {
                    manager,
                    query,
                    generation,
                    packages: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (packages, error) =
                    match m.search_with_options(&query, remote.as_deref(), scope.as_ref()) {
                        Ok(p) => (p, None),
                        Err(e) => (Vec::new(), Some(e)),
                    };
                bus.publish(&Message::SecondSearchReady {
                    manager,
                    query,
                    generation,
                    packages,
                    error,
                });
            });
        }
        Message::SecondDiscoverRequested {
            manager,
            generation,
            category,
            remote,
        } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondDiscoverReady {
                    manager,
                    generation,
                    packages: Vec::new(),
                    categories: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (packages, categories, error) =
                    match m.discover_packages(category.as_deref(), remote.as_deref()) {
                        Ok((p, c)) => (p, c, None),
                        Err(e) => (Vec::new(), Vec::new(), Some(e)),
                    };
                bus.publish(&Message::SecondDiscoverReady {
                    manager,
                    generation,
                    packages,
                    categories,
                    error,
                });
            });
        }
        Message::SecondDetailsRequested {
            manager,
            target,
            generation,
        } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondDetailsReady {
                    manager,
                    target,
                    generation,
                    details: None,
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let details = m.details(&target);
                let error = if details.is_none() {
                    Some(SecondManagerError::NotFound {
                        detail: target.native_id.clone(),
                    })
                } else {
                    None
                };
                bus.publish(&Message::SecondDetailsReady {
                    manager,
                    target,
                    generation,
                    details,
                    error,
                });
            });
        }
        Message::SecondInstalledRequested {
            manager,
            generation,
            include_runtimes,
        } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondInstalledReady {
                    manager,
                    generation,
                    packages: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (packages, error) = match m.installed_with_options(include_runtimes) {
                    Ok(p) => (p, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                bus.publish(&Message::SecondInstalledReady {
                    manager,
                    generation,
                    packages,
                    error,
                });
            });
        }
        Message::SecondUpdatesRequested {
            manager,
            generation,
        } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondUpdatesReady {
                    manager,
                    generation,
                    updates: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (updates, error) = match m.updates() {
                    Ok(u) => (u, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                bus.publish(&Message::SecondUpdatesReady {
                    manager,
                    generation,
                    updates,
                    error,
                });
            });
        }
        Message::SecondAddonsRequested { manager, target } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondAddonsReady {
                    manager,
                    target,
                    packages: Vec::new(),
                });
                return;
            };
            spawn(move || {
                let packages = m.addons(&target);
                bus.publish(&Message::SecondAddonsReady {
                    manager,
                    target,
                    packages,
                });
            });
        }
        Message::SecondRemotesRequested { manager } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondRemotesReady {
                    manager,
                    remotes: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (remotes, error) = match m.remotes() {
                    Ok(r) => (r, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                bus.publish(&Message::SecondRemotesReady {
                    manager,
                    remotes,
                    error,
                });
            });
        }
        Message::SecondStatusRequested { manager, refresh } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondStatusReady {
                    manager,
                    available: false,
                    implemented: false,
                    enabled: false,
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (available, error) = m.probe_status(refresh);
                let implemented = m.capabilities() != SecondManagerCapabilities::NONE;
                bus.publish(&Message::SecondStatusReady {
                    manager,
                    available,
                    implemented,
                    enabled: true,
                    error,
                });
            });
        }
        Message::SecondLocalFileRequested { manager, path } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondLocalFileReady {
                    manager,
                    preview: SecondLocalFile {
                        path: path.into(),
                        validation_error: Some(SecondManagerError::Unsupported.user_message()),
                        ..Default::default()
                    },
                });
                return;
            };
            spawn(move || {
                let preview = m.preview_local_file(Path::new(&path));
                bus.publish(&Message::SecondLocalFileReady { manager, preview });
            });
        }
        Message::SecondUnusedRequested { manager, scope } => {
            let Some(m) = find(managers, &manager) else {
                bus.publish(&Message::SecondUnusedReady {
                    manager,
                    scope,
                    refs: Vec::new(),
                    error: Some(SecondManagerError::Unsupported),
                });
                return;
            };
            spawn(move || {
                let (refs, error) = match m.list_unused(&scope) {
                    Ok(r) => (r, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                bus.publish(&Message::SecondUnusedReady {
                    manager,
                    scope,
                    refs,
                    error,
                });
            });
        }
        _ => {}
    }
}
