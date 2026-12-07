#!/bin/bash
# Prints only the packages that are still missing (one line, space separated).
want="podman $TUX_VAR_TOOLS"
missing=""; unknown=""
docker_installed() {
  for p in moby-engine docker-ce docker-ce-cli docker-cli; do
    rpm -q "$p" >/dev/null 2>&1 && return 0
  done
  return 1
}
for p in $want; do
  [[ "$p" =~ ^[a-z0-9@._+-]+$ ]] || { echo "Invalid package name: $p"; exit 1; }
  case " $missing " in *" $p "*) continue ;; esac
  rpm -q "$p" >/dev/null 2>&1 && continue
  [ -n "$(dnf repoquery -q --qf '%{name}' "$p" 2>/dev/null)" ] || { unknown="$unknown $p"; continue; }
  missing="$missing $p"
done
if [ -n "$unknown" ]; then
  echo "These packages were not found in your repositories:$unknown"
  echo "Make sure your package lists are up to date (sudo dnf makecache)."
  exit 1
fi
case " $missing " in
  *" podman-docker "*)
    if docker_installed; then
      echo "podman-docker cannot be installed next to Docker. Remove Docker first or untick podman-docker."
      exit 1
    fi ;;
esac
printf '%s\n' "${missing# }"
