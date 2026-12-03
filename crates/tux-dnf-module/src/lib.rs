//! Optional `libtux_dnf.so`. The host loads every `libtux_*.so` it finds; if
//! this file is absent, a Fedora/RHEL machine can still run with the adapter
//! built into tux-search/tux-install, or fall back to pacman-only behaviour.
//!
//! All dnf work happens in the `tux-dnf` rlib linked into tux-search and
//! tux-install. This module only announces that the dnf adapter is installed.

use tux_abi::{Bus, Message, Module};

pub struct Dnf {
    bus: Bus,
}

impl Module for Dnf {
    fn create(bus: Bus) -> Self {
        Self { bus }
    }

    fn on_message(&self, msg: Message) {
        if let Message::UiReady = msg {
            log::info!("dnf adapter module ready");
        }
        let _ = self.bus;
    }
}

tux_abi::export_module!(Dnf, "dnf");
