#!/usr/bin/env bash
# Runs one part of the Rust tests:
#
#   ./scripts/test-part.sh <monitor|logs|toolbox|rest> [arguments for cargo test]
#
# All of them, one test program after another, take half an hour, and nearly
# all of that is waiting: for a timer, a connection, another program. CI runs
# the parts side by side on machines of their own instead.
#
# `rest` is not a list. It is every crate that no other part names, so a new
# crate is tested from its first commit on without anybody remembering this
# file. A crate that is renamed fails its own part (cargo refuses a `-p` it
# cannot find) instead of quietly dropping out of the tests.
#
# The lists are balanced by the time the tests take on Windows, the slowest of
# the three systems. When `rest` has outgrown the others, move its slowest
# crate.
set -euo pipefail

monitor=(nocturne-monitor nocturne-changes)
logs=(nocturne-logs nocturne-assistant nocturne-terminal)
toolbox=(
  nocturne-toolbox nocturne-automation nocturne-isp
  nocturne-discovery nocturne-ops nocturne-config
)

part=${1:-}
[ $# -gt 0 ] && shift
case "$part" in
  monitor) crates=("${monitor[@]}") ;;
  logs) crates=("${logs[@]}") ;;
  toolbox) crates=("${toolbox[@]}") ;;
  rest)
    # The desktop shell needs a WebView toolchain and has a job of its own.
    selection=(--workspace --exclude nocturne-desktop)
    for crate in "${monitor[@]}" "${logs[@]}" "${toolbox[@]}"; do
      selection+=(--exclude "$crate")
    done
    ;;
  *)
    echo "usage: $0 <monitor|logs|toolbox|rest> [arguments for cargo test]" >&2
    exit 2
    ;;
esac
if [ "$part" != rest ]; then
  selection=()
  for crate in "${crates[@]}"; do selection+=(-p "$crate"); done
fi

cd "$(dirname "$0")/.."
# Every crate's tests, even after one has failed: by default cargo stops at the
# first failing crate, so a run showed one problem and hid the rest until the
# next run.
exec cargo test --no-fail-fast "${selection[@]}" "$@"
