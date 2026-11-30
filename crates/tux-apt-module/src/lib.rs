//! Optional `libtux_apt.so`. The host loads every `libtux_*.so` it finds; if
//! this file is absent, pacman-only installs work exactly as before.
//!
//! All apt work happens in the `tux-apt` rlib linked into tux-search and
//! tux-install. This module only announces that the apt adapter is installed.

use tux_abi::{Bus, Message, Module};

pub struct AptModule {
    bus: Bus,
}

impl Module for AptModule {
    fn create(bus: Bus) -> Self {
        Self { bus }
    }

    fn on_message(&self, msg: Message) {
        if let Message::UiReady = msg {
            log::info!("apt adapter module ready");
        }
        let _ = self.bus;
    }
}

tux_abi::export_module!(AptModule, "apt");
