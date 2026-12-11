//! `-open-page` deep links: open any screen of the store from the command
//! line.
//!
//! The host executable only routes `-open-page` here; the actual navigation is
//! a normal [`crate::state::State`] method, exactly like a click. Data that is
//! not loaded yet (a category's rows, a package's add-ons) is fetched by the
//! usual message-bus request and the page opens when the answer arrives.
//!
//! The syntax is documented in `DOCS/OPEN_CLI.md`.

use crate::state::State;

/// One parsed CLI page request. Page names are matched case-insensitively and
/// `_` / spaces are treated like `-`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Page {
    Home,
    Search(String),
    Package(String),
    Addon(String),
    PackageAddons(String),
    Categories,
    Category(String),
    Groups,
    Group(String),
    Repositories,
    Repository(String),
    Updates,
    Installed,
    Settings(Option<String>),
    SecondSettings(Option<String>),
}

/// Entry point called by `app::run` when the first argument is `-open-page`.
///
/// It takes the live state instead of calling `with_state` itself: the caller
/// already holds the state borrow (`with_state` is not re-entrant).
pub fn apply(st: &mut State, args: Vec<String>) {
    match parse(&args) {
        Ok(page) => {
            log::info!("[ui] -open-page {page:?}");
            run(st, page);
        }
        Err(message) => eprintln!("tux-store: {message}"),
    }
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['_', ' '], "-")
}

fn required(args: &[String], what: &str) -> Result<String, String> {
    args.iter()
        .map(|arg| arg.trim())
        .find(|arg| !arg.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("-open-page needs {what}"))
}

fn parse(args: &[String]) -> Result<Page, String> {
    let Some(page) = args.first() else {
        return Err("-open-page needs a page name".into());
    };
    let rest = &args[1..];
    let key = normalize(page);
    match key.as_str() {
        // Main screens
        "home" => Ok(Page::Home),
        "search" | "find" => Ok(Page::Search(required(rest, "a search query")?)),
        "updates" | "update" => Ok(Page::Updates),
        "installed" | "install" => Ok(Page::Installed),

        // Package pages. The misspelled spellings are accepted on purpose:
        // they are easy to type and the aliases cost nothing.
        "package" | "pkg" | "details" | "package-details" | "package-detelis"
        | "packge-details" | "packge-detelis" => {
            Ok(Page::Package(required(rest, "a package name")?))
        }

        // Add-on package page (an interactive script) and the add-ons list of
        // a normal package.
        "addon" | "add-on" | "script" | "addon-package" | "add-on-package" => {
            Ok(Page::Addon(required(rest, "an add-on id or title")?))
        }
        "addons" | "add-ons" | "package-addons" | "package-addon" | "pkg-addons" => {
            Ok(Page::PackageAddons(required(rest, "a package name")?))
        }

        // Side menu
        "categories" | "cats" | "category-list" => Ok(Page::Categories),
        "category" | "categorie" => Ok(Page::Category(required(rest, "a category id or title")?)),
        "groups" | "group-list" => Ok(Page::Groups),
        "group" | "groupe" => Ok(Page::Group(required(rest, "a group id or title")?)),
        "repos" | "repositories" | "repository-list" => Ok(Page::Repositories),
        "repo" | "repository" => Ok(Page::Repository(required(rest, "a repository id or name")?)),

        // Settings
        "settings" | "setting" | "preferences" => {
            let section = rest.iter().map(|s| s.trim()).find(|s| !s.is_empty());
            if section.is_some_and(|s| {
                matches!(
                    normalize(s).as_str(),
                    "second" | "second-package-managers" | "second-managers" | "managers"
                )
            }) {
                let manager = rest
                    .iter()
                    .skip(1)
                    .map(|s| s.trim())
                    .find(|s| !s.is_empty())
                    .map(str::to_string);
                Ok(Page::SecondSettings(manager))
            } else {
                Ok(Page::Settings(section.map(str::to_string)))
            }
        }
        "second-settings" | "second-package-managers" | "managers" => {
            let manager = rest
                .iter()
                .map(|s| s.trim())
                .find(|s| !s.is_empty())
                .map(str::to_string);
            Ok(Page::SecondSettings(manager))
        }

        other => Err(format!("unknown -open-page page {other:?}")),
    }
}

fn run(st: &mut State, page: Page) {
    match page {
        Page::Home => st.open_home_page(),
        Page::Search(query) => st.open_search_page(&query),
        Page::Package(name) => {
            st.open_by_name(name);
        }
        Page::Addon(target) => st.open_addon_page(&target),
        Page::PackageAddons(name) => st.open_package_addons_page(&name),
        Page::Categories => st.open_browse_target(0, ""),
        Page::Category(target) => st.open_browse_target(0, &target),
        Page::Groups => st.open_browse_target(1, ""),
        Page::Group(target) => st.open_browse_target(1, &target),
        Page::Repositories => st.open_browse_target(2, ""),
        Page::Repository(target) => st.open_browse_target(2, &target),
        Page::Updates => st.open_updates_page(),
        Page::Installed => st.open_installed_page(),
        Page::Settings(section) => st.open_settings_page(section.as_deref().unwrap_or("")),
        Page::SecondSettings(manager) => st.open_second_settings_page(manager.as_deref()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_documented_spellings_parse() {
        assert_eq!(
            parse(&args(&["search", "firefox"])),
            Ok(Page::Search("firefox".into()))
        );
        assert_eq!(
            parse(&args(&["packge-detelis", "firefox"])),
            Ok(Page::Package("firefox".into()))
        );
        assert_eq!(parse(&args(&["categories"])), Ok(Page::Categories));
        assert_eq!(
            parse(&args(&["categorie", "artcraft"])),
            Ok(Page::Category("artcraft".into()))
        );
        assert_eq!(parse(&args(&["repos"])), Ok(Page::Repositories));
        assert_eq!(
            parse(&args(&["repo", "core"])),
            Ok(Page::Repository("core".into()))
        );
    }

    #[test]
    fn page_names_ignore_case_dashes_and_underscores() {
        assert_eq!(parse(&args(&["Search", "x"])), Ok(Page::Search("x".into())));
        assert_eq!(
            parse(&args(&["PACKAGE_DETAILS", "x"])),
            Ok(Page::Package("x".into()))
        );
    }

    #[test]
    fn settings_sections_and_managers_are_separate_pages() {
        assert_eq!(parse(&args(&["settings"])), Ok(Page::Settings(None)));
        assert_eq!(
            parse(&args(&["settings", "engine"])),
            Ok(Page::Settings(Some("engine".into())))
        );
        assert_eq!(
            parse(&args(&["settings", "second"])),
            Ok(Page::SecondSettings(None))
        );
        assert_eq!(
            parse(&args(&["settings", "second", "flatpak"])),
            Ok(Page::SecondSettings(Some("flatpak".into())))
        );
        assert_eq!(
            parse(&args(&["second-settings", "snap"])),
            Ok(Page::SecondSettings(Some("snap".into())))
        );
    }

    #[test]
    fn a_missing_argument_is_an_error_not_a_silent_page() {
        assert!(parse(&args(&["search"])).is_err());
        assert!(parse(&args(&["package", "  "])).is_err());
        assert!(parse(&args(&[])).is_err());
    }

    #[test]
    fn unknown_pages_are_rejected() {
        assert!(parse(&args(&["nope"])).is_err());
    }

    #[test]
    fn package_addons_and_addon_packages_are_distinct() {
        assert_eq!(
            parse(&args(&["package-addons", "firefox"])),
            Ok(Page::PackageAddons("firefox".into()))
        );
        assert_eq!(
            parse(&args(&["addon", "nvidia-drivers-id-1"])),
            Ok(Page::Addon("nvidia-drivers-id-1".into()))
        );
    }
}
