#!/usr/bin/env bash
# LUM-0192 — meeting-shaped diarization benchmark.
#
# WHY THIS EXISTS. `der-shortturn-benchmark.sh` alternates two voices every N
# seconds forever. That is a clean stress test, but it is not a meeting, and
# tuning against it would optimise for a shape the product never sees. Real
# meetings mix long explanations with one-second interjections ("yeah",
# "right", "wait — which one?"), from more than two people, separated by short
# pauses. Those interjections are exactly the rows that read
# "Unknown speaker" in the app, so they are what this fixture is built from.
#
# WHAT IT MEASURES. The two numbers that map onto what a user actually sees:
#
#   miss%  — reference speech the pipeline attributed to nobody.
#            This is the "Unknown speaker" rate.
#   conf%  — reference speech attributed to the wrong person.
#            This is the "that was not me" rate.
#
# B3-F1 and DER are printed too, for continuity with the other harnesses.
#
# The fixture is built from the committed, checksum-pinned CC BY 4.0
# LibriSpeech excerpts (fixtures/audio/librispeech, see ATTRIBUTION.md), so the
# ground truth is exact and nothing leaves the machine. Four readers stand in
# for four participants; each turn is cut from a different offset of that
# reader's excerpt, so content varies while the voice does not.
#
# Requires: ffmpeg and the ONNX models (scripts/speaker-harness.sh fetches them).
# No network, no vendor keys, no billing.
#
# Usage:  scripts/der-meeting-turn-benchmark.sh [SEG_MODE]
#   SEG_MODE : segmentation mode passed to LUMEN_EVAL_SEG (default pyannote)
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$ROOT/apps/desktop/src-tauri"
OUT="${TMPDIR:-/tmp}/lumen-der-meeting"
SEG_MODE="${1:-pyannote}"
mkdir -p "$OUT"
command -v ffmpeg >/dev/null || { echo "ffmpeg required (brew install ffmpeg)"; exit 1; }

LIB="$ROOT/fixtures/audio/librispeech"
sha256() { if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1; else shasum -a 256 "$1" | cut -d' ' -f1; fi; }

# Four readers, pinned. A drifting fixture is a drifting measurement.
declare -a SPK_ID=(A B C D E)
declare -a SPK_SRC=("$LIB/1089.wav" "$LIB/1188.wav" "$LIB/121.wav" "$LIB/1221.wav" "$LIB/1284.wav")
declare -a SPK_SHA=(
  "91f6e52902fd6448a5ff1516e24c076847a445e041d1a4301f7dbec092b425c5"
  "f515999c50c7681a38ff592cb2378c1450b23ce44a3eb1e8fdfc05f49029f8d8"
  "bee00d291f78865ff29c60ad0cb33ffc14d274d186fe4738ceb851a926736468"
  "9b46b4b276e758fb5982ea9b1dfa901ce9c1843bdcb2d09ab7519e05deaa2ee6"
  "83a39ad1675c3900c295091f452eaaa200185a99cf13d6c8dd0b8ca8195e7fc4"
)
# Every reader is pinned, not just the first two. Half a pin is not a pin: an
# unverified path is one substituted file away from producing numbers derived
# from audio nobody checked.
for i in "${!SPK_SRC[@]}"; do
  [ "$(sha256 "${SPK_SRC[$i]}")" = "${SPK_SHA[$i]}" ] || {
    echo "speaker ${SPK_ID[$i]} checksum mismatch (${SPK_SRC[$i]})"
    exit 1
  }
done

EXCERPT_S=8.0
probe_duration() { ffprobe -v error -show_entries format=duration -of csv=p=0 "$1"; }

# The meeting shape. Deliberately a fixed table, not a random draw: a benchmark
# whose fixture changes between runs cannot show whether a change helped.
# Columns: speaker index, turn seconds, silence seconds that FOLLOW the turn.
#
# PROFILE=balanced (default) — roughly a four-person working call: a few long
# explanations, a lot of medium turns, and a third of all turns under two
# seconds. Those short ones are the point of the fixture.
#
# PROFILE=brief-speaker — the same call, except speaker D contributes only four
# short remarks totalling about four seconds. That is the person who says
# "yeah", "agreed", "wait, which one?" and nothing else, and who reads
# "Unknown speaker" for the entire meeting. Everything about them clears the
# acoustic bar and fails the promotion bar (5 s of speech and 3 finals, or 8 s
# contiguous), so no amount of segmentation work can name them. This profile is
# the only fixture that puts that person in the room.
#
# PROFILE=conference (LUM-0276) — the same call, rendered the way Lumen actually
# records one: reader A is the LOCAL MICROPHONE (clean, close, full band) and
# readers B/C/D are the FAR END, band-limited and codec round-tripped the way a
# conference call delivers them, then summed into one mono stream exactly as
# `Mixer::drain_one_chunk` sums them. The turn table and therefore the ground
# truth are identical to `balanced`, so the two scores are directly comparable
# and the difference between them is the cost of the recording condition alone.
#
# This profile exists because every other fixture in this repository is stitched
# single-channel read speech. Such a fixture has no channel structure to lose
# and no codec degradation, so it cannot express the failure the owner reports —
# which is how the gates stayed green while the product merged two people.
PROFILE="${PROFILE:-balanced}"

# Far-end chain for PROFILE=conference. A VoIP leg is band-limited and lossily
# coded; both change the spectrum an embedder sees. Opus at 24 kbit/s mono is a
# normal conference bitrate, and the 200-3800 Hz band is the usual wideband-ish
# telephony passband.
FAREND_BAND="${FAREND_BAND:-highpass=f=200,lowpass=f=3800}"
FAREND_BITRATE="${FAREND_BITRATE:-24k}"
# Far-end level relative to the local mic. A remote talker is normally quieter
# than the person wearing the headset.
FAREND_GAIN="${FAREND_GAIN:-0.7}"

TURNS_BALANCED=(
  "0 7.0 0.4"  "1 1.2 0.3"  "0 4.5 0.5"  "2 6.0 0.4"  "1 0.9 0.2"
  "2 2.5 0.6"  "3 5.5 0.4"  "0 1.4 0.3"  "3 3.0 0.5"  "1 6.5 0.4"
  "2 1.1 0.2"  "1 2.0 0.7"  "0 5.0 0.4"  "3 1.6 0.3"  "0 2.8 0.5"
  "2 4.0 0.4"  "1 1.0 0.2"  "2 3.5 0.6"  "3 6.0 0.4"  "0 1.3 0.3"
  "3 2.2 0.5"  "1 4.5 0.4"  "0 0.8 0.2"  "1 3.0 0.6"  "2 5.5 0.4"
  "3 1.5 0.3"  "2 2.0 0.5"  "0 6.0 0.4"  "3 1.0 0.2"  "0 3.5 0.0"
)

# The balanced call plus reader E, who says one thing and is never heard again.
# Deliberately a single short turn: two would corroborate each other and the
# sighting would never reach the drain.
TURNS_SINGLE_TURN=(
  "0 7.0 0.4"  "1 1.2 0.3"  "0 4.5 0.5"  "2 6.0 0.4"  "1 0.9 0.2"
  "2 2.5 0.6"  "3 5.5 0.4"  "0 1.4 0.3"  "3 3.0 0.5"  "1 6.5 0.4"
  "2 1.1 0.2"  "1 2.0 0.7"  "0 5.0 0.4"  "3 1.6 0.3"  "0 2.8 0.5"
  "4 1.3 0.4"
  "2 4.0 0.4"  "1 1.0 0.2"  "2 3.5 0.6"  "3 6.0 0.4"  "0 1.3 0.3"
  "3 2.2 0.5"  "1 4.5 0.4"  "0 0.8 0.2"  "1 3.0 0.6"  "2 5.5 0.4"
  "3 1.5 0.3"  "2 2.0 0.5"  "0 6.0 0.4"  "3 1.0 0.2"  "0 3.5 0.0"
)

TURNS_BRIEF_SPEAKER=(
  "0 7.0 0.4"  "1 1.2 0.3"  "0 4.5 0.5"  "2 6.0 0.4"  "1 0.9 0.2"
  "2 2.5 0.6"  "1 5.5 0.4"  "0 1.4 0.3"  "3 1.1 0.5"  "1 6.5 0.4"
  "2 1.1 0.2"  "1 2.0 0.7"  "0 5.0 0.4"  "3 0.9 0.3"  "0 2.8 0.5"
  "2 4.0 0.4"  "1 1.0 0.2"  "2 3.5 0.6"  "0 6.0 0.4"  "0 1.3 0.3"
  "2 2.2 0.5"  "1 4.5 0.4"  "0 0.8 0.2"  "1 3.0 0.6"  "2 5.5 0.4"
  "3 1.0 0.3"  "2 2.0 0.5"  "0 6.0 0.4"  "3 1.0 0.2"  "0 3.5 0.0"
)

# PROFILE=dominant (LUM-0285) — a host-led call: one participant holds most of
# the airtime while several others contribute short interleaved bursts. An
# interview, a demo, a stand-up with a facilitator.
#
# Every other profile here gives its speakers comparable airtime, so none can
# express a centroid that has heard one voice for two minutes and a rival for
# three seconds. `brief-speaker` comes closest and still gives D four turns
# against a balanced remainder. This profile pairs with the conference
# rendering (PROFILE=dominant-conference) to reproduce LUM-0285; on clean audio
# it clusters correctly.
TURNS_DOMINANT=(
  "0 7.0 0.4"  "0 5.5 0.4"  "0 6.0 0.4"  "0 4.5 0.5"  "0 6.5 0.4"  "0 5.0 0.4"
  "2 1.0 0.3"
  "0 6.0 0.4"  "0 5.5 0.4"  "0 4.0 0.4"
  "2 0.9 0.3"  "3 1.6 0.3"
  "1 1.3 0.3"  "1 1.2 0.3"  "1 1.4 0.3"  "1 1.1 0.3"  "1 1.5 0.3"
  "0 3.0 0.4"  "1 1.2 0.3"
  "4 0.7 0.2"  "4 0.6 0.2"
  "1 1.3 0.3"
  "4 0.7 0.2"  "2 1.0 0.3"  "3 1.6 0.3"  "4 0.6 0.2"
  "0 5.0 0.4"  "0 4.5 0.4"
  "2 1.0 0.3"  "1 1.1 0.3"
  "0 6.0 0.4"  "0 5.5 0.4"  "0 6.5 0.4"  "0 5.0 0.4"  "0 4.0 0.0"
)

case "$PROFILE" in
  balanced)      TURNS=("${TURNS_BALANCED[@]}") ;;
  brief-speaker) TURNS=("${TURNS_BRIEF_SPEAKER[@]}") ;;
  conference)    TURNS=("${TURNS_BALANCED[@]}") ;;
  # LUM-0276: a participant who speaks EXACTLY ONCE. Their first sighting is
  # remembered and never corroborated, which is the only way to reach the
  # stop-time drain of remembered sightings — the code path whose gray zone the
  # reported session's own log caught refusing a speaker ("1 refused (gray zone
  # or unusable)") and which no other fixture here executes at all.
  single-turn)   TURNS=("${TURNS_SINGLE_TURN[@]}") ;;
  # LUM-0285: one speaker holding ~82% of the airtime against four brief
  # participants, which is the reported session's own shape and the condition
  # under which a dominant centroid can absorb a rival it has barely heard.
  dominant)      TURNS=("${TURNS_DOMINANT[@]}") ;;
  # LUM-0285: the reported session's shape AND the way it actually arrived —
  # a call, not a studio. Neither condition alone reproduces what the owner
  # saw; this profile exists to test whether together they do.
  dominant-conference) TURNS=("${TURNS_DOMINANT[@]}") ;;
  *) echo "unknown PROFILE '$PROFILE' (balanced | brief-speaker | conference | single-turn | dominant | dominant-conference)"; exit 1 ;;
esac

# Which reader sits on the local microphone. Everyone else is the far end.
LOCAL_SPK="${LOCAL_SPK:-0}"

: > "$OUT/concat.txt"
: > "$OUT/mic_concat.txt"
: > "$OUT/sys_concat.txt"
# Every turn and every gap is written to BOTH channel lists — the real audio to
# the channel that owns it and an equal-length silence to the other — so the two
# tracks share one timeline and their sum lines up with segments.json sample for
# sample. Building them independently is how a mixed fixture drifts against its
# own truth.
pad_other() { # pad_other <list> <seconds> <tag>
  local list="$1" secs="$2" tag="$3"
  local f="$OUT/pad_${tag}.wav"
  ffmpeg -y -f lavfi -i anullsrc=r=16000:cl=mono -t "$secs" -c:a pcm_s16le "$f" 2>/dev/null
  printf "file '%s'\n" "$f" >> "$list"
}
declare -a OFFSET=(0 0 0 0 0)
seg_json="["
t=0.0
first=1
idx=0
SILENCE="$OUT/silence.wav"
ffmpeg -y -f lavfi -i anullsrc=r=16000:cl=mono -t 1.0 -c:a pcm_s16le "$SILENCE" 2>/dev/null

for row in "${TURNS[@]}"; do
  read -r spk dur gap <<< "$row"
  src="${SPK_SRC[$spk]}"
  off="${OFFSET[$spk]}"

  # Wrap BEFORE cutting, not after. Deciding the next offset from the *current*
  # turn's length silently asked ffmpeg for audio past the end of the 8 s
  # excerpt: ffmpeg returned a short file, the truth JSON still recorded the
  # full nominal length, and every later boundary drifted — up to 7.1 s, which
  # made the second half of the "ground truth" point at another speaker.
  if awk -v o="$off" -v d="$dur" -v e="$EXCERPT_S" 'BEGIN{exit !(o+d>e)}'; then
    off=0
  fi
  awk -v d="$dur" -v e="$EXCERPT_S" 'BEGIN{exit !(d>e)}' && {
    echo "turn $idx asks for ${dur}s but the excerpt is only ${EXCERPT_S}s"
    exit 1
  }
  OFFSET[$spk]=$(awk -v o="$off" -v d="$dur" 'BEGIN{printf "%.2f", o+d}')

  seg="$OUT/t${idx}_${SPK_ID[$spk]}.wav"
  ffmpeg -y -ss "$off" -i "$src" -t "$dur" -ac 1 -ar 16000 -c:a pcm_s16le "$seg" 2>/dev/null
  printf "file '%s'\n" "$seg" >> "$OUT/concat.txt"
  if [ "$PROFILE" = "conference" ] || [ "$PROFILE" = "dominant-conference" ]; then
    if [ "$spk" = "$LOCAL_SPK" ]; then
      printf "file '%s'\n" "$seg" >> "$OUT/mic_concat.txt"
      pad_other "$OUT/sys_concat.txt" "$dur" "s$idx"
    else
      printf "file '%s'\n" "$seg" >> "$OUT/sys_concat.txt"
      pad_other "$OUT/mic_concat.txt" "$dur" "m$idx"
    fi
  fi

  # Take the length from the file that was actually written. A requested
  # duration is an intention; the truth has to describe the audio.
  actual=$(probe_duration "$seg")
  awk -v a="$actual" -v d="$dur" 'BEGIN{exit !(a < d - 0.05)}' && {
    echo "turn $idx produced ${actual}s of the ${dur}s requested — fixture is not exact"
    exit 1
  }
  end=$(awk -v s="$t" -v d="$actual" 'BEGIN{printf "%.3f", s+d}')
  [ "$first" -eq 0 ] && seg_json+=","
  first=0
  seg_json+="{\"start\":$t,\"end\":$end,\"speaker\":\"${SPK_ID[$spk]}\"}"
  t="$end"

  if awk -v g="$gap" 'BEGIN{exit !(g>0)}'; then
    gapfile="$OUT/g${idx}.wav"
    ffmpeg -y -f lavfi -i anullsrc=r=16000:cl=mono -t "$gap" -c:a pcm_s16le "$gapfile" 2>/dev/null
    t=$(awk -v s="$t" -v g="$(probe_duration "$gapfile")" 'BEGIN{printf "%.3f", s+g}')
    printf "file '%s'\n" "$gapfile" >> "$OUT/concat.txt"
    if [ "$PROFILE" = "conference" ] || [ "$PROFILE" = "dominant-conference" ]; then
      printf "file '%s'\n" "$gapfile" >> "$OUT/mic_concat.txt"
      printf "file '%s'\n" "$gapfile" >> "$OUT/sys_concat.txt"
    fi
  fi
  idx=$((idx + 1))
done
seg_json+="]"
printf '%s' "$seg_json" > "$OUT/segments.json"
ffmpeg -y -f concat -safe 0 -i "$OUT/concat.txt" -c copy "$OUT/meeting.wav" 2>/dev/null

if [ "$PROFILE" = "conference" ] || [ "$PROFILE" = "dominant-conference" ]; then
  # Two tracks, one timeline. The mic track is left alone — a close-talking
  # headset is the cleanest signal in the room and the product should be able to
  # rely on it. The far-end track goes through what a conference call actually
  # does to a voice.
  ffmpeg -y -f concat -safe 0 -i "$OUT/mic_concat.txt" -c copy "$OUT/mic.wav" 2>/dev/null
  ffmpeg -y -f concat -safe 0 -i "$OUT/sys_concat.txt" -c copy "$OUT/sys_raw.wav" 2>/dev/null

  # Band-limit, then a real lossy round trip. Filters alone would model the
  # passband but not the coding artifacts, and it is the artifacts that move an
  # embedding.
  ffmpeg -y -i "$OUT/sys_raw.wav" -af "$FAREND_BAND" -c:a libopus -b:a "$FAREND_BITRATE" \
    -ac 1 -ar 16000 "$OUT/sys_coded.opus" 2>/dev/null || {
      echo "libopus unavailable — ffmpeg must be built with Opus for PROFILE=conference"; exit 1; }
  # Opus decodes with priming latency, so the round trip does not return the
  # length it was given. Trim and pad back to the exact timeline; a far-end
  # track that is 6 ms short would slide every later turn against the truth.
  ffmpeg -y -i "$OUT/sys_coded.opus" \
    -af "apad,atrim=0:${t},asetpts=N/SR/TB,volume=${FAREND_GAIN}" \
    -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/sys.wav" 2>/dev/null

  # Sum, do not average: `normalize=0` is the whole point. amix's default
  # halves every input, which would model a quieter room rather than the mixer.
  ffmpeg -y -i "$OUT/mic.wav" -i "$OUT/sys.wav" \
    -filter_complex "[0:a][1:a]amix=inputs=2:duration=longest:normalize=0,alimiter=limit=0.95" \
    -ac 1 -ar 16000 -c:a pcm_s16le "$OUT/meeting_conf.wav" 2>/dev/null
  mv "$OUT/meeting_conf.wav" "$OUT/meeting.wav"
fi

# The truth must describe this file, not a plan for it. Anything above a frame
# of slack means the boundaries have drifted and the numbers are meaningless.
built=$(probe_duration "$OUT/meeting.wav")
awk -v a="$built" -v b="$t" 'BEGIN{exit !((a-b>0.05)||(b-a>0.05))}' && {
  echo "built audio is ${built}s but the truth describes ${b}s — refusing to score a drifting fixture"
  exit 1
}

total=$(awk -v t="$t" 'BEGIN{printf "%.1f", t}')
short=$(printf '%s\n' "${TURNS[@]}" | awk '{ if ($2 < 2.0) n++ } END { print n+0 }')
echo "=== meeting-shaped DER (profile=$PROFILE, seg=$SEG_MODE, ${#TURNS[@]} turns, 4 speakers, ${total}s) ==="
echo "    $short of ${#TURNS[@]} turns are under 2 s — these are the rows that read"
echo "    \"Unknown speaker\" in the app. miss% is that rate; conf% is wrong-speaker."
# Build-only mode (LUM-0267): `speaker-harness.sh` reuses this fixture as a
# gated leg, and duplicating a 150-line turn-by-turn builder into the harness is
# how two fixtures drift into disagreeing about what a meeting looks like. When
# asked, print the two paths and stop.
if [ "${LUMEN_MEETING_FIXTURE_ONLY:-}" = "1" ]; then
  echo "$OUT/meeting.wav"
  echo "$OUT/segments.json"
  exit 0
fi

cd "$TAURI"
# LUM-0192 over-split gate is ON here: this fixture is built turn by turn from
# exactly four pinned readers, so its reference lists every voice in the audio
# and "more clusters than people" is unambiguously a defect. A fifth participant
# in a four-person call is what the rejected 2026-08-13 change-point splitter
# produced, and no assertion in this repository caught it.
LUMEN_EVAL_WAV="$OUT/meeting.wav" LUMEN_EVAL_RTTM="$OUT/segments.json" LUMEN_EVAL_SEG="$SEG_MODE" \
  LUMEN_EVAL_ASSERT_NO_OVERSPLIT=1 \
  cargo test --bin lumen speaker_engine::der_eval::threshold_eval -- --ignored --nocapture 2>/dev/null \
  | grep -iE "###|ref speakers|B3-F1|purity|clusters|PIPELINE|=> best|OVER-SPLIT|over-split gate|^ +[0-9]"
echo "=== done — meeting-shaped DER ==="
