#!/usr/bin/env bash
# Capture exactly one window by id, without fronting, focusing, or raising it.
#
# Usage: shot-window.sh <window-id> <out.png>
#
# Part of the background native lane (LUM-0237). Window ids come from
# winlist.swift. `-x` no sound, `-o` no shadow. A window-id capture on a
# machine somebody is working on never picks up their content — that is the
# reason this exists; never fall back to a whole-screen capture.
set -euo pipefail
wid=${1:?window id required}
out=${2:?output path required}
# winlist prints "wid=1234"; pasting that whole token here must fail loudly
# rather than reach screencapture with a non-numeric -l argument.
[[ "$wid" =~ ^[0-9]+$ ]] || { echo "window id must be numeric (got: $wid)" >&2; exit 2; }
exec screencapture -l"$wid" -x -o "$out"
