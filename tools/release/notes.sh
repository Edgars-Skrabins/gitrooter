#!/usr/bin/env bash
set -euo pipefail

version="${1:?version}"
latest="$(git tag --list 'v[0-9]*.[0-9]*.[0-9]*' --sort=-v:refname | head -n 1)"

echo "## Download"
echo
echo "- **Windows, installer:** \`gitrooter_${version}_x64-setup.exe\`"
echo "- **Windows, without installing:** \`gitrooter_${version}_x64-portable.exe\`"
echo "- **Debian and Ubuntu:** \`gitrooter_${version}_amd64.deb\`"
echo "- **Other Linux systems:** \`gitrooter_${version}_x86_64.AppImage\`"
echo
echo "GitRooter needs Git 2.40 or newer. The app is not signed yet, so Windows warns you the first time you open it."
echo
echo "## Changes"
echo
if [ -f "docs/releases/$version.md" ]; then
  cat "docs/releases/$version.md"
elif [ -z "$latest" ]; then
  echo "First release."
else
  git log --no-merges --format='- %s' "$latest..HEAD"
fi
