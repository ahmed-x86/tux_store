#!/bin/bash
# Pre-flight checks.  Usage: check-requirements.sh <install|update|remove>
# Prints the problem(s) and exits 0; prints nothing when everything is fine.
export LC_ALL=C
MODE="${1:-install}"
COMPS=" ${TUX_VAR_COMPONENTS:-} "
has_comp() { case "$COMPS" in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
have() { command -v "$1" >/dev/null 2>&1; }

problems=""
add() { problems="${problems:+$problems$'\n'}$1"; }

for t in pkexec systemctl pacman; do
    have "$t" || add "The required tool '$t' is missing."
done
[ ! -e /var/lib/pacman/db.lck ] || add "pacman is locked (/var/lib/pacman/db.lck exists). Wait for any other package manager to finish, then try again."

if [ "$MODE" != "remove" ]; then
    have curl || add "The required tool 'curl' is missing (sudo pacman -S curl)."
    [ "$(id -u)" -ne 0 ] || add "Run Tux Store as your normal user, not as root (makepkg refuses to build as root)."

    if has_comp warp && have pacman; then
        owner=""
        if have warp-cli; then owner="$(pacman -Qqo "$(command -v warp-cli)" 2>/dev/null | head -n1 || true)"; fi
        # WARP is managed by us when absent or owned by cloudflare-warp-bin; if it is not in a repo it must be built from the AUR.
        if { ! have warp-cli || [ "$owner" = "cloudflare-warp-bin" ]; } && ! pacman -Si cloudflare-warp-bin >/dev/null 2>&1; then
            missing=""
            for t in git makepkg fakeroot bsdtar runuser; do have "$t" || missing="$missing $t"; done
            [ -z "$missing" ] || add "cloudflare-warp-bin must be built from the AUR. Install the missing tools first:$missing (sudo pacman -S --needed base-devel git)"
            code="$(curl -sS -o /dev/null -I --max-time 8 -w '%{http_code}' https://aur.archlinux.org/ 2>/dev/null || true)"
            case "$code" in ""|000) add "Cannot reach aur.archlinux.org. Check your internet connection and try again." ;; esac
        fi
    fi
fi

[ -z "$problems" ] || printf '%s\n' "$problems"
exit 0
