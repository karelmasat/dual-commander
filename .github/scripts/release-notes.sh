#!/usr/bin/env bash
# Print the GitHub release notes (Markdown) for VERSION: the commit messages since
# the previous release tag, plus download instructions.
#
#   .github/scripts/release-notes.sh <VERSION>
#
# The previous release is the nearest tag "v<digits>..." reachable from HEAD,
# not counting vVERSION itself. For a stable version, pre-release tags (v1.2.0-beta.1)
# are skipped, so the notes for 1.2.0 cover everything since 1.1.0.
# GITHUB_SERVER_URL and GITHUB_REPOSITORY (set in Actions) add a compare link.
set -euo pipefail

version="${1:?usage: release-notes.sh <VERSION>}"
tag="v$version"

describe=(git describe --tags --abbrev=0 --match 'v[0-9]*' --exclude "$tag")
if [[ "$version" != *-* ]]; then
  describe+=(--exclude 'v*-*')
fi
prev="$("${describe[@]}" HEAD 2>/dev/null || true)"

if [ -n "$prev" ]; then
  echo "## Changes since $prev"
  range="$prev..HEAD"
else
  echo "## Changes"
  range="HEAD"
fi
echo
changes="$(git log --no-merges --pretty='format:- %s (%h)' "$range")"
if [ -n "$changes" ]; then
  echo "$changes"
else
  echo "- No changes."
fi

if [ -n "$prev" ] && [ -n "${GITHUB_REPOSITORY:-}" ]; then
  echo
  echo "**Full changelog:** ${GITHUB_SERVER_URL:-https://github.com}/$GITHUB_REPOSITORY/compare/$prev...$tag"
fi

cat <<EOF

## Downloads

| System | File |
| --- | --- |
| Windows (64-bit) | \`dual-commander-$version-windows-x86_64.exe\`: no installation, just run it |
| macOS 10.13+ (Intel and Apple Silicon) | \`dual-commander-$version-macos-universal.zip\`: unzip and move *Dual Commander* to *Applications* |
| Linux (x86_64, glibc 2.35+) | \`dual-commander-$version-linux-x86_64.tar.gz\`: unpack and run \`./dual-commander\` |

The macOS app is not notarized by Apple. On the first start macOS refuses to open it:
right-click the app → *Open* (or *System Settings → Privacy & Security → Open Anyway*).
EOF
