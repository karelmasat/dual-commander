#!/bin/sh
# Stand-in for MinGW's windres, for `cargo check` / `cargo clippy` of the Windows
# target on a machine without MinGW (see CLAUDE.md):
#
#   RC_x86_64_pc_windows_gnu="$PWD/.github/scripts/fake-windres.sh" \
#     cargo check --target x86_64-pc-windows-gnu
#
# GPUI's build script embeds a Windows manifest through `embed-resource`, which
# needs a resource compiler. A check never links, so an empty resource file is
# enough. Never use this for a build that is linked and shipped.
case " $* " in
*" -V "*)
  echo "GNU windres (stand-in for cargo check)"
  exit 0
  ;;
esac
while [ $# -gt 0 ]; do
  if [ "$1" = "--output" ]; then
    : >"$2"
    exit 0
  fi
  shift
done
exit 1
