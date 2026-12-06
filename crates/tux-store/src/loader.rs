//! Finds and `dlopen`s the `libtux_*.so` module libraries.

use crate::hub::LoadedModule;
use libloading::Library;
use std::ffi::{c_char, c_void, CStr};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tux_abi::{paths, BackendKind, HostApi};

/// What to do with one `libtux_*.so` before calling `dlopen`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    /// A core module, or a module for the backend that is active now.
    Load,
    /// A backend-specific module, but another backend is active.
    OtherBackend(BackendKind),
    /// A linked helper library that happens to be built as a cdylib
    /// (`libtux_libalpm.so`); it exports no module entry points.
    NotAModule,
}

/// Module name from the file stem: `libtux_search.so` → `search`.
pub fn module_key(path: &Path) -> Option<&str> {
    path.file_stem()?.to_str()?.strip_prefix("libtux_")
}

/// Pick only the modules this machine needs.
///
/// Backend adapters are named after their backend key (`libtux_apt.so`,
/// `libtux_dnf.so`), so an old file left in the build directory is not loaded
/// on a machine running another manager. Everything else is a core module
/// (ui, search, install, script, thumbnail) and is always considered.
pub fn select(path: &Path, active: BackendKind) -> Selection {
    match module_key(path) {
        // tux-libalpm is linked into the host and the modules as an rlib. Its
        // cdylib is a build byproduct, not a bus module.
        Some("libalpm") => Selection::NotAModule,
        Some(key) => match BackendKind::from_key(key) {
            Some(kind) if kind != active => Selection::OtherBackend(kind),
            _ => Selection::Load,
        },
        None => Selection::Load,
    }
}

/// Directories searched for modules, first useful hit wins:
/// `$TUX_MODULE_DIR`, the executable's own directory (cargo build tree),
/// `<exe>/../lib/tux-store` (installed prefix).
///
/// A directory that only contains modules for another backend is skipped, so
/// stale files cannot hide the real module set.
pub fn module_dir(active: BackendKind) -> Option<PathBuf> {
    let exe = paths::exe_dir();
    let mut candidates = Vec::new();
    if let Some(p) = std::env::var_os("TUX_MODULE_DIR") {
        candidates.push(PathBuf::from(p));
    }
    candidates.push(exe.clone());
    candidates.push(exe.join("../lib").join(paths::APP_DIR));
    candidates
        .into_iter()
        .find(|d| list_modules(d).iter().any(|p| select(p, active) == Selection::Load))
}

pub fn list_modules(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|e| e == "so")
                        && p.file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("libtux_"))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Load one module library and create its instance.
///
/// # Safety
/// Runs foreign initialisation code; the library must really be a Tux Store
/// module (it is identified by the exported `tux_module_*` symbols).
pub unsafe fn load(path: &Path, api: &HostApi) -> Result<LoadedModule, String> {
    let lib = Library::new(path).map_err(|e| format!("dlopen: {e}"))?;

    type AbiFn = unsafe extern "C" fn() -> u32;
    type NameFn = unsafe extern "C" fn() -> *const c_char;
    type CreateFn = unsafe extern "C" fn(*const HostApi) -> *mut c_void;
    type MessageFn = unsafe extern "C" fn(*mut c_void, *const u8, usize);
    type InstFn = unsafe extern "C" fn(*mut c_void);

    let abi = *lib
        .get::<AbiFn>(b"tux_module_abi_version\0")
        .map_err(|_| "not a Tux Store module (no tux_module_abi_version)".to_string())?;
    let v = abi();
    if v != tux_abi::ABI_VERSION {
        return Err(format!("ABI version {v}, host expects {}", tux_abi::ABI_VERSION));
    }

    let name_fn = *lib.get::<NameFn>(b"tux_module_name\0").map_err(|e| e.to_string())?;
    let main_loop_fn = *lib.get::<AbiFn>(b"tux_module_main_loop\0").map_err(|e| e.to_string())?;
    let create = *lib.get::<CreateFn>(b"tux_module_create\0").map_err(|e| e.to_string())?;
    let message = *lib.get::<MessageFn>(b"tux_module_message\0").map_err(|e| e.to_string())?;
    let run = *lib.get::<InstFn>(b"tux_module_run\0").map_err(|e| e.to_string())?;
    let destroy = *lib.get::<InstFn>(b"tux_module_destroy\0").map_err(|e| e.to_string())?;

    let name_ptr = name_fn();
    let name = if name_ptr.is_null() {
        "?".to_string()
    } else {
        CStr::from_ptr(name_ptr).to_string_lossy().into_owned()
    };
    let main_loop = main_loop_fn() != 0;

    let inst = create(api);
    if inst.is_null() {
        return Err("module failed to initialise".into());
    }

    // Never dlclose: Slint/winit leave thread-local destructors and global
    // state behind that must outlive any unloading. The OS reclaims it at exit.
    std::mem::forget(lib);

    Ok(LoadedModule { name, main_loop, inst, message, run, destroy, alive: AtomicBool::new(true) })
}

pub fn into_arc(m: LoadedModule) -> Arc<LoadedModule> {
    Arc::new(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_modules_load_for_every_backend() {
        for name in ["ui", "search", "install", "script", "thumbnail"] {
            let path = PathBuf::from(format!("/modules/libtux_{name}.so"));
            assert_eq!(select(&path, BackendKind::Pacman), Selection::Load);
            assert_eq!(select(&path, BackendKind::Apt), Selection::Load);
        }
    }

    #[test]
    fn backend_modules_require_the_matching_backend() {
        let apt = PathBuf::from("/modules/libtux_apt.so");
        let dnf = PathBuf::from("/modules/libtux_dnf.so");

        assert_eq!(
            select(&apt, BackendKind::Pacman),
            Selection::OtherBackend(BackendKind::Apt)
        );
        assert_eq!(select(&apt, BackendKind::Apt), Selection::Load);
        assert_eq!(
            select(&dnf, BackendKind::Pacman),
            Selection::OtherBackend(BackendKind::Dnf)
        );
        assert_eq!(select(&dnf, BackendKind::Dnf), Selection::Load);
    }

    #[test]
    fn libalpm_cdylib_is_never_treated_as_a_bus_module() {
        let path = PathBuf::from("/modules/libtux_libalpm.so");
        assert_eq!(select(&path, BackendKind::Pacman), Selection::NotAModule);
        assert_eq!(select(&path, BackendKind::Libalpm), Selection::NotAModule);
    }
}
