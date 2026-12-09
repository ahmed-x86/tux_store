//! Bus types → Slint structs (and back).

use crate::{
    UiAddon, UiDowngrade, UiMetaMember, UiPackage, UiPackageDependency, UiPackageDetails,
    UiScriptButton, UiScriptOption, UiScriptView, UiSpecialCase, UiTaxonomyEntry, UiUpdate,
};
use slint::{Image, ModelRc, VecModel};
use std::rc::Rc;
use tux_abi::text::{format_size, prettify_name};
use tux_abi::script::{ButtonStyle, InputKind, Tone};
use tux_abi::{
    DowngradeEntry, MetaMember, Package, PackageDetails, ScriptViewData, SpecialCase,
    TaxonomyEntry, UpdateEntry,
};

pub fn to_ui(p: &Package, icon: Option<&Image>) -> UiPackage {
    // Scripts carry a real title; pacman packages get one derived from the name.
    let has_title = !p.title.is_empty();
    let pretty = if has_title { p.title.clone() } else { prettify_name(&p.name) };
    UiPackage {
        name: p.name.as_str().into(),
        pretty_name: pretty.as_str().into(),
        repo: p.repo.as_str().into(),
        version: p.version.as_str().into(),
        description: p.description.as_str().into(),
        installed: p.installed,
        installed_version: p.installed_version.as_str().into(),
        update_available: p.update_available,
        icon: icon.cloned().unwrap_or_default(),
        is_same_name: has_title || pretty.to_lowercase() == p.name.to_lowercase(),
    }
}

pub fn from_ui(p: &UiPackage) -> Package {
    Package {
        name: p.name.to_string(),
        repo: p.repo.to_string(),
        version: p.version.to_string(),
        description: p.description.to_string(),
        installed: p.installed,
        installed_version: p.installed_version.to_string(),
        update_available: p.update_available,
        // A script's page must keep its real title (the card shows it).
        title: if p.repo == "script" { p.pretty_name.to_string() } else { String::new() },
    }
}

fn meta_member(m: &MetaMember) -> UiMetaMember {
    let package = Package {
        name: m.name.clone(),
        title: String::new(),
        repo: m.repo.clone(),
        version: m.version.clone(),
        description: m.description.clone(),
        installed: m.installed,
        ..Default::default()
    };
    UiMetaMember {
        pkg: to_ui(&package, None),
        repo_version: if m.repo.is_empty() {
            m.version.clone()
        } else {
            format!("{} · {}", m.repo, m.version)
        }
        .into(),
        installed: m.installed,
        size_str: format_size(if m.installed { m.installed_size } else { m.download_size }).into(),
        will_install: m.will_install,
    }
}

pub fn details(d: &PackageDetails, package_installed: bool) -> UiPackageDetails {
    let total = d.total_footprint() as f32;
    let (installed_ratio, new_ratio, app_ratio) = if total > 0.0 {
        (d.installed_deps as f32 / total, d.new_deps as f32 / total, d.app_size as f32 / total)
    } else {
        (0.0, 0.0, 1.0)
    };
    let deps: Vec<UiPackageDependency> = d
        .dependencies
        .iter()
        .map(|x| UiPackageDependency {
            name: x.name.as_str().into(),
            size_str: format_size(x.size_bytes).into(),
            installed: x.installed,
        })
        .collect();
    let members: Vec<UiMetaMember> = d.members.iter().map(meta_member).collect();
    let installed_members = d.members.iter().filter(|m| m.installed).count();
    let to_install = d.members.iter().filter(|m| m.will_install).count();
    let member_download: u64 = d.members.iter().filter(|m| m.will_install).map(|m| m.download_size).sum();
    let meta_summary = format!(
        "{} packages · {} installed · {} will be installed ({})",
        d.members.len(),
        installed_members,
        to_install,
        format_size(member_download)
    );
    let missing = if package_installed {
        let names: Vec<&str> = d.members.iter().filter(|m| !m.installed).map(|m| m.name.as_str()).collect();
        if names.is_empty() {
            String::new()
        } else {
            format!("Missing members: {} ({})", names.join(", "), names.len())
        }
    } else {
        String::new()
    };
    UiPackageDetails {
        app_size_str: format_size(d.app_size).into(),
        dependencies: ModelRc::new(VecModel::from(deps)),
        installed_deps_size_str: format_size(d.installed_deps).into(),
        new_deps_size_str: format_size(d.new_deps).into(),
        download_size_str: format_size(d.total_download).into(),
        installed_ratio,
        new_ratio,
        app_ratio,
        total_download_str: format_size(d.total_download).into(),
        total_installed_str: format_size(d.total_installed).into(),
        net_upgrade_str: if d.net_upgrade == 0 {
            "0 B".into()
        } else {
            format!("+{}", format_size(d.net_upgrade)).into()
        },
        is_loading: false,
        plan_ok: d.plan_ok,
        is_meta: d.is_meta,
        members: ModelRc::new(VecModel::from(members)),
        meta_summary_str: meta_summary.into(),
        meta_missing_str: missing.into(),
        meta_install_count: to_install as i32,
    }
}

pub fn special(s: Option<SpecialCase>) -> UiSpecialCase {
    let Some(sc) = s else {
        return UiSpecialCase::default();
    };
    let items: Vec<UiAddon> = sc
        .items
        .iter()
        .map(|a| UiAddon { name: a.label.as_str().into(), pkg_name: a.package.as_str().into() })
        .collect();
    UiSpecialCase {
        is_special: !items.is_empty(),
        type_name: sc.kind.as_str().into(),
        items: ModelRc::new(VecModel::from(items)),
        is_addon_for: sc.addon_for.unwrap_or_default().into(),
    }
}

pub fn update(u: &UpdateEntry) -> UiUpdate {
    UiUpdate {
        name: u.name.as_str().into(),
        old_version: u.old_version.as_str().into(),
        new_version: u.new_version.as_str().into(),
    }
}

pub fn downgrade(d: &DowngradeEntry, checked: bool) -> UiDowngrade {
    UiDowngrade {
        name: d.name.as_str().into(),
        repo: d.repo.as_str().into(),
        local_version: d.local_version.as_str().into(),
        repo_version: d.repo_version.as_str().into(),
        checked,
    }
}

/// One row of the side menu. `icon` is the picture already loaded under
/// `entry.icon` (icon-theme name); absent icons fall back to the first letter.
pub fn taxonomy(e: &TaxonomyEntry, icon: Option<&Image>, expanded: bool) -> UiTaxonomyEntry {
    let initial: String = e.title.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    UiTaxonomyEntry {
        id: e.id.as_str().into(),
        title: e.title.as_str().into(),
        subtitle: e.subtitle.as_str().into(),
        badge: e.badge.as_str().into(),
        packages: e.packages as i32,
        installed: e.installed as i32,
        icon: icon.cloned().unwrap_or_default(),
        icon_key: e.icon.as_str().into(),
        initial: initial.as_str().into(),
        depth: e.depth as i32,
        parent: e.parent.as_str().into(),
        expandable: e.expandable,
        expanded,
    }
}

/// The screen plus its options model, which the caller keeps to tick boxes and
/// to fill in pictures as they arrive. `icon` looks up pictures loaded so far
/// by name.
pub fn script_view(
    v: &ScriptViewData,
    icon: impl Fn(&str) -> Option<Image>,
) -> (UiScriptView, Rc<VecModel<UiScriptOption>>) {
    let options: Vec<UiScriptOption> = v
        .options
        .iter()
        .map(|o| UiScriptOption {
            label: o.label.as_str().into(),
            hint: o.hint.as_str().into(),
            icon: icon(&o.icon).unwrap_or_default(),
            has_icon: !o.icon.is_empty(),
            icon_key: o.icon.as_str().into(),
            checked: o.checked,
        })
        .collect();
    let options = Rc::new(VecModel::from(options));
    let buttons: Vec<UiScriptButton> = v
        .buttons
        .iter()
        .map(|b| UiScriptButton {
            label: b.label.as_str().into(),
            style: match b.style {
                ButtonStyle::Primary => 0,
                ButtonStyle::Secondary => 1,
                ButtonStyle::Danger => 2,
            },
            needs_selection: b.needs_selection,
        })
        .collect();
    let view = UiScriptView {
        script_title: v.script_title.as_str().into(),
        title: v.title.as_str().into(),
        message: v.message.as_str().into(),
        tone: match v.tone {
            Tone::Info => 0,
            Tone::Warning => 1,
            Tone::Error => 2,
            Tone::Success => 3,
        },
        options: ModelRc::from(options.clone()),
        buttons: ModelRc::new(VecModel::from(buttons)),
        busy: v.busy,
        multi: v.multi,
        min_select: v.min_select as i32,
        link_label: v.link_label.as_str().into(),
        link_url: v.link_url.as_str().into(),
        input_kind: match &v.input {
            None => 0,
            Some(i) if i.rules.kind == InputKind::Path => 2,
            Some(_) => 1,
        },
        input_placeholder: v.input.as_ref().map_or("", |i| i.placeholder.as_str()).into(),
    };
    (view, options)
}
