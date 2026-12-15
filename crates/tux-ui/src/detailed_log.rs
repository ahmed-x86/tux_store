//! Detailed 1-second diagnostic log system for Tux Store.
//!
//! # Log File Location
//! - Directory: `$XDG_STATE_HOME/tux-store/logs` (default `~/.local/state/tux-store/logs`)
//! - File name: `tuxstore_log.txt` (`tux_abi::paths::DETAILED_LOG_FILENAME`)
//! - Full path: `tux_abi::paths::detailed_log_file()`
//!   (e.g. `~/.local/state/tux-store/logs/tuxstore_log.txt`)
//!
//! # Design & Guarantees
//! - **Append-only**: opened with `OpenOptions::new().create(true).append(true)`.
//!   Previous entries are never deleted, truncated, overwritten, or rotated
//!   automatically. Reopening the app with logging enabled continues appending
//!   to the same file.
//! - **Crash-safe**: each entry is flushed to disk immediately (`flush()`).
//! - **Non-blocking**: the UI thread builds a lightweight [`LogSnapshot`] once
//!   per second and sends it over a channel to a dedicated background thread
//!   (`tux-detailed-log`), which performs all `/proc` introspection, formatting,
//!   and disk writes.

use crossbeam_channel::{unbounded, Receiver, Sender};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tux_abi::paths;

/// Thresholds for flagging a memory-growth warning (`⚠`) on a part.
const WARN_GROWTH_BYTES: i64 = 1024 * 1024; // +1.0 MB in 1 second

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ImageStatus {
    Visible,
    OffScreen,
    Loading,
    Failed,
}

#[derive(Clone)]
pub struct ImageEntrySnapshot {
    pub name: String,
    pub source: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub decoded_bytes: u64,
    pub used_by: String,
    pub status: ImageStatus,
    pub cache_location: String,
    pub load_time_ms: Option<u64>,
    pub ref_count: usize,
    pub progress_label: Option<String>,
    pub error_reason: Option<String>,
}

#[derive(Clone)]
pub struct IconEntrySnapshot {
    pub name: String,
    pub source: String,
    pub icon_type: String,
    pub size_str: String,
    pub position: String,
    pub owner: String,
    pub ram_bytes: u64,
    pub ram_estimated: bool,
    pub status: String,
    pub shared: bool,
    pub shared_with: String,
}

#[derive(Clone)]
pub struct AppPartSnapshot {
    pub name: String,
    pub what_it_does: String,
    pub status: &'static str,
    pub doing_now: String,
    pub ram_bytes: u64,
    pub estimated: bool,
    pub source: Option<String>,
}

#[derive(Clone, Default)]
pub struct UiStateSnapshot {
    pub current_page: String,
    pub previous_page: String,
    pub navigation_stack: Vec<String>,
    pub open_dialogs: Vec<String>,
    pub visible_sections: Vec<String>,
    pub scroll_position: String,
    pub visible_items_summary: String,
    pub user_actions: Vec<String>,
}

#[derive(Clone, Default)]
pub struct EventsSnapshot {
    pub gc_events: u64,
    pub memory_governor_evictions: u64,
    pub low_memory_warnings: u64,
    pub errors: Vec<String>,
}

#[derive(Clone)]
pub struct LogSnapshot {
    pub timestamp_ms: u128,
    pub uptime_secs: u64,
    pub foreground: bool,
    pub ui_state: UiStateSnapshot,
    pub images: Vec<ImageEntrySnapshot>,
    pub image_cache_count: usize,
    pub image_cache_max: usize,
    pub icons: Vec<IconEntrySnapshot>,
    pub app_parts: Vec<AppPartSnapshot>,
    pub events: EventsSnapshot,
}

enum LoggerCmd {
    Write(LogSnapshot),
    ClearFile,
    RefreshSize,
}

pub struct DetailedLogger {
    enabled: Arc<AtomicBool>,
    file_size: Arc<AtomicU64>,
    log_path: PathBuf,
    tx: Sender<LoggerCmd>,
}

impl DetailedLogger {
    /// Create the logger and spawn its dedicated background writer thread.
    /// Does not create or open the log file until `enabled` is true (or
    /// `Write` is sent), though it checks the existing file size if present.
    pub fn new(initially_enabled: bool) -> Self {
        let log_path = paths::detailed_log_file();
        let initial_size = fs::metadata(&log_path).map(|m| m.len()).unwrap_or(0);
        let enabled = Arc::new(AtomicBool::new(initially_enabled));
        let file_size = Arc::new(AtomicU64::new(initial_size));
        let (tx, rx) = unbounded::<LoggerCmd>();

        let bg_path = log_path.clone();
        let bg_size = Arc::clone(&file_size);
        let bg_enabled = Arc::clone(&enabled);

        if let Err(e) = thread::Builder::new()
            .name("tux-detailed-log".into())
            .spawn(move || writer_loop(bg_path, bg_size, bg_enabled, rx))
        {
            log::error!("failed to spawn tux-detailed-log thread: {e}");
        }

        Self {
            enabled,
            file_size,
            log_path,
            tx,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Release);
        let _ = self.tx.send(LoggerCmd::RefreshSize);
    }

    pub fn log_path(&self) -> &Path {
        &self.log_path
    }

    pub fn file_name(&self) -> &'static str {
        paths::DETAILED_LOG_FILENAME
    }

    pub fn current_file_size(&self) -> u64 {
        self.file_size.load(Ordering::Relaxed)
    }

    pub fn submit(&self, snapshot: LogSnapshot) {
        if self.is_enabled() {
            let _ = self.tx.send(LoggerCmd::Write(snapshot));
        }
    }

    /// Explicitly delete/clear the log file (only called on user confirmation).
    pub fn clear_file(&self) {
        let _ = self.tx.send(LoggerCmd::ClearFile);
        self.file_size.store(0, Ordering::Relaxed);
    }
}

pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

pub fn format_signed_bytes(delta: i64) -> String {
    if delta == 0 {
        return "0.0 MB".to_string();
    }
    let sign = if delta > 0 { "+" } else { "−" };
    let abs = delta.unsigned_abs();
    if abs < 1024 {
        format!("{sign}{abs} B")
    } else if abs < 1024 * 1024 {
        format!("{sign}{:.1} KB", abs as f64 / 1024.0)
    } else {
        format!("{sign}{:.1} MB", abs as f64 / (1024.0 * 1024.0))
    }
}

pub fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn format_timestamp_ms(ms: u128) -> String {
    let secs = (ms / 1000) as libc::time_t;
    let millis = (ms % 1000) as u32;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: `secs` and `tm` are valid stack locals.
    let ok = unsafe { !libc::localtime_r(&secs, &mut tm).is_null() };
    if ok {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec,
            millis
        )
    } else {
        format!("{secs}.{millis:03}")
    }
}

fn format_uptime(secs: u64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn count_existing_entries(path: &Path) -> u64 {
    let Ok(f) = File::open(path) else {
        return 0;
    };
    let reader = BufReader::new(f);
    let mut max_entry = 0u64;
    for line in reader.lines().map_while(Result::ok) {
        if let Some(rest) = line.strip_prefix("ENTRY #") {
            if let Some(num_str) = rest.split_whitespace().next() {
                if let Ok(n) = num_str.parse::<u64>() {
                    max_entry = max_entry.max(n);
                }
            }
        }
    }
    max_entry
}

fn open_append_writer(path: &Path) -> std::io::Result<BufWriter<File>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    Ok(BufWriter::with_capacity(64 * 1024, file))
}

fn writer_loop(
    path: PathBuf,
    file_size: Arc<AtomicU64>,
    enabled: Arc<AtomicBool>,
    rx: Receiver<LoggerCmd>,
) {
    let mut entry_num = count_existing_entries(&path);
    let mut writer: Option<BufWriter<File>> = None;
    let mut prev_part_ram: HashMap<String, u64> = HashMap::new();

    for cmd in rx {
        match cmd {
            LoggerCmd::ClearFile => {
                writer = None;
                let _ = fs::remove_file(&path);
                entry_num = 0;
                prev_part_ram.clear();
                file_size.store(0, Ordering::Relaxed);
            }
            LoggerCmd::RefreshSize => {
                if !enabled.load(Ordering::Acquire) {
                    if let Some(mut w) = writer.take() {
                        let _ = w.flush();
                    }
                }
                let sz = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                file_size.store(sz, Ordering::Relaxed);
            }
            LoggerCmd::Write(snap) => {
                if !enabled.load(Ordering::Acquire) {
                    continue;
                }
                if writer.is_none() {
                    match open_append_writer(&path) {
                        Ok(w) => writer = Some(w),
                        Err(e) => {
                            log::warn!("cannot open detailed log {}: {e}", path.display());
                            continue;
                        }
                    }
                }
                entry_num += 1;
                let formatted = format_entry(entry_num, &snap, &mut prev_part_ram);
                if let Some(w) = writer.as_mut() {
                    if let Err(e) = w.write_all(formatted.as_bytes()).and_then(|_| w.flush()) {
                        log::warn!("failed writing detailed log: {e}");
                        writer = None;
                    } else {
                        let sz = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
                        file_size.store(sz, Ordering::Relaxed);
                    }
                }
            }
        }
    }
}

#[derive(Default)]
struct ProcMemory {
    vm_rss_bytes: u64,
    rss_anon_bytes: u64,
    rss_file_bytes: u64,
    rss_shmem_bytes: u64,
    vm_stk_bytes: u64,
    vm_exe_bytes: u64,
    vm_lib_bytes: u64,
    pss_bytes: Option<u64>,
    mallinfo_uordblks: u64,
}

fn read_proc_memory() -> ProcMemory {
    let mut mem = ProcMemory::default();
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            let parse_kb = |prefix: &str| -> Option<u64> {
                line.strip_prefix(prefix)?
                    .trim()
                    .trim_end_matches("kB")
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .map(|kb| kb * 1024)
            };
            if let Some(v) = parse_kb("VmRSS:") {
                mem.vm_rss_bytes = v;
            } else if let Some(v) = parse_kb("RssAnon:") {
                mem.rss_anon_bytes = v;
            } else if let Some(v) = parse_kb("RssFile:") {
                mem.rss_file_bytes = v;
            } else if let Some(v) = parse_kb("RssShmem:") {
                mem.rss_shmem_bytes = v;
            } else if let Some(v) = parse_kb("VmStk:") {
                mem.vm_stk_bytes = v;
            } else if let Some(v) = parse_kb("VmExe:") {
                mem.vm_exe_bytes = v;
            } else if let Some(v) = parse_kb("VmLib:") {
                mem.vm_lib_bytes = v;
            }
        }
    }
    if let Ok(rollup) = fs::read_to_string("/proc/self/smaps_rollup") {
        for line in rollup.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                if let Ok(kb) = rest.trim().trim_end_matches("kB").trim().parse::<u64>() {
                    mem.pss_bytes = Some(kb * 1024);
                }
            }
        }
    }
    // SAFETY: `mallinfo2()` takes no pointers and returns a value struct on glibc.
    #[cfg(target_env = "gnu")]
    {
        let mi = unsafe { libc::mallinfo2() };
        mem.mallinfo_uordblks = mi.uordblks as u64;
    }
    mem
}

struct ThreadInfo {
    tid: String,
    name: String,
    state: &'static str,
    doing: &'static str,
    stack_est_bytes: u64,
}

fn read_threads() -> Vec<ThreadInfo> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/proc/self/task") else {
        return out;
    };
    for entry in entries.flatten() {
        let tid = entry.file_name().to_string_lossy().into_owned();
        let comm = fs::read_to_string(entry.path().join("comm"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| format!("thread-{tid}"));
        let stat = fs::read_to_string(entry.path().join("stat")).unwrap_or_default();
        // Format: `pid (comm) state ...` — find last ')' to handle spaces in comm.
        let state_ch = stat
            .rfind(')')
            .and_then(|idx| stat.get(idx + 2..idx + 3))
            .unwrap_or("S");
        let (state, doing) = match state_ch {
            "R" => ("ACTIVE", "Running on CPU"),
            "D" => ("BLOCKED", "Waiting on uninterruptible disk/kernel I/O"),
            "S" => ("SLEEPING", "Waiting for event, message, or timer"),
            "T" | "t" => ("IDLE", "Stopped / traced"),
            _ => ("IDLE", "Idle"),
        };
        out.push(ThreadInfo {
            tid,
            name: comm,
            state,
            doing,
            // Linux default thread stack / TLS resident footprint estimate (~64 KB active stack)
            stack_est_bytes: 64 * 1024,
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

struct LoadedLib {
    name: String,
    mapped_bytes: u64,
}

fn read_loaded_libraries() -> Vec<LoadedLib> {
    let Ok(maps) = fs::read_to_string("/proc/self/maps") else {
        return Vec::new();
    };
    let mut by_name: HashMap<String, u64> = HashMap::new();
    for line in maps.lines() {
        let mut parts = line.split_whitespace();
        let Some(range) = parts.next() else { continue };
        let Some(_perms) = parts.next() else { continue };
        let Some(_offset) = parts.next() else { continue };
        let Some(_dev) = parts.next() else { continue };
        let Some(_inode) = parts.next() else { continue };
        let Some(path) = parts.next() else { continue };
        if !path.starts_with('/') || (!path.contains(".so") && !path.ends_with("tux-store")) {
            continue;
        }
        let Some((s_str, e_str)) = range.split_once('-') else {
            continue;
        };
        let Ok(start) = u64::from_str_radix(s_str, 16) else {
            continue;
        };
        let Ok(end) = u64::from_str_radix(e_str, 16) else {
            continue;
        };
        let file_name = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(path)
            .to_string();
        *by_name.entry(file_name).or_insert(0) += end.saturating_sub(start);
    }
    let mut libs: Vec<LoadedLib> = by_name
        .into_iter()
        .map(|(name, mapped_bytes)| LoadedLib { name, mapped_bytes })
        .collect();
    libs.sort_by(|a, b| b.mapped_bytes.cmp(&a.mapped_bytes));
    libs
}

fn format_entry(
    entry_num: u64,
    snap: &LogSnapshot,
    prev_part_ram: &mut HashMap<String, u64>,
) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(16 * 1024);

    let ts = format_timestamp_ms(snap.timestamp_ms);
    let uptime = format_uptime(snap.uptime_secs);
    let fg = if snap.foreground { "Foreground" } else { "Background" };

    let _ = writeln!(
        out,
        "====================================================================="
    );
    let _ = writeln!(out, "ENTRY #{entry_num} | {ts} | Uptime: {uptime} | {fg}");
    let _ = writeln!(
        out,
        "=====================================================================\n"
    );

    // ── [UI STATE] ───────────────────────────────────────────────────────
    let ui = &snap.ui_state;
    let _ = writeln!(out, "[UI STATE]");
    let _ = writeln!(out, "Current Page      : {}", ui.current_page);
    let _ = writeln!(
        out,
        "Previous Page     : {}",
        if ui.previous_page.is_empty() {
            "none"
        } else {
            &ui.previous_page
        }
    );
    let _ = writeln!(
        out,
        "Navigation Stack  : {}",
        if ui.navigation_stack.is_empty() {
            ui.current_page.clone()
        } else {
            ui.navigation_stack.join(" > ")
        }
    );
    let _ = writeln!(
        out,
        "Open Dialogs      : {}",
        if ui.open_dialogs.is_empty() {
            "none".to_string()
        } else {
            ui.open_dialogs.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "Visible Sections  : {}",
        if ui.visible_sections.is_empty() {
            "none".to_string()
        } else {
            ui.visible_sections.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "Scroll Position   : {} | {}",
        ui.scroll_position, ui.visible_items_summary
    );
    let _ = writeln!(
        out,
        "User Actions (1s) : {}\n",
        if ui.user_actions.is_empty() {
            "none".to_string()
        } else {
            ui.user_actions.join("; ")
        }
    );

    // ── [IMAGES] ─────────────────────────────────────────────────────────
    let group_a: Vec<&ImageEntrySnapshot> = snap
        .images
        .iter()
        .filter(|i| i.status == ImageStatus::Visible)
        .collect();
    let group_b: Vec<&ImageEntrySnapshot> = snap
        .images
        .iter()
        .filter(|i| i.status == ImageStatus::OffScreen)
        .collect();
    let group_c: Vec<&ImageEntrySnapshot> = snap
        .images
        .iter()
        .filter(|i| i.status == ImageStatus::Loading)
        .collect();
    let group_d: Vec<&ImageEntrySnapshot> = snap
        .images
        .iter()
        .filter(|i| i.status == ImageStatus::Failed)
        .collect();

    let _ = writeln!(out, "[IMAGES]");
    write_image_group(&mut out, "Group A: Visible on screen", &group_a);
    write_image_group(&mut out, "Group B: Loaded but not visible", &group_b);

    let _ = writeln!(out, "-- Group C: Loading ({}) --", group_c.len());
    if group_c.is_empty() {
        let _ = writeln!(out, "    none");
    } else {
        for (idx, img) in group_c.iter().enumerate() {
            let prog = img.progress_label.as_deref().unwrap_or("in progress");
            let _ = writeln!(
                out,
                " {}. {} | Status: loading ({}) | Source: {} | Used by: {}",
                idx + 1,
                img.name,
                prog,
                img.source,
                img.used_by
            );
        }
    }

    let _ = writeln!(out, "-- Group D: Failed ({}) --", group_d.len());
    if group_d.is_empty() {
        let _ = writeln!(out, "    none");
    } else {
        for (idx, img) in group_d.iter().enumerate() {
            let reason = img.error_reason.as_deref().unwrap_or("unknown error");
            let _ = writeln!(
                out,
                " {}. {} | Error: {} | Source: {} | Used by: {}",
                idx + 1,
                img.name,
                reason,
                img.source,
                img.used_by
            );
        }
    }

    let images_ram_total: u64 = group_a
        .iter()
        .chain(group_b.iter())
        .map(|i| i.decoded_bytes)
        .sum();
    let total_loaded = group_a.len() + group_b.len();
    let _ = writeln!(
        out,
        "\nImages Totals: {} loaded | {} visible | {} off-screen | {} loading | {} failed",
        total_loaded,
        group_a.len(),
        group_b.len(),
        group_c.len(),
        group_d.len()
    );
    let _ = writeln!(
        out,
        "Images RAM Total: {} | Image cache: {} / {} entries limit\n",
        format_bytes(images_ram_total),
        snap.image_cache_count,
        snap.image_cache_max
    );

    // ── [ICONS] ──────────────────────────────────────────────────────────
    let icons_visible: Vec<&IconEntrySnapshot> =
        snap.icons.iter().filter(|i| i.status == "visible").collect();
    let icons_hidden: Vec<&IconEntrySnapshot> =
        snap.icons.iter().filter(|i| i.status != "visible").collect();

    let _ = writeln!(out, "[ICONS]");
    let _ = writeln!(out, "-- On current screen ({}) --", icons_visible.len());
    if icons_visible.is_empty() {
        let _ = writeln!(out, "    none");
    } else {
        for (idx, ic) in icons_visible.iter().enumerate() {
            write_icon_item(&mut out, idx + 1, ic);
        }
    }
    let _ = writeln!(
        out,
        "-- Loaded in memory but not visible ({}) --",
        icons_hidden.len()
    );
    if icons_hidden.is_empty() {
        let _ = writeln!(out, "    none");
    } else {
        for (idx, ic) in icons_hidden.iter().enumerate() {
            write_icon_item(&mut out, idx + 1, ic);
        }
    }
    let icons_ram_total: u64 = snap.icons.iter().map(|i| i.ram_bytes).sum();
    let _ = writeln!(
        out,
        "\nIcons Totals: {} on screen | {} loaded in memory",
        icons_visible.len(),
        snap.icons.len()
    );
    let _ = writeln!(
        out,
        "Icons RAM Total: {} (estimated for vector/glyphs)\n",
        format_bytes(icons_ram_total)
    );

    // ── [RAM USAGE] ──────────────────────────────────────────────────────
    let proc_mem = read_proc_memory();
    let threads = read_threads();
    let libs = read_loaded_libraries();

    let total_app_ram = proc_mem.vm_rss_bytes.max(1);
    let runtime_heap = if proc_mem.mallinfo_uordblks > 0 {
        proc_mem.mallinfo_uordblks
    } else {
        proc_mem.rss_anon_bytes
    };
    let native_heap = proc_mem.rss_anon_bytes.saturating_sub(runtime_heap);
    let graphics_ram = images_ram_total + icons_ram_total;
    let code_libs_ram = proc_mem.vm_exe_bytes + proc_mem.vm_lib_bytes;
    let thread_stacks_ram = proc_mem
        .vm_stk_bytes
        .max((threads.len() as u64) * 64 * 1024);
    let shared_ram = proc_mem.rss_shmem_bytes;
    let known_cats =
        runtime_heap + native_heap + graphics_ram + code_libs_ram + thread_stacks_ram + shared_ram;
    let other_private = total_app_ram.saturating_sub(known_cats);

    let _ = writeln!(out, "[RAM USAGE]");
    let _ = writeln!(out, "Total App RAM: {}", format_bytes(total_app_ram));
    if let Some(pss) = proc_mem.pss_bytes {
        let _ = writeln!(out, "Proportional Set Size (PSS): {}", format_bytes(pss));
    }
    let _ = writeln!(out, "\nMemory Categories:");
    let _ = writeln!(
        out,
        "  Runtime heap (Rust/glibc) : {}",
        format_bytes(runtime_heap)
    );
    let _ = writeln!(
        out,
        "  Native heap (anon other)  : {} (estimated)",
        format_bytes(native_heap)
    );
    let _ = writeln!(
        out,
        "  Graphics / Decoded images : {} (estimated)",
        format_bytes(graphics_ram)
    );
    let _ = writeln!(
        out,
        "  Code/Libraries            : {}",
        format_bytes(code_libs_ram)
    );
    let _ = writeln!(
        out,
        "  Thread stacks             : {} ({} threads)",
        format_bytes(thread_stacks_ram),
        threads.len()
    );
    let _ = writeln!(
        out,
        "  Shared memory             : {}",
        format_bytes(shared_ram)
    );
    let _ = writeln!(
        out,
        "  Other private memory      : {}\n",
        format_bytes(other_private)
    );

    // Combine app parts + individual icons + running threads + loaded libraries
    let mut all_parts: Vec<AppPartSnapshot> = snap.app_parts.clone();

    for ic in &snap.icons {
        all_parts.push(AppPartSnapshot {
            name: format!("Icon: {}", ic.name),
            what_it_does: format!("{} icon in {}", ic.icon_type, ic.owner),
            status: if ic.status == "visible" {
                "ACTIVE"
            } else if ic.status == "loading" {
                "LOADING"
            } else {
                "IDLE"
            },
            doing_now: if ic.status == "visible" {
                format!("Displayed on {} ({})", ic.owner, ic.position)
            } else {
                format!("Cached in memory ({})", ic.status)
            },
            ram_bytes: ic.ram_bytes,
            estimated: ic.ram_estimated,
            source: Some(ic.source.clone()),
        });
    }

    for th in &threads {
        all_parts.push(AppPartSnapshot {
            name: format!("Thread: {} (TID {})", th.name, th.tid),
            what_it_does: "OS execution thread inside tux-store process".to_string(),
            status: th.state,
            doing_now: th.doing.to_string(),
            ram_bytes: th.stack_est_bytes,
            estimated: true,
            source: None,
        });
    }

    // Attribute code/library RSS proportionally across mapped libraries from /proc/self/maps
    let total_mapped: u64 = libs.iter().map(|l| l.mapped_bytes).sum();
    if total_mapped > 0 && code_libs_ram > 0 {
        for lib in &libs {
            let est_rss = ((lib.mapped_bytes as f64 / total_mapped as f64)
                * code_libs_ram as f64) as u64;
            all_parts.push(AppPartSnapshot {
                name: format!("Library/Binary: {}", lib.name),
                what_it_does: "Loaded shared library or executable code/rodata segment".to_string(),
                status: "ACTIVE",
                doing_now: format!("Mapped ({} virtual)", format_bytes(lib.mapped_bytes)),
                ram_bytes: est_rss.max(4096),
                estimated: true,
                source: None,
            });
        }
    }

    // Sort highest RAM to lowest
    all_parts.sort_by(|a, b| b.ram_bytes.cmp(&a.ram_bytes));

    let mut attributed_sum = 0u64;
    let mut warnings: Vec<String> = Vec::new();
    let mut next_part_ram: HashMap<String, u64> = HashMap::with_capacity(all_parts.len());

    let _ = writeln!(out, "Parts (sorted by RAM):");
    for (idx, part) in all_parts.iter().enumerate() {
        attributed_sum = attributed_sum.saturating_add(part.ram_bytes);
        let pct = (part.ram_bytes as f64 / total_app_ram as f64) * 100.0;
        let prev = prev_part_ram.get(&part.name).copied().unwrap_or(part.ram_bytes);
        let delta = part.ram_bytes as i64 - prev as i64;
        next_part_ram.insert(part.name.clone(), part.ram_bytes);

        let warn_flag = if delta >= WARN_GROWTH_BYTES {
            let msg = format!(
                "⚠ {} grew by {} in 1s (now {})",
                part.name,
                format_signed_bytes(delta),
                format_bytes(part.ram_bytes)
            );
            warnings.push(msg);
            " ⚠"
        } else {
            ""
        };

        let est_tag = if part.estimated { " (estimated)" } else { "" };
        let _ = writeln!(out, " {}. {}{}", idx + 1, part.name, warn_flag);
        let _ = writeln!(out, "    What it does : {}", part.what_it_does);
        let _ = writeln!(out, "    Status       : {}", part.status);
        let _ = writeln!(out, "    Doing now    : {}", part.doing_now);
        if let Some(src) = &part.source {
            let _ = writeln!(out, "    Source       : {}", src);
        }
        let _ = writeln!(
            out,
            "    RAM          : {}{} ({:.3}%) | Change: {}",
            format_bytes(part.ram_bytes),
            est_tag,
            pct,
            format_signed_bytes(delta)
        );
    }

    let unattributed = total_app_ram.saturating_sub(attributed_sum);
    let unattributed_pct = (unattributed as f64 / total_app_ram as f64) * 100.0;
    let _ = writeln!(
        out,
        " -- Unattributed / Other : {} ({:.2}%)\n",
        format_bytes(unattributed),
        unattributed_pct
    );

    if warnings.is_empty() {
        let _ = writeln!(out, "Warnings: none\n");
    } else {
        let _ = writeln!(out, "Warnings ({}):", warnings.len());
        for w in &warnings {
            let _ = writeln!(out, "  {w}");
        }
        let _ = writeln!(out);
    }

    *prev_part_ram = next_part_ram;

    // ── [EVENTS SINCE LAST ENTRY] ────────────────────────────────────────
    let ev = &snap.events;
    let _ = writeln!(out, "[EVENTS SINCE LAST ENTRY]");
    let _ = writeln!(
        out,
        "GC events: {} (Rust RAII; MemoryGovernor evictions: {}) | Low-memory warnings: {} | Errors: {}",
        ev.gc_events,
        ev.memory_governor_evictions,
        ev.low_memory_warnings,
        ev.errors.len()
    );
    for err in &ev.errors {
        let _ = writeln!(out, "  ERROR: {err}");
    }
    let _ = writeln!(
        out,
        "=====================================================================\n"
    );

    out
}

fn write_image_group(out: &mut String, title: &str, items: &[&ImageEntrySnapshot]) {
    use std::fmt::Write;
    let _ = writeln!(out, "-- {title} ({}) --", items.len());
    if items.is_empty() {
        let _ = writeln!(out, "    none");
        return;
    }
    for (idx, img) in items.iter().enumerate() {
        let ram_str = format_bytes(img.decoded_bytes);
        let load_str = img
            .load_time_ms
            .map(|ms| format!("{ms} ms"))
            .unwrap_or_else(|| "n/a".to_string());
        let status_str = match img.status {
            ImageStatus::Visible => "visible",
            ImageStatus::OffScreen => "off-screen",
            ImageStatus::Loading => "loading",
            ImageStatus::Failed => "failed",
        };
        let _ = writeln!(out, " {}. {}", idx + 1, img.name);
        let _ = writeln!(
            out,
            "    Source: {} | Format: {}",
            img.source, img.format
        );
        let _ = writeln!(
            out,
            "    Size: {}x{} (decoded in memory: {}) | RAM: {}",
            img.width, img.height, ram_str, ram_str
        );
        let _ = writeln!(out, "    Used by: {}", img.used_by);
        let _ = writeln!(
            out,
            "    Status: {} | Cache: {} | Load time: {} | Refs: {}",
            status_str, img.cache_location, load_str, img.ref_count
        );
    }
}

fn write_icon_item(out: &mut String, num: usize, ic: &IconEntrySnapshot) {
    use std::fmt::Write;
    let ram_tag = if ic.ram_estimated {
        " (estimated)"
    } else {
        ""
    };
    let shared_str = if ic.shared {
        if ic.shared_with.is_empty() {
            "yes".to_string()
        } else {
            format!("yes ({})", ic.shared_with)
        }
    } else {
        "no".to_string()
    };
    let _ = writeln!(out, " {}. {}", num, ic.name);
    let _ = writeln!(
        out,
        "    Source: {} | Type: {}",
        ic.source, ic.icon_type
    );
    let _ = writeln!(
        out,
        "    Size: {} | Position: {}",
        ic.size_str, ic.position
    );
    let _ = writeln!(out, "    Owner: {}", ic.owner);
    let _ = writeln!(
        out,
        "    RAM: {}{} | Status: {} | Shared: {}",
        format_bytes(ic.ram_bytes),
        ram_tag,
        ic.status,
        shared_str
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(icon_ram: u64, cache_ram: u64) -> LogSnapshot {
        LogSnapshot {
            timestamp_ms: 1_700_000_000_123,
            uptime_secs: 75,
            foreground: true,
            ui_state: UiStateSnapshot {
                current_page: "HomeTab".into(),
                previous_page: "none".into(),
                navigation_stack: vec!["HomeTab".into()],
                open_dialogs: vec![],
                visible_sections: vec!["TopBar".into(), "CoverCarousel".into()],
                scroll_position: "0% (top)".into(),
                visible_items_summary: "Visible items: 8 of 120".into(),
                user_actions: vec!["scroll down".into()],
            },
            images: vec![
                ImageEntrySnapshot {
                    name: "firefox_icon.png".into(),
                    source: "/tmp/firefox.png".into(),
                    format: "PNG".into(),
                    width: 64,
                    height: 64,
                    decoded_bytes: icon_ram,
                    used_by: "HomeTab > Section #0 > item #0".into(),
                    status: ImageStatus::Visible,
                    cache_location: "memory + disk".into(),
                    load_time_ms: Some(12),
                    ref_count: 2,
                    progress_label: None,
                    error_reason: None,
                },
                ImageEntrySnapshot {
                    name: "vlc_icon.png".into(),
                    source: "/tmp/vlc.png".into(),
                    format: "PNG".into(),
                    width: 64,
                    height: 64,
                    decoded_bytes: 16384,
                    used_by: "IconLru (cached in memory)".into(),
                    status: ImageStatus::OffScreen,
                    cache_location: "memory + disk".into(),
                    load_time_ms: Some(8),
                    ref_count: 1,
                    progress_label: None,
                    error_reason: None,
                },
            ],
            image_cache_count: 2,
            image_cache_max: 300,
            icons: vec![IconEntrySnapshot {
                name: "settings_gear".into(),
                source: "crates/tux-ui/ui/settings.svg".into(),
                icon_type: "vector (SVG)".into(),
                size_str: "20x20".into(),
                position: "top bar, right side".into(),
                owner: "MainWindow > TopBar > SettingsButton".into(),
                ram_bytes: 18000,
                ram_estimated: true,
                status: "visible".into(),
                shared: true,
                shared_with: "SideMenu".into(),
            }],
            app_parts: vec![AppPartSnapshot {
                name: "Image Loader — Memory Cache".into(),
                what_it_does: "Keeps decoded images in RAM".into(),
                status: "ACTIVE",
                doing_now: "Serving 1 visible image".into(),
                ram_bytes: cache_ram,
                estimated: false,
                source: None,
            }],
            events: EventsSnapshot::default(),
        }
    }

    #[test]
    fn format_entry_contains_all_required_sections_and_warns_on_growth() {
        let mut prev = HashMap::new();
        let entry1 = format_entry(1, &sample_snapshot(16384, 512 * 1024), &mut prev);
        assert!(entry1.contains("ENTRY #1 |"));
        assert!(entry1.contains("[UI STATE]"));
        assert!(entry1.contains("[IMAGES]"));
        assert!(entry1.contains("Group A: Visible on screen (1)"));
        assert!(entry1.contains("Group B: Loaded but not visible (1)"));
        assert!(entry1.contains("[ICONS]"));
        assert!(entry1.contains("settings_gear"));
        assert!(entry1.contains("[RAM USAGE]"));
        assert!(entry1.contains("Icon: settings_gear"));
        assert!(entry1.contains("Unattributed / Other"));
        assert!(entry1.contains("[EVENTS SINCE LAST ENTRY]"));
        assert!(entry1.contains("Warnings: none"));

        // Second entry with > 1 MB growth should trigger ⚠ warning
        let entry2 = format_entry(2, &sample_snapshot(16384, 3 * 1024 * 1024), &mut prev);
        assert!(entry2.contains("ENTRY #2 |"));
        assert!(entry2.contains("⚠"));
        assert!(entry2.contains("Warnings (1):"));
    }

    #[test]
    fn append_only_writer_preserves_history_and_entry_numbers() {
        let dir = std::env::temp_dir().join(format!("tux_log_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tuxstore_log.txt");

        let mut prev = HashMap::new();
        {
            let mut w = open_append_writer(&path).unwrap();
            let e1 = format_entry(1, &sample_snapshot(16384, 512 * 1024), &mut prev);
            w.write_all(e1.as_bytes()).unwrap();
            w.flush().unwrap();
        }
        assert_eq!(count_existing_entries(&path), 1);

        {
            let mut w = open_append_writer(&path).unwrap();
            let e2 = format_entry(2, &sample_snapshot(16384, 512 * 1024), &mut prev);
            w.write_all(e2.as_bytes()).unwrap();
            w.flush().unwrap();
        }
        assert_eq!(count_existing_entries(&path), 2);
        let content = fs::read_to_string(&path).unwrap();
        assert!(content.contains("ENTRY #1 |"));
        assert!(content.contains("ENTRY #2 |"));

        let _ = fs::remove_dir_all(&dir);
    }
}
