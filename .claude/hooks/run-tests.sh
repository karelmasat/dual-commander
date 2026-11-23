#!/usr/bin/env bash
# Claude Code Stop hook: run the test suite after Claude finishes a turn in
# which Rust code changed.
#
# * Runs only when src/, tests/, examples/, Cargo.toml or Cargo.lock changed since the last
#   green run (stamp file in target/), so plain conversation turns stay instant.
# * Exit code 2 + stderr = "don't stop yet": the failure output is fed back to
#   Claude, which must fix the code or the tests first.
# * After 3 consecutive failed attempts it stops blocking (to avoid an endless
#   loop) and only warns the user.
# * Skips with a notice when cargo is not installed.

set -u
cd "${CLAUDE_PROJECT_DIR:-$(dirname "$0")/../..}" || exit 0

json_msg() { # print {"systemMessage": "..."} for the user
  printf '{"systemMessage": %s}\n' "$(printf '%s' "$1" | jq -Rs . 2>/dev/null || printf '"%s"' "$1")"
}

stamp=target/.claude-tests-passed
fails=target/.claude-tests-failures

changed_since() { # any tracked input newer than file $1 (or $1 missing)?
  [ ! -f "$1" ] && return 0
  [ -n "$(find src tests examples Cargo.toml Cargo.lock -newer "$1" -type f 2>/dev/null | head -n 1)" ]
}

changed_since "$stamp" || exit 0

CARGO="$(command -v cargo 2>/dev/null || true)"
[ -z "$CARGO" ] && [ -x "$HOME/.cargo/bin/cargo" ] && CARGO="$HOME/.cargo/bin/cargo"
if [ -z "$CARGO" ]; then
  notice=target/.claude-tests-no-cargo
  if changed_since "$notice"; then
    mkdir -p target && touch "$notice"
    json_msg "Tests NOT run: cargo is not installed (install Rust from https://rustup.rs)."
  fi
  exit 0
fi

log="$(mktemp)"
trap 'rm -f "$log"' EXIT

if "$CARGO" test --color never >"$log" 2>&1; then
  mkdir -p target && touch "$stamp" && rm -f "$fails"
  summary="$(grep -E '^test result:' "$log" | awk '{p+=$4; f+=$6} END {printf "%d passed, %d failed", p, f}')"
  json_msg "cargo test: ${summary}"
  exit 0
fi

mkdir -p target
n=$(( $(cat "$fails" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$fails"

if [ "$n" -gt 3 ]; then
  rm -f "$fails"
  json_msg "cargo test is still FAILING after 3 fix attempts; stopping anyway. Run 'cargo test' to see the failures."
  exit 0
fi

{
  echo "cargo test FAILED (attempt $n of 3). Fix the code or the tests before finishing."
  echo "Every feature and bug fix must keep the whole suite green (see CLAUDE.md > Testing)."
  echo
  # Failure details: compiler errors and failed test output.
  grep -nE '^(error|warning: unused)|panicked at|FAILED|^---- |assertion' "$log" | head -n 40
  echo "..."
  tail -n 60 "$log"
} >&2
exit 2
