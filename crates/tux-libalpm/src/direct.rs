//! The original Direct pacman backend: delegates to `tux-pacman` so `tux-libalpm`
//! stays a thin switch between `Engine::Direct` and `Engine::Libalpm`.

use crate::Emitter;
use std::collections::HashMap;
use std::sync::Arc;
use tux_abi::package_engine::{TxEmitter, TxEvent as EngineTxEvent};
use tux_abi::{DowngradeEntry, Operation, Package};

pub fn search(query: &str, limit: usize) -> Vec<Package> {
    tux_pacman::queries::search(query, limit)
}

pub fn downgrades() -> Result<Vec<DowngradeEntry>, String> {
    tux_pacman::queries::downgrades()
}

/// Returns the process exit code (`-1` if it could not even be started).
pub fn run_transaction(op: &Operation, weights: &HashMap<String, u64>, emitter: &Emitter) -> i32 {
    let emitter = emitter.clone();
    let emit: TxEmitter = Arc::new(move |ev| match ev {
        EngineTxEvent::Output(text) => emitter.output(text),
        EngineTxEvent::Progress(fraction) => emitter.progress(fraction),
    });
    tux_pacman::transaction::run_transaction(op, weights, &emit)
}
