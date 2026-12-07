#!/bin/bash
# Prints only the packages that are still missing (one line, space separated).
want="podman $TUX_VAR_TOOLS"
missing=""; unknown=""
docker_installed() {
  for p in docker.io docker-ce docker-ce-cli docker-cli; do
    dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" && return 0
  done
  return 1
}
for p in $want; do
  [[ "$p" =~ ^[a-z0-9@._+-]+$ ]] || { echo "Invalid package name: $p"; exit 1; }
  case " $missing " in *" $p "*) continue ;; esac
  dpkg-query -W -f='${Status}' "$p" 2>/dev/null | grep -q "install ok installed" && continue
  apt-cache show "$p" >/dev/null 2>&1 || { unknown="$unknown $p"; continue; }
  missing="$missing $p"
done
if [ -n "$unknown" ]; then
  echo "These packages were not found in your repositories:$unknown"
  echo "Make sure your package lists are up to date (sudo apt update)."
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
