# Fedora-family spec file (Fedora, RHEL, CentOS Stream, Rocky, AlmaLinux).
#
# Built by .github/workflows/release.yml in a `fedora` container, driven by
# packaging/build-rpm.sh (the source tarball is produced there from the git
# checkout; `@VERSION@` is the placeholder the script substitutes with the
# real version before rpmbuild runs). The build uses the same flags as the
# portable artifacts: --profile dist with --no-default-features (no libalpm
# engine, glibc-2.35 baseline), so the RPM can also be installed on older
# RHEL-family systems.
#
# Install layout must match the module loader's expectations
# (TUX_MODULE_DIR -> exe dir -> <exe>/../lib/tux-store):
#   /usr/bin/tux-store
#   /usr/lib/tux-store/libtux_*.so
#   /usr/share/tux-store/{data,data_apt,data_dnf}

Name:           tux-store
Version:        @VERSION@
# No %{?dist} suffix so the file name is predictable in CI.
Release:        1
Summary:        Native Rust + Slint software store (RPM build)
License:        GPL-3.0-or-later
URL:            https://github.com/ahmed-x86/tux_store
Source0:        tux-store-%{version}.tar.gz
BuildRequires:  cargo, rust, make, pkgconf, fontconfig-devel, libxkbcommon-devel, libX11-devel, libXrandr-devel, libXi-devel, libXcursor-devel, wayland-devel, mesa-libGL-devel, dnf, rpm-build
Requires:       fontconfig, libxkbcommon, mesa-libGL, curl, polkit, util-linux, xdg-utils, dnf, rpm

%description
A lightweight, native app-store style front end for package managers, written
in Rust with a Slint interface. This RPM ships the dnf/rpm adapter (which
shells out to dnf and rpm; no libdnf or librpm is linked) plus the standalone
add-on scripts. It has no libalpm engine; Arch Linux users should use the
.pkg.tar.zst package, which includes the pacman / libalpm adapters.

# ── Build stage ──────────────────────────────────────────────────────────────
# cargo "dist" profile: opt-level=z + fat LTO + codegen-units=1 (smallest
# binary), same as packaging/PKGBUILD and packaging/build-portable.sh.
# --no-default-features drops the `libalpm` feature: the alpm crate is not
# compiled in, so nothing links libalpm.so.
%prep
%setup -q

%build
cargo build --profile dist --workspace --no-default-features

# ── Install stage ────────────────────────────────────────────────────────────
%install
mkdir -p %{buildroot}/usr/bin \
         %{buildroot}/usr/lib/tux-store \
         %{buildroot}/usr/share/tux-store \
         %{buildroot}/usr/share/applications
install -m755 target/dist/tux-store        %{buildroot}/usr/bin/tux-store
install -m755 target/dist/libtux_*.so      %{buildroot}/usr/lib/tux-store/
cp -r data/. %{buildroot}/usr/share/tux-store/
cp -r data_apt %{buildroot}/usr/share/tux-store/data_apt
cp -r data_dnf %{buildroot}/usr/share/tux-store/data_dnf
install -m644 packaging/tux-store.desktop %{buildroot}/usr/share/applications/tux-store.desktop

%files
/usr/bin/tux-store
/usr/lib/tux-store/*
/usr/share/tux-store/*
/usr/share/applications/tux-store.desktop

%changelog
* Thu Dec 03 2026 Tux Store Team <tux-store@example.com> - 0.17.0-1
- First RPM: Fedora/RHEL-family build next to the Arch and Ubuntu jobs.
