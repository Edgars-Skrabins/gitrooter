#!/usr/bin/env bash
set -euo pipefail

packages="${1:?folder with the packages}"
seconds=15

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -yq --no-install-recommends xvfb xauth libgl1-mesa-dri "$packages"/*.deb

keeps_running() {
  local status=0
  xvfb-run -a timeout "$seconds" "$@" --gallery || status=$?
  if [ "$status" -ne 124 ]; then
    echo "$* stopped by itself with status $status" >&2
    exit 1
  fi
  echo "$* keeps running"
}

keeps_running gitrooter
cp "$packages"/*.AppImage /tmp/gitrooter.AppImage
chmod +x /tmp/gitrooter.AppImage
export APPIMAGE_EXTRACT_AND_RUN=1
keeps_running /tmp/gitrooter.AppImage
