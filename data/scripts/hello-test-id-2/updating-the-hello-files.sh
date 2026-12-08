#!/bin/bash
# The custom update flow preloads the answers saved by the install, so the
# greeting chosen back then is still available here.
mkdir -p "$HOME/.local/share/tux-hello"
echo "${TUX_VAR_GREETING:-Hello} from Tux Store (updated on $(date +%Y-%m-%d))" > "$HOME/.local/share/tux-hello/hello.txt"
echo "updated from ${TUX_VAR_PREVIOUS_VERSION:-unknown} to ${TUX_VAR_INSTALLED_VERSION:-unknown}" > "$HOME/.local/share/tux-hello/updated.txt"
echo "hello.txt rewritten; previous version: ${TUX_VAR_PREVIOUS_VERSION:-unknown}; new version: ${TUX_VAR_INSTALLED_VERSION:-unknown}"
