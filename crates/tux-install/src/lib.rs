//! `libtux_install.so` — runs privileged package transactions and reports them.
//!
//! Handles: `InstallRequested`, `InstallFileRequested`, `RemoveRequested`,
//! `SystemUpgradeRequested`, `SystemDowngradeRequested`, `DowngradeRequested`,
//! `EngineChanged`.
//! Emits: `OperationStarted/Output/Progress/Finished`.
//!
//! All package-manager specifics (commands, elevation, progress-line parsing,
//! local archive validation) live behind [`PackageEngine`]. This module only
//! owns the bus lifecycle, the `busy` flag, and plan weights learned from
//! `DetailsReady`.

mod second;

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use tux_abi::sync::lock;
use tux_abi::text::is_valid_package_name;
use tux_abi::{Bus, Feature, Message, Module, Operation};
use tux_prime_package_manager::{PackageEngine, TxEmitter, TxEvent, Weights};

const PLAN_CACHE_MAX: usize = 16;

pub struct InstallModule {
    bus: Bus,
    engine: Arc<dyn PackageEngine>,
    busy: Arc<AtomicBool>,
    plans: Arc<Mutex<HashMap<String, Weights>>>,
    second: second::SecondTx,
}

impl Module for InstallModule {
    fn create(bus: Bus) -> Self {
        Self::with_engine(bus, Arc::from(tux_prime_package_manager::detect_engine()))
    }

    fn on_message(&self, msg: Message) {
        match msg {
            Message::EngineChanged { engine, engine_id } => {
                let notice = if engine_id.is_empty() {
                    self.engine.set_sub_engine(engine)
                } else {
                    self.engine.set_engine_by_id(&engine_id)
                };
                if let Some(text) = notice {
                    self.bus.publish(&Message::Notice { text });
                }
                lock(&self.plans).clear();
            }
            Message::DetailsReady { name, details, .. } => {
                let mut weights: Weights = details
                    .dependencies
                    .iter()
                    .filter(|d| !d.installed)
                    .map(|d| (d.name.clone(), d.size_bytes))
                    .collect();
                weights.insert(name.clone(), details.app_size);
                let mut plans = lock(&self.plans);
                if plans.len() >= PLAN_CACHE_MAX {
                    plans.clear();
                }
                plans.insert(name, weights);
            }
            Message::InstallRequested { name } => {
                if self.supports(Feature::Install) {
                    self.start(Operation::Install { name });
                }
            }
            Message::InstallFileRequested { path } => {
                if self.supports(Feature::Install) {
                    self.start(Operation::InstallFile { path });
                }
            }
            Message::RemoveRequested { name, mode } => {
                if self.supports(Feature::Remove) {
                    self.start(Operation::Remove { name, mode });
                }
            }
            Message::SystemUpgradeRequested => {
                if self.supports(Feature::SystemUpgrade) {
                    self.start(Operation::SystemUpgrade);
                }
            }
            Message::SystemDowngradeRequested => {
                if self.supports(Feature::Downgrade) {
                    self.start(Operation::SystemDowngrade);
                }
            }
            Message::DowngradeRequested { packages } => {
                if self.supports(Feature::Downgrade) {
                    self.start(Operation::Downgrade { packages });
                }
            }
            Message::ClearIconCache => lock(&self.plans).clear(),
            other => {
                let _ = second::handle(&self.second, self.bus, other);
            }
        }
    }
}

impl InstallModule {
    fn with_engine(bus: Bus, engine: Arc<dyn PackageEngine>) -> Self {
        let busy: Arc<AtomicBool> = Arc::default();
        Self {
            bus,
            engine,
            second: second::SecondTx::new(busy.clone()),
            busy,
            plans: Arc::default(),
        }
    }

    /// True when the active engine can run `feature`; otherwise publish the
    /// typed "unsupported" answer and start nothing.
    fn supports(&self, feature: Feature) -> bool {
        if self.engine.capabilities().supports(feature) {
            return true;
        }
        self.bus.publish(&Message::Unsupported {
            backend: self.engine.kind(),
            feature,
        });
        false
    }

    fn start(&self, op: Operation) {
        let bus = self.bus;

        let valid = match &op {
            Operation::Install { name } | Operation::Remove { name, .. } => {
                is_valid_package_name(name)
            }
            Operation::Downgrade { packages } => {
                !packages.is_empty() && packages.iter().all(|n| is_valid_package_name(n))
            }
            Operation::InstallFile { path } => self.engine.is_valid_local_package(Path::new(path)),
            Operation::SystemUpgrade | Operation::SystemDowngrade => true,
        };
        if !valid {
            reject(&bus, op, "invalid package name");
            return;
        }
        if self.busy.swap(true, Ordering::SeqCst) {
            reject(&bus, op, "another operation is already running");
            return;
        }

        let weights = match &op {
            Operation::Install { name } => lock(&self.plans).get(name).cloned().unwrap_or_default(),
            _ => Weights::new(),
        };
        let busy = self.busy.clone();
        let engine = self.engine.clone();
        thread::spawn(move || {
            bus.publish(&Message::OperationStarted { op: op.clone() });
            let emit: TxEmitter = Arc::new(move |event| match event {
                TxEvent::Output(text) => bus.publish(&Message::OperationOutput { text }),
                TxEvent::Progress(fraction) => {
                    bus.publish(&Message::OperationProgress { fraction })
                }
            });
            let code = engine.run_operation(&op, &weights, emit).wait();
            let success = code == 0;
            busy.store(false, Ordering::SeqCst); // before Finished: UI may start the next one
            if success {
                bus.publish(&Message::OperationProgress { fraction: 1.0 });
            }
            bus.publish(&Message::OperationFinished {
                op,
                success,
                exit_code: code,
            });
        });
    }
}

fn reject(bus: &Bus, op: Operation, why: &str) {
    bus.publish(&Message::OperationOutput {
        text: format!("{why}\n"),
    });
    bus.publish(&Message::OperationFinished {
        op,
        success: false,
        exit_code: -1,
    });
}

tux_abi::export_module!(InstallModule, "install");

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::sync::mpsc;
    use tux_abi::module::ABI_VERSION;
    use tux_abi::{
        BackendKind, Capabilities, DowngradeEntry, Engine, HostApi, Package, PackageDetails,
        RemoveMode, Taxonomy, TaxonomyEntry, TaxonomyKind, UpdateEntry,
    };
    use tux_prime_package_manager::{
        emit_output, emit_progress, BackendUiMeta, EngineOption, LocalPackageInfo, OperationHandle,
        TaxonomyPackages, TaxonomySourceLabels,
    };

    struct StubEngine {
        calls: Arc<Mutex<Vec<String>>>,
        sub_notice: Option<String>,
    }

    impl PackageEngine for StubEngine {
        fn kind(&self) -> BackendKind {
            BackendKind::Dnf
        }
        fn is_available_on_this_system(&self) -> bool {
            true
        }
        fn capabilities(&self) -> Capabilities {
            Capabilities::DNF
        }
        fn available_engines(&self) -> Vec<EngineOption> {
            vec![EngineOption {
                id: "dnf".into(),
                label: "DNF".into(),
                description: String::new(),
                ..Default::default()
            }]
        }
        fn active_engine_id(&self) -> String {
            "dnf".into()
        }
        fn ui_metadata(&self) -> BackendUiMeta {
            BackendUiMeta {
                console_title: "dnf output".into(),
                taxonomy_source_labels: TaxonomySourceLabels::default(),
                ..Default::default()
            }
        }
        fn package_url(&self, _repo: &str, _name: &str) -> String {
            String::new()
        }
        fn set_sub_engine(&self, engine: Engine) -> Option<String> {
            lock(&self.calls).push(format!("sub:{engine:?}"));
            self.sub_notice.clone()
        }
        fn search(&self, _q: &str) -> Vec<Package> {
            Vec::new()
        }
        fn packages_by_name(&self, _n: &[String]) -> Vec<Package> {
            Vec::new()
        }
        fn exact(&self, _n: &str) -> Package {
            Package::default()
        }
        fn details(&self, _n: &str) -> PackageDetails {
            PackageDetails::default()
        }
        fn local_package(&self, _p: &str) -> Result<LocalPackageInfo, String> {
            Err("unused".into())
        }
        fn is_valid_local_package(&self, path: &Path) -> bool {
            path.to_str().is_some_and(|s| s.ends_with(".rpm"))
        }
        fn installed_list(&self) -> Vec<Package> {
            Vec::new()
        }
        fn installed_names(&self) -> HashSet<String> {
            HashSet::new()
        }
        fn updates(&self) -> Result<Vec<UpdateEntry>, String> {
            Ok(Vec::new())
        }
        fn downgrade_check(&self) -> Result<Vec<DowngradeEntry>, String> {
            Ok(Vec::new())
        }
        fn repositories(&self) -> Vec<TaxonomyEntry> {
            Vec::new()
        }
        fn groups(&self) -> Vec<TaxonomyEntry> {
            Vec::new()
        }
        fn taxonomy(&self) -> Taxonomy {
            Taxonomy::default()
        }
        fn taxonomy_section(&self, _k: TaxonomyKind) -> Vec<TaxonomyEntry> {
            Vec::new()
        }
        fn taxonomy_packages(&self, kind: TaxonomyKind, id: &str) -> TaxonomyPackages {
            TaxonomyPackages {
                kind,
                id: id.into(),
                ..Default::default()
            }
        }
        fn install(&self, name: &str, _w: &Weights, emit: TxEmitter) -> OperationHandle {
            lock(&self.calls).push(format!("install:{name}"));
            emit_output(&emit, "stub install\n");
            emit_progress(&emit, 0.5);
            OperationHandle::finished(0)
        }
        fn install_file(&self, path: &str, _w: &Weights, _e: TxEmitter) -> OperationHandle {
            lock(&self.calls).push(format!("install_file:{path}"));
            OperationHandle::finished(0)
        }
        fn remove(&self, name: &str, _m: RemoveMode, _e: TxEmitter) -> OperationHandle {
            lock(&self.calls).push(format!("remove:{name}"));
            OperationHandle::finished(0)
        }
        fn system_upgrade(&self, _e: TxEmitter) -> OperationHandle {
            lock(&self.calls).push("system_upgrade".into());
            OperationHandle::finished(0)
        }
        fn system_downgrade(&self, _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
        fn downgrade(&self, _p: &[String], _e: TxEmitter) -> OperationHandle {
            OperationHandle::finished(0)
        }
    }

    unsafe extern "C" fn capture_publish(ctx: *mut c_void, bytes: *const u8, len: usize) {
        let tx = &*(ctx as *const mpsc::Sender<Message>);
        let slice = std::slice::from_raw_parts(bytes, len);
        if let Ok(msg) = Message::decode(slice) {
            let _ = tx.send(msg);
        }
    }

    unsafe extern "C" fn noop_log(
        _: *mut c_void,
        _: u32,
        _: *const u8,
        _: usize,
        _: *const u8,
        _: usize,
    ) {
    }

    fn test_bus() -> (mpsc::Receiver<Message>, Bus) {
        let (tx, rx) = mpsc::channel();
        let leaked: &'static mpsc::Sender<Message> = Box::leak(Box::new(tx));
        let ctx = (leaked as *const mpsc::Sender<Message>)
            .cast::<c_void>()
            .cast_mut();
        let bus = Bus::new(HostApi {
            abi_version: ABI_VERSION,
            log_level: 0,
            ctx,
            publish: capture_publish,
            log: noop_log,
        });
        (rx, bus)
    }

    #[test]
    fn install_module_delegates_strictly_through_package_engine() {
        let (rx, bus) = test_bus();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let engine = Arc::new(StubEngine {
            calls: calls.clone(),
            sub_notice: None,
        });
        let module = InstallModule::with_engine(bus, engine);

        module.on_message(Message::EngineChanged {
            engine: Engine::Libalpm,
            engine_id: String::new(),
        });
        // No Notice when sub_engine returns None.
        assert!(rx.try_recv().is_err());

        // Rejects non-rpm archive when engine accepts .rpm only.
        module.on_message(Message::InstallFileRequested {
            path: "/tmp/foo.pkg.tar.zst".into(),
        });
        let mut saw_failed = false;
        while let Ok(m) = rx.try_recv() {
            if let Message::OperationFinished { success, .. } = m {
                saw_failed = !success;
            }
        }
        assert!(saw_failed);

        // Install goes through StubEngine::install.
        module.on_message(Message::InstallRequested {
            name: "htop".into(),
        });
        let mut finished = false;
        for _ in 0..50 {
            match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                Ok(Message::OperationFinished { success, .. }) => {
                    finished = success;
                    break;
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        assert!(finished);
        let recorded = lock(&calls);
        assert!(recorded.iter().any(|c| c == "sub:Libalpm"));
        assert!(recorded.iter().any(|c| c == "install:htop"));
    }
}
