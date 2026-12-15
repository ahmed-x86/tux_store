#!/bin/bash
for t in pkexec curl systemctl; do
    command -v "$t" >/dev/null 2>&1 || { echo "The required tool '$t' is missing."; exit 0; }
done

pkg_mgr=""
if command -v pacman >/dev/null 2>&1; then
    pkg_mgr="pacman"
    [ ! -e /var/lib/pacman/db.lck ] || { echo "pacman is locked (/var/lib/pacman/db.lck exists). Wait for any other package manager to finish, then try again."; exit 0; }
elif command -v apt-get >/dev/null 2>&1; then
    pkg_mgr="apt"
    [ ! -e /var/lib/dpkg/lock-frontend ] || { echo "apt is locked (/var/lib/dpkg/lock-frontend exists). Wait for any other package manager to finish, then try again."; exit 0; }
elif command -v dnf >/dev/null 2>&1; then
    pkg_mgr="dnf"
else
    echo "Unsupported package manager. Supported: pacman, apt, dnf."
    exit 0
fi

case " ${TUX_VAR_COMPONENTS:-} " in
    *" warp "*)
        if ! command -v warp-cli >/dev/null 2>&1 && [ "$pkg_mgr" = "pacman" ]; then
            if ! pacman -Si cloudflare-warp-bin >/dev/null 2>&1; then
                missing=""
                for t in git makepkg fakeroot bsdtar; do
                    command -v "$t" >/dev/null 2>&1 || missing="$missing $t"
                done
                if [ -n "$missing" ]; then
                    echo "To build cloudflare-warp-bin from AUR, install missing tools first:$missing (sudo pacman -S --needed base-devel git)"
                    exit 0
                fi
            fi
        fi
        ;;
esac

echo ""
