//! Installation roots, Flatpak AppStream XML/gzip catalog parser, and disk cache.

use super::cli::FlatpakEnv;
use flate2::read::GzDecoder;
use quick_xml::events::{BytesRef, Event};
use quick_xml::Reader;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tux_abi::second_package_manager::{
    SecondEolInfo, SecondPackageKind, SecondPackageScope, SecondRelease, SecondScreenshotRef,
    SecondUrlRef,
};

/// 32 MiB decompressed XML safety limit per catalog file.
const MAX_DECOMPRESSED_BYTES: u64 = 32 * 1024 * 1024;
const MAX_ENTRIES_PER_FILE: usize = 50_000;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CatalogFileRef {
    pub remote: String,
    pub scope: SecondPackageScope,
    pub arch: String,
    pub path: PathBuf,
    pub icons_dir: Option<PathBuf>,
}

/// Discovers Flatpak installation roots, AppStream XML files, and local icon dirs.
pub struct InstallationRoots;

impl InstallationRoots {
    pub fn catalog_files(env: &FlatpakEnv) -> Vec<CatalogFileRef> {
        let mut out = Vec::new();
        for (scope, root) in [
            (SecondPackageScope::User, &env.user_root),
            (SecondPackageScope::System, &env.system_root),
        ] {
            let appstream_dir = root.join("appstream");
            let Ok(remotes_rd) = fs::read_dir(&appstream_dir) else {
                continue;
            };
            for remote_entry in remotes_rd.flatten() {
                let remote_path = remote_entry.path();
                if !remote_path.is_dir() {
                    continue;
                }
                let remote = remote_entry.file_name().to_string_lossy().into_owned();
                let Ok(arch_rd) = fs::read_dir(&remote_path) else {
                    continue;
                };
                for arch_entry in arch_rd.flatten() {
                    let arch_path = arch_entry.path();
                    if !arch_path.is_dir() {
                        continue;
                    }
                    let arch = arch_entry.file_name().to_string_lossy().into_owned();
                    let active_dir = arch_path.join("active");
                    let icons_dir = active_dir.join("icons");
                    let icons_dir = icons_dir.is_dir().then_some(icons_dir);
                    for cand in [
                        active_dir.join("appstream.xml.gz"),
                        active_dir.join("appstream.xml"),
                        arch_path.join("appstream.xml.gz"),
                        arch_path.join("appstream.xml"),
                    ] {
                        if cand.is_file() {
                            out.push(CatalogFileRef {
                                remote: remote.clone(),
                                scope: scope.clone(),
                                arch: arch.clone(),
                                path: cand,
                                icons_dir: icons_dir.clone(),
                            });
                            break;
                        }
                    }
                }
            }
        }
        out.sort_by(|a, b| a.remote.cmp(&b.remote).then_with(|| a.path.cmp(&b.path)));
        out
    }

    pub fn icon_search_dirs(env: &FlatpakEnv) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        for (_, root) in [
            (SecondPackageScope::User, &env.user_root),
            (SecondPackageScope::System, &env.system_root),
        ] {
            for sub in [
                "exports/share/icons/hicolor/128x128/apps",
                "exports/share/icons/hicolor/scalable/apps",
                "exports/share/icons/hicolor/64x64/apps",
            ] {
                let d = root.join(sub);
                if d.is_dir() {
                    dirs.push(d);
                }
            }
        }
        for c in Self::catalog_files(env) {
            if let Some(id) = c.icons_dir {
                for sub in ["128x128", "64x64", "scalable"] {
                    let d = id.join(sub);
                    if d.is_dir() {
                        dirs.push(d);
                    }
                }
            }
        }
        dirs
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CatalogEntry {
    /// Authoritative AppStream `<id>` (section 3.5).
    pub component_id: String,
    /// Flatpak application/runtime id (from `<bundle>` or fallback to `component_id`).
    pub flatpak_id: String,
    pub kind: SecondPackageKind,
    pub remote: String,
    pub scope: SecondPackageScope,
    pub branch: Option<String>,
    pub arch: Option<String>,
    pub runtime: Option<String>,
    pub bundle_ref: Option<String>,
    pub extends: Vec<String>,
    pub name: String,
    pub summary: String,
    pub description: String,
    pub developer: String,
    pub license: Option<String>,
    pub categories: Vec<String>,
    pub keywords: Vec<String>,
    pub icon_name: Option<String>,
    pub icon_url: Option<String>,
    pub screenshots: Vec<SecondScreenshotRef>,
    pub releases: Vec<SecondRelease>,
    pub urls: Vec<SecondUrlRef>,
    pub verified: bool,
    pub verified_method: Option<String>,
    pub eol: Option<SecondEolInfo>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct CatalogSnapshot {
    pub entries: Vec<CatalogEntry>,
    pub catalog_files_count: usize,
}

impl CatalogSnapshot {
    pub fn category_counts(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut seen: std::collections::HashSet<(&str, &str)> = std::collections::HashSet::new();
        for e in &self.entries {
            if e.kind == SecondPackageKind::Addon {
                continue;
            }
            for cat in &e.categories {
                if seen.insert((cat.as_str(), e.flatpak_id.as_str())) {
                    *counts.entry(cat.clone()).or_insert(0) += 1;
                }
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        list
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedCatalogFile {
    fingerprint: String,
    entries: Vec<CatalogEntry>,
}

pub fn load_catalogs(env: &FlatpakEnv) -> CatalogSnapshot {
    let files = InstallationRoots::catalog_files(env);
    let mut all_entries = Vec::new();
    let count = files.len();

    for f in files {
        let entries = load_one_file(&env.cache_root, &f);
        all_entries.extend(entries);
    }

    CatalogSnapshot {
        entries: all_entries,
        catalog_files_count: count,
    }
}

pub fn invalidate_catalog_cache(cache_root: &Path) {
    let dir = cache_root.join("catalog");
    if dir.is_dir() {
        let _ = fs::remove_dir_all(&dir);
    }
}

fn file_fingerprint(f: &CatalogFileRef) -> String {
    let (mtime, size) = fs::metadata(&f.path)
        .ok()
        .map(|m| {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            (t, m.len())
        })
        .unwrap_or((0, 0));
    format!(
        "{}:{}:{}:{mtime}:{size}",
        f.scope.key(),
        f.remote,
        f.path.display()
    )
}

fn fnv64(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn load_one_file(cache_root: &Path, f: &CatalogFileRef) -> Vec<CatalogEntry> {
    let fp = file_fingerprint(f);
    let hash = fnv64(&fp);
    let cache_path = cache_root.join("catalog").join(format!("{hash:016x}.json"));

    if let Ok(text) = fs::read_to_string(&cache_path) {
        if let Ok(cached) = serde_json::from_str::<CachedCatalogFile>(&text) {
            if cached.fingerprint == fp {
                return cached.entries;
            }
        }
    }

    let entries = parse_catalog_file(f);
    if !entries.is_empty() {
        if let Some(parent) = cache_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let payload = CachedCatalogFile {
            fingerprint: fp,
            entries: entries.clone(),
        };
        if let Ok(json) = serde_json::to_vec(&payload) {
            let tmp = cache_path.with_extension("tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &cache_path);
            }
        }
    }
    entries
}

pub fn parse_catalog_file(f: &CatalogFileRef) -> Vec<CatalogEntry> {
    let Ok(file) = File::open(&f.path) else {
        return Vec::new();
    };
    let is_gz = f.path.extension().is_some_and(|e| e == "gz");
    let limited: Box<dyn Read> = if is_gz {
        Box::new(GzDecoder::new(file).take(MAX_DECOMPRESSED_BYTES + 1))
    } else {
        Box::new(file.take(MAX_DECOMPRESSED_BYTES + 1))
    };
    let mut buf_reader = BufReader::new(limited);
    let mut raw = Vec::new();
    if let Err(e) = buf_reader.read_to_end(&mut raw) {
        log::warn!(target: "tux-flatpak", "cannot read {}: {e}", f.path.display());
        return Vec::new();
    }
    if raw.len() as u64 > MAX_DECOMPRESSED_BYTES {
        log::warn!(
            target: "tux-flatpak",
            "{} exceeds {MAX_DECOMPRESSED_BYTES} bytes decompressed; truncated",
            f.path.display()
        );
        raw.truncate(MAX_DECOMPRESSED_BYTES as usize);
    }
    let mut entries = parse_appstream_xml(BufReader::new(raw.as_slice()), &f.remote, &f.scope);
    for e in &mut entries {
        if e.arch.is_none() && !f.arch.is_empty() {
            e.arch = Some(f.arch.clone());
        }
    }
    entries
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextField {
    Id,
    Name,
    Summary,
    Developer,
    License,
    Category,
    Keyword,
    Extends,
    Icon,
    Bundle,
    Url,
    ScreenshotImage,
    ScreenshotCaption,
    ReleaseDesc,
    CustomValue,
    Eol,
    DescParagraph,
}

fn attr_val(e: &quick_xml::events::BytesStart<'_>, name: &[u8]) -> Option<String> {
    e.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .and_then(|a| String::from_utf8(a.value.into_owned()).ok())
}

fn lang_attr(e: &quick_xml::events::BytesStart<'_>) -> Option<String> {
    attr_val(e, b"xml:lang")
}

fn entity_char(r: &BytesRef<'_>) -> Option<char> {
    let text = r.decode().ok()?;
    if let Some(num) = text.strip_prefix('#') {
        let value = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(value);
    }
    Some(match text.as_ref() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => return None,
    })
}

pub fn parse_appstream_xml<R: BufRead>(
    reader: R,
    remote: &str,
    scope: &SecondPackageScope,
) -> Vec<CatalogEntry> {
    let mut xml = Reader::from_reader(reader);
    xml.config_mut().trim_text(false);
    let mut buf = Vec::new();
    let mut stack: Vec<Vec<u8>> = Vec::new();

    let mut out = Vec::new();
    let mut cur = CatalogEntry::default();
    let mut in_component = false;
    let mut keep = false;

    let mut field: Option<(TextField, usize)> = None;
    let mut text = String::new();

    // Aux state for nested tags
    let mut cur_lang: Option<String> = None;
    let mut name_has_unlocalized = false;
    let mut summary_has_unlocalized = false;
    let mut desc_parts: Vec<String> = Vec::new();
    let mut cur_icon_type: Option<String> = None;
    let mut cur_url_kind: Option<String> = None;
    let mut cur_custom_key: Option<String> = None;
    let mut custom_map: HashMap<String, String> = HashMap::new();
    let mut cur_bundle_runtime: Option<String> = None;

    let mut cur_shot_url: Option<String> = None;
    let mut cur_shot_caption = String::new();
    let mut cur_shot_w: Option<u32> = None;
    let mut cur_shot_h: Option<u32> = None;
    let mut cur_shot_best_w: u32 = 0;

    let mut cur_release: Option<SecondRelease> = None;
    let mut cur_rel_desc: Vec<String> = Vec::new();

    loop {
        if out.len() >= MAX_ENTRIES_PER_FILE {
            break;
        }
        match xml.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = e.local_name().as_ref().to_vec();
                let parent = stack.last().map(Vec::as_slice).unwrap_or(b"");

                if tag == b"component" {
                    in_component = true;
                    let ctype = attr_val(&e, b"type").unwrap_or_default();
                    let kind = match ctype.as_str() {
                        "desktop-application" | "console-application" | "desktop" | "" => {
                            keep = true;
                            SecondPackageKind::App
                        }
                        "addon" => {
                            keep = true;
                            SecondPackageKind::Addon
                        }
                        _ => {
                            keep = false;
                            SecondPackageKind::App
                        }
                    };
                    cur = CatalogEntry {
                        kind,
                        remote: remote.to_string(),
                        scope: scope.clone(),
                        ..Default::default()
                    };
                    name_has_unlocalized = false;
                    summary_has_unlocalized = false;
                    desc_parts.clear();
                    custom_map.clear();
                    field = None;
                } else if in_component && keep {
                    let lang = lang_attr(&e);
                    let accept_lang = lang.is_none() || lang.as_deref() == Some("en") || lang.as_deref() == Some("C");

                    if tag == b"screenshot" && parent == b"screenshots" {
                        cur_shot_url = None;
                        cur_shot_caption.clear();
                        cur_shot_w = None;
                        cur_shot_h = None;
                        cur_shot_best_w = 0;
                    } else if tag == b"release" && parent == b"releases" {
                        let date = attr_val(&e, b"date")
                            .or_else(|| {
                                attr_val(&e, b"timestamp")
                                    .and_then(|ts| ts.parse::<u64>().ok())
                                    .map(format_unix_date)
                            })
                            .unwrap_or_default();
                        cur_release = Some(SecondRelease {
                            version: attr_val(&e, b"version").unwrap_or_default(),
                            date,
                            kind: attr_val(&e, b"type").unwrap_or_else(|| "stable".into()),
                            description: String::new(),
                        });
                        cur_rel_desc.clear();
                    } else if field.is_none() {
                        let f = match tag.as_slice() {
                            b"id" if parent == b"component" => Some(TextField::Id),
                            b"name" if parent == b"component" && accept_lang => {
                                cur_lang = lang;
                                Some(TextField::Name)
                            }
                            b"name" if parent == b"developer" && accept_lang => {
                                cur_lang = lang;
                                Some(TextField::Developer)
                            }
                            b"developer_name" if parent == b"component" && accept_lang => {
                                cur_lang = lang;
                                Some(TextField::Developer)
                            }
                            b"summary" if parent == b"component" && accept_lang => {
                                cur_lang = lang;
                                Some(TextField::Summary)
                            }
                            b"project_license" if parent == b"component" => Some(TextField::License),
                            b"category" if parent == b"categories" => Some(TextField::Category),
                            b"keyword" if parent == b"keywords" && accept_lang => {
                                Some(TextField::Keyword)
                            }
                            b"extends" if parent == b"component" => Some(TextField::Extends),
                            b"icon" if parent == b"component" => {
                                cur_icon_type = attr_val(&e, b"type");
                                Some(TextField::Icon)
                            }
                            b"bundle" if parent == b"component" => {
                                if attr_val(&e, b"type").as_deref() == Some("flatpak") {
                                    cur_bundle_runtime = attr_val(&e, b"runtime");
                                    Some(TextField::Bundle)
                                } else {
                                    None
                                }
                            }
                            b"url" if parent == b"component" => {
                                cur_url_kind = attr_val(&e, b"type");
                                Some(TextField::Url)
                            }
                            b"image" if parent == b"screenshot" => {
                                cur_shot_w = attr_val(&e, b"width").and_then(|s| s.parse().ok());
                                cur_shot_h = attr_val(&e, b"height").and_then(|s| s.parse().ok());
                                Some(TextField::ScreenshotImage)
                            }
                            b"caption" if parent == b"screenshot" && accept_lang => {
                                Some(TextField::ScreenshotCaption)
                            }
                            b"value" if parent == b"custom" => {
                                cur_custom_key = attr_val(&e, b"key");
                                Some(TextField::CustomValue)
                            }
                            b"eol" if parent == b"component" => Some(TextField::Eol),
                            b"p" | b"li" if stack.iter().any(|s| s == b"description") => {
                                if cur_release.is_some() {
                                    if accept_lang {
                                        Some(TextField::ReleaseDesc)
                                    } else {
                                        None
                                    }
                                } else if accept_lang {
                                    Some(TextField::DescParagraph)
                                } else {
                                    None
                                }
                            }
                            _ => None,
                        };
                        if let Some(f) = f {
                            field = Some((f, stack.len()));
                            text.clear();
                        }
                    }
                }
                stack.push(tag);
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                let tag = local.as_ref();
                let parent = stack.last().map(Vec::as_slice).unwrap_or(b"");
                if tag == b"component" {
                    in_component = false;
                    keep = false;
                    field = None;
                } else if in_component && keep {
                    if tag == b"icon" && parent == b"component" {
                        if attr_val(&e, b"type").as_deref() == Some("stock") {
                            if let Some(n) = attr_val(&e, b"name") {
                                cur.icon_name.get_or_insert(n);
                            }
                        }
                    } else if tag == b"release" && parent == b"releases" {
                        let date = attr_val(&e, b"date")
                            .or_else(|| {
                                attr_val(&e, b"timestamp")
                                    .and_then(|ts| ts.parse::<u64>().ok())
                                    .map(format_unix_date)
                            })
                            .unwrap_or_default();
                        if let Some(ver) = attr_val(&e, b"version") {
                            if cur.releases.len() < 12 {
                                cur.releases.push(SecondRelease {
                                    version: ver,
                                    date,
                                    kind: attr_val(&e, b"type").unwrap_or_else(|| "stable".into()),
                                    description: String::new(),
                                });
                            }
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some((_, depth)) = field {
                    if depth + 1 == stack.len() {
                        if let Ok(s) = t.xml10_content() {
                            text.push_str(&s);
                        }
                    }
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some((_, depth)) = field {
                    if depth + 1 == stack.len() {
                        if let Some(ch) = entity_char(&r) {
                            text.push(ch);
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = e.local_name().as_ref().to_vec();
                if let Some((f, depth)) = field {
                    if stack.len() == depth + 1 {
                        let val = text.trim().to_string();
                        match f {
                            TextField::Id => cur.component_id = val,
                            TextField::Name => {
                                if !val.is_empty() && (cur_lang.is_none() || !name_has_unlocalized) {
                                    cur.name = val;
                                    if cur_lang.is_none() {
                                        name_has_unlocalized = true;
                                    }
                                }
                            }
                            TextField::Summary => {
                                if !val.is_empty() && (cur_lang.is_none() || !summary_has_unlocalized) {
                                    cur.summary = val;
                                    if cur_lang.is_none() {
                                        summary_has_unlocalized = true;
                                    }
                                }
                            }
                            TextField::Developer => {
                                if !val.is_empty() && cur.developer.is_empty() {
                                    cur.developer = val;
                                }
                            }
                            TextField::License => {
                                if !val.is_empty() {
                                    cur.license = Some(val);
                                }
                            }
                            TextField::Category => {
                                if !val.is_empty() && !cur.categories.contains(&val) {
                                    cur.categories.push(val);
                                }
                            }
                            TextField::Keyword => {
                                if !val.is_empty() && !cur.keywords.contains(&val) {
                                    cur.keywords.push(val);
                                }
                            }
                            TextField::Extends => {
                                if !val.is_empty() && !cur.extends.contains(&val) {
                                    cur.extends.push(val);
                                }
                            }
                            TextField::Icon => {
                                if !val.is_empty() {
                                    match cur_icon_type.as_deref() {
                                        Some("remote") => {
                                            if val.starts_with("https://") {
                                                cur.icon_url = Some(val);
                                            }
                                        }
                                        Some("cached") | Some("stock") | _ => {
                                            cur.icon_name.get_or_insert(val);
                                        }
                                    }
                                }
                            }
                            TextField::Bundle => {
                                if !val.is_empty() {
                                    cur.bundle_ref = Some(val.clone());
                                    if let Some((kind, id, arch, branch)) = parse_bundle_ref(&val) {
                                        if cur.kind != SecondPackageKind::Addon {
                                            cur.kind = kind;
                                        }
                                        cur.flatpak_id = id;
                                        if !arch.is_empty() {
                                            cur.arch = Some(arch);
                                        }
                                        if !branch.is_empty() {
                                            cur.branch = Some(branch);
                                        }
                                    }
                                    if let Some(rt) = cur_bundle_runtime.take() {
                                        cur.runtime = Some(rt);
                                    }
                                }
                            }
                            TextField::Url => {
                                if val.starts_with("https://") || val.starts_with("http://") {
                                    let kind = cur_url_kind.take().unwrap_or_else(|| "homepage".into());
                                    cur.urls.push(SecondUrlRef { kind, url: val });
                                }
                            }
                            TextField::ScreenshotImage => {
                                if val.starts_with("https://") {
                                    let w = cur_shot_w.unwrap_or(0);
                                    let replace = cur_shot_url.is_none()
                                        || (w > cur_shot_best_w && w <= 1600)
                                        || (cur_shot_best_w > 1600 && w > 0 && w < cur_shot_best_w);
                                    if replace {
                                        cur_shot_url = Some(val);
                                        cur_shot_best_w = w;
                                    }
                                }
                            }
                            TextField::ScreenshotCaption => {
                                if !val.is_empty() && cur_shot_caption.is_empty() {
                                    cur_shot_caption = val;
                                }
                            }
                            TextField::ReleaseDesc => {
                                if !val.is_empty() {
                                    cur_rel_desc.push(val);
                                }
                            }
                            TextField::CustomValue => {
                                if let Some(k) = cur_custom_key.take() {
                                    custom_map.insert(k, val);
                                }
                            }
                            TextField::Eol => {
                                if !val.is_empty() {
                                    cur.eol = Some(SecondEolInfo {
                                        message: val,
                                        rebase_to: None,
                                    });
                                }
                            }
                            TextField::DescParagraph => {
                                if !val.is_empty() {
                                    desc_parts.push(val);
                                }
                            }
                        }
                        field = None;
                        text.clear();
                        cur_lang = None;
                    }
                }

                if in_component && keep {
                    let parent = stack.get(stack.len().saturating_sub(2)).map(Vec::as_slice).unwrap_or(b"");
                    if tag == b"screenshot" && parent == b"screenshots" {
                        if let Some(url) = cur_shot_url.take() {
                            if cur.screenshots.len() < 12 {
                                cur.screenshots.push(SecondScreenshotRef {
                                    url,
                                    caption: std::mem::take(&mut cur_shot_caption),
                                    width: cur_shot_w,
                                    height: cur_shot_h,
                                });
                            }
                        }
                    } else if tag == b"release" && parent == b"releases" {
                        if let Some(mut rel) = cur_release.take() {
                            rel.description = cur_rel_desc.join("\n");
                            if cur.releases.len() < 12 {
                                cur.releases.push(rel);
                            }
                        }
                    }
                }

                stack.pop();
                if tag == b"component" {
                    if in_component && keep {
                        finalize_component(&mut cur, &desc_parts, &custom_map);
                        if !cur.flatpak_id.is_empty() {
                            out.push(std::mem::take(&mut cur));
                        }
                    }
                    in_component = false;
                    keep = false;
                    field = None;
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                log::warn!(target: "tux-flatpak", "XML parse stopped safely: {e}");
                break;
            }
            _ => {}
        }
        buf.clear();
    }
    out
}

fn finalize_component(
    cur: &mut CatalogEntry,
    desc_parts: &[String],
    custom: &HashMap<String, String>,
) {
    if cur.flatpak_id.is_empty() {
        cur.flatpak_id = cur.component_id.clone();
    }
    cur.description = desc_parts.join("\n\n");
    if custom
        .get("flathub::verification::verified")
        .is_some_and(|v| v.eq_ignore_ascii_case("true"))
    {
        cur.verified = true;
        cur.verified_method = custom
            .get("flathub::verification::website")
            .or_else(|| custom.get("flathub::verification::login_name"))
            .or_else(|| custom.get("flathub::verification::method"))
            .cloned();
    }
    let eol_msg = custom
        .get("flathub::EOL")
        .or_else(|| custom.get("EOL"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let eol_rebase = custom
        .get("flathub::EOLRebase")
        .or_else(|| custom.get("EOLRebase"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if eol_msg.is_some() || eol_rebase.is_some() {
        let existing_msg = cur.eol.as_ref().map(|e| e.message.clone()).unwrap_or_default();
        cur.eol = Some(SecondEolInfo {
            message: eol_msg.unwrap_or(existing_msg),
            rebase_to: eol_rebase,
        });
    }
}

/// `"app/org.mozilla.firefox/x86_64/stable"` -> `(App, "org.mozilla.firefox", "x86_64", "stable")`.
pub(crate) fn parse_bundle_ref(bundle: &str) -> Option<(SecondPackageKind, String, String, String)> {
    let parts: Vec<&str> = bundle.trim().split('/').collect();
    if parts.len() >= 4 {
        let kind = match parts[0] {
            "runtime" => SecondPackageKind::Runtime,
            _ => SecondPackageKind::App,
        };
        return Some((
            kind,
            parts[1].to_string(),
            parts[2].to_string(),
            parts[3].to_string(),
        ));
    }
    if parts.len() == 1 && !parts[0].is_empty() {
        return Some((
            SecondPackageKind::App,
            parts[0].to_string(),
            String::new(),
            String::new(),
        ));
    }
    None
}

fn format_unix_date(secs: u64) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn parses_appstream_components_addons_and_malformed_xml_safely() {
        let xml = r#"<?xml version="1.0"?>
<components>
  <component type="desktop-application">
    <id>org.mozilla.firefox</id>
    <name>Firefox</name>
    <name xml:lang="fr">Firefox FR</name>
    <summary>Fast web browser</summary>
    <description><p>Browse the web.</p></description>
    <developer><name>Mozilla</name></developer>
    <categories><category>Network</category><category>WebBrowser</category></categories>
    <keywords><keyword>browser</keyword></keywords>
    <icon type="cached">org.mozilla.firefox.png</icon>
    <icon type="remote">https://dl.flathub.org/media/icons/128x128/org.mozilla.firefox.png</icon>
    <screenshots>
      <screenshot><image width="1200" height="800">https://dl.flathub.org/shot1.png</image><caption>Main</caption></screenshot>
    </screenshots>
    <releases><release version="135.0" date="2026-01-10"/></releases>
    <url type="homepage">https://firefox.com</url>
    <custom><value key="flathub::verification::verified">true</value><value key="flathub::verification::website">mozilla.org</value></custom>
    <bundle type="flatpak" runtime="org.freedesktop.Platform/x86_64/24.08">app/org.mozilla.firefox/x86_64/stable</bundle>
  </component>
  <component type="addon">
    <id>org.mozilla.firefox.ffmpeg</id>
    <extends>org.mozilla.firefox</extends>
    <name>FFmpeg Extension</name>
    <summary>Codec support</summary>
    <bundle type="flatpak">runtime/org.mozilla.firefox.ffmpeg/x86_64/24.08</bundle>
  </component>
  <component type="generic">
    <id>ignored.component</id>
  </component>
</components>"#;

        let items = parse_appstream_xml(BufReader::new(xml.as_bytes()), "flathub", &SecondPackageScope::User);
        assert_eq!(items.len(), 2);
        let ff = &items[0];
        assert_eq!(ff.component_id, "org.mozilla.firefox");
        assert_eq!(ff.flatpak_id, "org.mozilla.firefox");
        assert_eq!(ff.name, "Firefox");
        assert_eq!(ff.developer, "Mozilla");
        assert!(ff.verified);
        assert_eq!(ff.verified_method.as_deref(), Some("mozilla.org"));
        assert_eq!(ff.screenshots.len(), 1);
        assert_eq!(ff.releases[0].version, "135.0");

        let addon = &items[1];
        assert_eq!(addon.kind, SecondPackageKind::Addon);
        assert_eq!(addon.extends, ["org.mozilla.firefox"]);

        // Truncated/malformed XML must not panic
        let broken = r#"<components><component type="desktop-application"><id>org.broken.App</id><name>Broken"#;
        let _ = parse_appstream_xml(BufReader::new(broken.as_bytes()), "flathub", &SecondPackageScope::User);
    }

    #[test]
    fn reads_gzip_catalog_and_caches_per_file() {
        let dir = std::env::temp_dir().join(format!("tux-fp-cat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let active = dir.join("user/appstream/flathub/x86_64/active");
        fs::create_dir_all(&active).unwrap();
        let gz_path = active.join("appstream.xml.gz");
        let xml = br#"<?xml version="1.0"?><components><component type="desktop-application"><id>org.test.App</id><name>Test App</name><summary>Sum</summary><bundle type="flatpak">app/org.test.App/x86_64/stable</bundle></component></components>"#;
        let mut enc = GzEncoder::new(File::create(&gz_path).unwrap(), Compression::default());
        enc.write_all(xml).unwrap();
        enc.finish().unwrap();

        let env = FlatpakEnv {
            user_root: dir.join("user"),
            system_root: dir.join("system"),
            cache_root: dir.join("cache"),
            ..Default::default()
        };
        let snap = load_catalogs(&env);
        assert_eq!(snap.entries.len(), 1);
        assert_eq!(snap.entries[0].flatpak_id, "org.test.App");
        let _ = fs::remove_dir_all(&dir);
    }
}
