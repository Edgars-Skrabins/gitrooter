#!/usr/bin/env bash
set -euo pipefail

change="${1:?patch, minor or major}"
latest="$(git tag --list 'v[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | head -n 1)"

if [ -z "$latest" ]; then
  echo "0.1.0"
  exit 0
fi

IFS=. read -r major minor patch <<< "${latest#v}"
case "$change" in
  major) echo "$((major + 1)).0.0" ;;
  minor) echo "$major.$((minor + 1)).0" ;;
  patch) echo "$major.$minor.$((patch + 1))" ;;
  *)
    echo "unknown change: $change" >&2
    exit 1
    ;;
esac
