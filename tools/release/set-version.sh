#!/usr/bin/env bash
set -euo pipefail

version="${1:?version}"
manifest="Cargo.toml"

awk -v version="$version" '
  /^\[/ { inside = ($0 == "[workspace.package]") }
  inside && /^version = / { print "version = \"" version "\""; next }
  { print }
' "$manifest" > "$manifest.new"
mv "$manifest.new" "$manifest"
grep -qx "version = \"$version\"" "$manifest"
