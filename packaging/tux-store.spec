# Fedora-family spec file (Fedora, RHEL, CentOS Stream, Rocky, AlmaLinux).
#
# Built by .github/workflows/release.yml in a `fedora` container via
# packaging/build-rpm.sh. The script compiles with `--profile dist
# --features tux-prime-package-manager/portable` (no libalpm engine), stages the files and passes
# the staging directory to this spec as `tux_payload`. rpmbuild only copies
# the payload into the buildroot, so no build-directory assumptions are made.
#
# Layout matches the module loader (TUX_MODULE_DIR -> exe dir ->
# <exe>/../lib/tux-store):
#   /usr/bin/tux-store
#   /usr/lib/tux-store/libtux_*.so
#   /usr/share/tux-store/{scripts,pacman,apt,dnf}  (data trees under /usr/share/tux-store)

Name:           tux-store
Version:        @VERSION@
Release:        1
Summary:        Native Rust + Slint software store (RPM build)
License:        GPL-3.0-or-later
URL:            https://github.com/ahmed-x86/tux_store
BuildArch:      x86_64
Requires:       fontconfig, libxkbcommon, mesa-libGL, curl, polkit, util-linux, xdg-utils, dnf, rpm

# Cargo already strips the binaries in the "dist" profile: no debuginfo to
# generate and no brp-strip work needed inside rpmbuild.
%global debug_package %{nil}

%description
A lightweight, native app-store style front end for package managers, written
in Rust with a Slint interface. This RPM ships the dnf/rpm adapter (which
shells out to dnf and rpm; no libdnf or librpm is linked) plus the standalone
add-on scripts. It has no libalpm engine; Arch Linux users should use the
.pkg.tar.zst package, which includes the pacman / libalpm adapters.

%install
cp -a %{tux_payload}/usr %{buildroot}/

%files
/usr/bin/tux-store
/usr/lib/tux-store/*
/usr/share/tux-store/*
/usr/share/applications/tux-store.desktop
/usr/share/icons/hicolor/scalable/apps/penguin_bag_clean.svg

%changelog
* Thu Dec 03 2026 Tux Store Team <tux-store@example.com> - 0.17.0-1
- First RPM: Fedora/RHEL-family build next to the Arch and Ubuntu jobs.
