//! LUM-0286 — decide who spoke a transcript row by listening to **that row**.
//!
//! # Why this module exists
//!
//! Every other attribution path in this crate is *causal and indirect*. The
//! embedding worker cuts audio into fixed 4 000 ms context windows, asks
//! pyannote to segment each window, embeds the sub-turns, clusters them online,
//! and writes a span to the local timeline — but only when it managed to decide
//! a cluster. A transcript row is then named by asking which spans happen to
//! overlap it.
//!
//! That indirection is where the reported symptoms come from, and no threshold
//! reaches them (LUM-0285 measured and eliminated every one):
//!
//! - A refused turn writes **no span**, so consecutive refusals merge into
//!   multi-second holes. Rows well above every length floor then report
//!   `overlap=0ms` because a *neighbour* was refused, and the commit-time writer
//!   falls back to whoever is adjacent.
//! - When pyannote finds no boundary inside a 4 s window, the whole window is
//!   one span with one label, and every row underneath inherits it. That is the
//!   owner's report — "it detects another speaker as one speaker" — produced by
//!   window granularity rather than by a similarity bar.
//!
//! Both vanish when the row's own audio is embedded directly. Measured on the
//! `dominant-live` fixture, same audio, same model, same enrolled voices:
//! **21/35 correct through the grid, 35/35 correct from the row.**
//!
//! # Why it is a separate pass rather than a change to the worker
//!
//! The live path has to answer before the meeting is over, so it can only ever
//! be approximate. This pass runs when the recording is complete and every row
//! is known, which is a strictly easier problem — and it is the state
//! `speaker_rederivation` is already in when it replays a saved meeting through
//! the *causal* engine, paying an online penalty for no reason.
//!
//! # Two stages, and why
//!
//! Clustering every row together is what a naive offline prototype does, and it
//! fails on natural meetings. Measured on AMI ES2004a (720–840 s), 21 of 36
//! turns are under 1.2 s with a median of 0.55 s — conversational backchannels
//! whose embeddings carry almost no speaker signal (same-speaker cosine median
//! +0.143 against different-speaker +0.126, barely separated). Letting those
//! participate in linkage drags real clusters together.
//!
//! So:
//!
//! 1. **Establish** the speaker set using only rows with enough voiced audio to
//!    be trustworthy, by average-linkage agglomerative clustering. Average
//!    linkage, not centroid or single linkage: single linkage chains distinct
//!    speakers through one ambiguous row, and the naive centroid-linkage
//!    prototype this repository already tried collapsed distinct speakers
//!    (`der_eval.rs`, "Bengali→1, Eng-short→3").
//! 2. **Assign** everything else — including the short rows — to an established
//!    cluster, but only when the nearest one wins by a decisive margin.
//!    Otherwise the row stays unnamed, because a wrong name is the symptom the
//!    owner reported first and an unnamed row is the one they reported second.
//!
//! Stage 2 is where the host-led call is won: its brief participants speak for
//! 600–1 100 ms, which is too little to found a speaker but ample to *recognise*
//! one — those rows identify their reader with a three- to six-fold margin over
//! the runner-up.
//!
//! # What it never does
//!
//! It does not touch words, timings, or any row the reader has corrected. It
//! returns verdicts; writing them is the caller's job, and the caller applies
//! the `manual_` guard (`speaker_rederivation`) exactly as it does today.

use std::collections::BTreeMap;

use super::embedder::SpeakerEmbedder;

#[path = "row_attribution/linkage.rs"]
mod linkage;
#[path = "row_attribution/local_separation.rs"]
mod local_separation;
#[path = "row_attribution/long_meeting.rs"]
mod long_meeting;
mod saved_roster;
#[path = "row_attribution/small_groups.rs"]
mod small_groups;

use linkage::{average_linkage_gated_cancellable, average_linkage_matrix_cancellable, Gate};

/// Sample rate every input here is expected to be at. Callers resample first.
pub const SAMPLE_RATE: usize = 16_000;

/// Shortest voiced audio a row may carry and still be embedded at all.
///
/// This is *voiced* audio after VAD trimming, not wall-clock row length, which
/// is the distinction that matters: a 2 s row holding 300 ms of speech and 1.7 s
/// of silence is a 300 ms observation, and treating it as a 2 s one is how a
/// centroid learns the room instead of the person.
///
/// 400 ms rather than the live path's 1 200 ms
/// ([`super::embedder::MIN_EMBED_SAMPLES`]). That floor guards *origination* —
/// a lone short vector minting a phantom participant — which stage 1 here
/// prevents structurally by refusing to let short rows found a cluster at all.
/// For stage-2 recognition the floor costs accuracy outright: on `dominant-live`
/// the ten rows below it are refused for length alone, and every one of them is
/// identified correctly once embedded.
///
/// The model itself needs 25 fbank frames (400 + 24×160 samples = 4 240), so
/// this sits exactly at the point where inference becomes possible: refusing
/// anything the model could have answered gives away accuracy for nothing.
pub const MIN_VOICED_SAMPLES: usize = 4_400;

/// Voiced audio a row needs before it may **found** a speaker.
///
/// 2 s, and it is measured rather than chosen. Below roughly this length the
/// same-speaker and different-speaker score distributions overlap on every
/// fixture here, so a short row cannot settle whether a person exists — on the
/// host-led leg two rows of ONE speaker at 0.8–1.2 s score as low as z 0.51
/// while two rows of DIFFERENT speakers reach z 1.66. At and above 2 s they
/// separate cleanly on both clean and degraded material.
///
/// This has now been wrong in both directions, which is why the bar is stated
/// with its evidence:
///
/// - **1.25 s (first draft)** — too high in the wrong way: it excluded
///   participants who only ever speak briefly, and they were absorbed or lost.
///   The fix for that was not a lower bar but stage 3's corroboration path.
/// - **400 ms (second draft)** — let every short row found. Each one failed the
///   bar tuned for long rows and became its own speaker, so a five-person call
///   rendered as twelve. That is the "it got worse" the owner reported.
///
/// Founding is now reserved for rows that can carry the decision, and every
/// shorter row reaches a speaker through recognition ([`ASSIGN_Z`]) or
/// corroboration ([`MIN_ROWS_TO_CORROBORATE`]) instead.
pub const MIN_VOICED_SAMPLES_TO_FOUND: usize = 32_000;

/// The least line time an anonymous speaker the attributor founded needs before the app numbers
/// it: the founding amount, [`MIN_VOICED_SAMPLES_TO_FOUND`], counted as line time (LUM-0299).
pub(crate) const SPEAKER_FLOOR_MIN_MS: i64 =
    (MIN_VOICED_SAMPLES_TO_FOUND * 1_000 / SAMPLE_RATE) as i64;

/// Share of all line time so far that an anonymous speaker the attributor founded must hold
/// before it is numbered (LUM-0318), kept between [`SPEAKER_FLOOR_MIN_MS`] and
/// [`SPEAKER_FLOOR_MAX_MS`]. Early in a meeting that is the founding amount; as the meeting
/// grows, so does the floor, and the short fragments a long meeting accumulates stay
/// "Unknown speaker" instead of becoming "Speaker 5", "Speaker 6". On three whole public meetings,
/// 71 of 81 extra speakers held under 10 s and every real person over 20 s; on the replay bench
/// this floor saved about 5 speakers for those meetings' 4 people, against 17-19, losing no one.
/// It left the 16 short composed meetings and the held-out legs exactly as they were, and hid 6
/// brief speakers (2.6-6.8 s) in the two-minute clips and the dominant-speaker shapes.
pub(crate) const SPEAKER_FLOOR_SHARE_PERCENT: i64 = 3;

/// The most line time an anonymous speaker the attributor founded needs, however long the
/// meeting (LUM-0318).
pub(crate) const SPEAKER_FLOOR_MAX_MS: i64 = 20_000;

/// Line time an anonymous speaker the attributor founded needs before it is numbered, in a
/// meeting whose lines cover `line_ms` (LUM-0318). The transcript buffer numbers speakers by it,
/// and the small-group join at Stop (LUM-0324) moves only groups under it.
pub(crate) fn speaker_floor_ms(line_ms: i64) -> i64 {
    (line_ms.saturating_mul(SPEAKER_FLOOR_SHARE_PERCENT) / 100)
        .clamp(SPEAKER_FLOOR_MIN_MS, SPEAKER_FLOOR_MAX_MS)
}

/// Time covered by `spans`, counting overlaps once.
pub(crate) fn covered_ms(mut spans: Vec<(i64, i64)>) -> i64 {
    spans.sort_unstable();
    let mut total = 0_i64;
    let mut covered_until: Option<i64> = None;
    for (start_ms, end_ms) in spans {
        if end_ms <= start_ms {
            continue;
        }
        let from = covered_until.map_or(start_ms, |last_end| last_end.max(start_ms));
        total = total.saturating_add(end_ms.saturating_sub(from).max(0));
        covered_until = Some(covered_until.map_or(end_ms, |last_end| last_end.max(end_ms)));
    }
    total
}

/// How alike two groups of rows must be, in cohort-normalised standard
/// deviations, before they are declared one person.
///
/// In z units rather than raw cosine because the raw scale does not transfer —
/// see [`asnorm`] for the two fixtures that disagree by a factor of two on the
/// same question.
///
/// Measured on rows at or above [`MIN_VOICED_SAMPLES_TO_FOUND`], where the two
/// distributions actually separate:
///
/// | fixture | same-speaker z (min) | different-speaker z (max) |
/// | --- | ---: | ---: |
/// | host-led, clean LibriSpeech, ≥2 s | 2.33 | — (no cross pairs) |
/// | balanced 8 kbit/s VoIP, 2–4 s | 2.31 | 1.52 |
/// | balanced 8 kbit/s VoIP, >4 s | 2.90 | 1.36 |
///
/// 1.8 sits in the gap on both. Below 1.5 the VoIP leg starts merging two
/// people; above 2.3 it starts splitting one.
pub const FOUND_Z: f32 = 1.8;

/// A plain-cosine sanity floor that a founding merge must ALSO clear.
///
/// [`asnorm`] removes the scale, which is what makes a bar transfer between a
/// clean room and a degraded VoIP leg. It also, occasionally, removes
/// information: on the 20-reader leg two readers score as one another under
/// normalisation at any z bar up to 3.0, while their raw cosine separates them
/// easily. A conjunction keeps both — z asks "much more alike than typical",
/// this asks "and plausibly the same voice at all".
///
/// 0.45 rather than higher because the degraded leg's own same-speaker floor at
/// 2–4 s is 0.479; anything at 0.50 or above starts refusing genuine merges
/// there. Only founding is gated this way. Recognition and corroboration are
/// deliberately left on the normalised score alone, because that is where the
/// scale problem actually bites.
///
/// Founding judges two groups on their average plain cosine
/// ([`FOUND_GROUP_RAW_FLOOR`]); this per-pair floor still gates recalling a quiet
/// speaker and corroborating a local speaker change, and founding when
/// [`Opts::found_group_raw_floor`] is off.
pub const FOUND_RAW_FLOOR: f32 = 0.45;

/// The plain cosine two groups of founding rows must reach ON AVERAGE, over every pair of
/// their rows, before they may be one person (LUM-0311).
///
/// The per-pair [`FOUND_RAW_FLOOR`] made founding a complete linkage on the plain cosine:
/// one pair under it kept two groups apart for good. Over a whole meeting a person's groups
/// hold hundreds of pairs, and one noisy or talked-over line is enough — replayed on three
/// whole public AMI meetings (17–22 min, four people each), one person ended in six or more
/// groups and the meetings showed 13–31 speakers. There the normalised score does not
/// separate people at all (different people's groups score z 5–8: the far-field mix sits far
/// from the clean reference cohort), so the plain cosine is what does.
///
/// On the whole meetings one person's split groups average 0.60–0.63, two people 0.53 or
/// less; the held-out look-alike pair averages 0.49–0.53. Swept on every replay leg (separations
/// on, nobody enrolled): 0.55 raised final accuracy on the whole meetings (Soniox-like lines
/// 59.3% → 64.8%, a speaker's own turns 52.1% → 56.4%), the AMI two-minute legs
/// (72.4% → 73.3%) and the look-alike legs (89.5% → 91.1%, first name shown right 75.6% →
/// 84.5%), and left the LibriSpeech shapes, the twenty readers and the composed meetings
/// unchanged. 0.45–0.50 merge the look-alikes (79.9–87.9%); 0.60 splits real people again.
///
/// It cuts both ways. For two single rows the average is their own cosine, so small groups
/// need 0.55 where the per-pair rule let them join at 0.45, and a row only moderately like
/// its person can stand alone.
pub const FOUND_GROUP_RAW_FLOOR: f32 = 0.55;

/// Share of a row's heard speech the segmentation model must hear as two voices at once for
/// the row to found no speaker on its own ([`Opts::two_voice_bar`], LUM-0311).
///
/// Measured on every replay leg (72 runs, nobody enrolled), with the rule in the final pass
/// only: at 0.4 no run lost accuracy, and nothing changed while a meeting ran (new-voice wait,
/// name latency and lines never named identical everywhere). On three whole public meetings of
/// four people, the groups shown fell from 28.2 to 19.4 and from 19.8 to 17.4 per meeting (each
/// speaker's own turns; lines as managed Soniox stamps them), wrong speech from 36.0% to 29.3%
/// and from 27.0% to 25.6%, and unnamed speech rose from 7.6% to 13.5% and from 8.2% to 9.3%.
/// At 0.3 and at 0.5 one whole meeting lost a little accuracy. One AMI cut gains 0.6 points of
/// wrong names at 0.4 (about 0.7 s): short one-voice lines once recognised into a dissolved
/// group corroborate with another person's lines. With a voice library, keeping a group the
/// library's naming test approves, no run gained wrong names; with one speaker enrolled, one
/// 1.1 s look-alike line went from its speaker to unnamed (it takes no part in corroboration)
/// and two whole meetings lost 0.03-0.04 points; with everyone enrolled, one lost 0.03.
pub const TWO_VOICE_BAR: f32 = 0.4;

/// How many times the other group's line time a group must hold to keep an enrolled person's
/// name when the two are heard at the same moment and both claim it ([`Opts::overlap_dominance`],
/// LUM-0319).
///
/// The overlap rule takes such a name off both groups, so that two people who resemble one
/// enrolled voice cannot both get it. On whole public meetings the second group was usually a
/// fragment of 3-16 s against the person's own 100-390 s, and both lost the name. The larger group
/// keeps it only when the naming step named it and it also fits the person at least as well as
/// the smaller one. Measured on the library bench (ratio 10 with and without that fit condition,
/// ratio 20 without it): at 10 with it, with everyone enrolled, accuracy on whole meetings rose
/// from 19.3% to 43.5% (lines as Soniox stamps them) and from 13.8% to 37.0% (each speaker's own
/// turns), and with one person enrolled from 39.0% to 54.5% and from 30.6% to 47.4%. No run lost
/// accuracy or gained wrong names, the look-alike legs did not change, and name changes rose in
/// five runs with each library (by 5 to 25 with everyone enrolled, 1 to 20 with one person).
///
/// The fit condition costs gain where a small overlapping group fits the person better than
/// their own main group: without it the two affected runs reached 39.2% and 33.8% instead of
/// 10.5% and 7.8%. It stops a talkative sound-alike from keeping an enrolled person's name only
/// when the person's own lines fit their enrolment better than the sound-alike's group does; it
/// does not when the person's group is short or mixed with the sound-alike's voice and fits
/// worse. The bench has no such meeting.
pub const OVERLAP_DOMINANCE: f32 = 10.0;

/// Heard units of earlier lines a live pass takes for each speaker, out of the window's own share
/// ([`Opts::earlier_lines`], LUM-0330). Six was the first measurement's choice, on four long
/// public meetings replayed with a live window of 60 turns; the form now is measured at 700, 120
/// and 60 (the LUM-0330 ticket).
pub const EARLIER_LINES: usize = 6;

/// Units a live pass takes in all once the meeting no longer fits one pass ([`Opts::recent_units`],
/// LUM-0330): the newest lines, about four minutes of a meeting as a speech service cuts it, less
/// the earlier lines taken beside them (a third at most). With each speaker's earlier lines in the
/// pass, the recent lines keep more of the speech under the right speaker on the long reference
/// meetings than a sliding window of 700 does, though not every person as one speaker (LUM-0330,
/// criterion 2), and regrouping fewer of them changes fewer lines under the reader's eyes, at about
/// a tenth of the cost of a pass over 700.
/// The measurements on long public meetings are in LUM-0330's ticket. It is also the smallest
/// window the runtime shrinks to when passes run slow, so a slow machine and a fast one take
/// passes of the same size once both have outgrown one pass.
pub const RECENT_UNITS: usize = 120;

/// How many same-speaker readings between two neighbourhoods a live pass needs before they can
/// outvote the turn model's separations there ([`Opts::live_min_turn_agreements`], LUM-0322).
///
/// At Stop and in saved meetings any majority of readings outvotes the separations (LUM-0320).
/// With any majority in every pass, 7 of 72 replay runs got slightly worse (live wrong names up
/// by at most 0.23 points, name changes up), probably because a live pass sees fewer readings.
/// Four of them stayed worse when the readings had to be at least twice the separations and at
/// least three; asking for at least five removed every change there. At ten, no replay or library
/// run changed at all, and on the app's own recording of the whole public meeting behind LUM-0320
/// the live view put 79.1% of speech under the right speaker instead of 74.9% and 15.5% under a
/// wrong one instead of 19.6%, with 189 name changes on screen instead of 427.
pub const LIVE_MIN_TURN_AGREEMENTS: usize = 10;

/// How well a row too short to found must match an established centroid before
/// it is recognised as that speaker.
///
/// Lower than [`FOUND_Z`] on purpose, and the asymmetry is the point: a
/// centroid is averaged over every row its cluster holds, so matching against
/// it is a much better-evidenced question than matching two single rows to each
/// other. Recognising is also the recoverable direction — a row given to the
/// wrong established speaker is one row wrong, where founding a phantom is a
/// person who was never in the room.
pub const ASSIGN_Z: f32 = 1.2;

/// How far the best centroid must beat the runner-up before a short row is
/// given to it. A margin rather than a second absolute bar, because between two
/// clusters the ordering is what carries the information.
pub const ASSIGN_Z_MARGIN: f32 = 0.4;

/// How alike two unexplained rows must be, in z, before they corroborate each
/// other into a speaker.
///
/// Lower than [`FOUND_Z`] because it is measured on a different population.
/// Stage 3 only ever sees rows too short to found, and short rows score lower
/// against each other even when they are the same person — on the host-led leg
/// two rows of one speaker at 0.8–1.2 s run z 0.51–1.11 where two long rows of
/// one speaker run 2.3–3.0. Judging them by the long-row bar is what left brief
/// participants unowned.
///
/// Swept on the host-led leg, where the brief participants live:
///
/// | corroborate z | correct | wrong | clusters (truth 5) |
/// | ---: | ---: | ---: | ---: |
/// | **0.6** | **100%** | **0%** | **5** |
/// | 0.8 | 94.3% | 2.9% | 5 |
/// | 1.0 | 91.4% | 2.9% | 5 |
/// | 1.2 | 91.4% | 2.9% | 5 |
///
/// It is safe this low only because of what stage 3 is: the rows reaching it
/// have already failed to match every established centroid, so the question is
/// no longer "which of these people is it" but "do these leftovers describe
/// somebody". Two corroborating rows answer that; the bar is not being asked to
/// separate a known speaker from another known speaker.
pub const CORROBORATE_Z: f32 = 0.6;

/// How many unexplained rows must agree with each other before they are allowed
/// to be a person nobody has met yet. Two: one row is noise, two that resemble
/// each other are corroboration.
pub const MIN_ROWS_TO_CORROBORATE: usize = 2;

/// How much better a library profile must fit a cluster than the runner-up
/// profile before the cluster takes that name.
///
/// Naming is the step the owner sees, and naming the wrong person is worse than
/// leaving "Speaker 2" on screen, so this is stricter than [`MIN_ASSIGN_MARGIN`].
pub const MIN_LIBRARY_MARGIN: f32 = 0.12;

/// Floor on a library match's own similarity.
pub const MIN_LIBRARY_SIMILARITY: f32 = 0.25;

/// Share of the best fit in the meeting a well-heard group needs before an
/// enrolled profile may name it (LUM-0300).
///
/// A profile may name more than one group, so that one person split in two is
/// still one name — but then nothing stopped it from naming a *different*
/// person who merely sounds alike. The runner-up margin cannot catch that when
/// only one person is enrolled, because there is no runner-up: measured on the
/// AMI four-person meeting with one voice enrolled, the similar-sounding
/// unenrolled voice's group took the enrolled name at a cosine of 0.26–0.30
/// while the enrolled person's own group fit at 0.80–0.90, on all three
/// vendors, and the live view then merged the two into one speaker.
///
/// Relative, because the scale moves with the recording (see [`asnorm`]) but a
/// comparison inside one meeting does not. Measured on groups of at least
/// [`LIBRARY_SHARE_SETTLED_ROWS`] rows, over every live pass of the AMI legs: a
/// different person reached at most 0.50 of the best fit, the enrolled person's
/// own groups at least 0.75.
pub const MIN_LIBRARY_SHARE_OF_BEST: f32 = 0.6;

/// The same share for a group of one to three rows (the count includes rows
/// recognised into the group after it was founded). So little audio fits
/// noisily: the enrolled person's own fragments reached as little as 0.43 of
/// the best fit and other people's as much as 0.61, so nothing separates them,
/// and a strict bar here strips the name from the enrolled person's own short
/// lines. This bar only drops the clearly different ones.
pub const MIN_LIBRARY_SHARE_OF_BEST_BRIEF: f32 = 0.4;

/// Rows a group needs before [`MIN_LIBRARY_SHARE_OF_BEST`] applies to it.
pub const LIBRARY_SHARE_SETTLED_ROWS: usize = 4;

/// Cohort z below which a library name the naming step refuses counts as refuted, and
/// the refusal is kept on the group's rows as a veto the saved meeting's re-derivation
/// respects (LUM-0300). Between it and the naming bar
/// ([`super::gates::MIN_COHORT_Z_FOR_MATCH`]) a match is only unproven: correct
/// one-line groups on the AMI meeting score 3.6–4.5, just above the bar, so a veto
/// at the bar itself would cost real people the names of their short first lines.
/// Every name of an absent person in the lab measurement scored 2.90 or less; the
/// matcher's field replay put the names the audio refutes at 2.06 and 3.12.
pub const LIBRARY_VETO_Z: f32 = 3.0;

/// How far either side of an unowned row this pass will look for a neighbour
/// that can answer for it.
///
/// A vendor row can be too short to embed at all — Speechmatics emits
/// word-level rows on this fixture, some as short as 60 ms — and there is
/// nothing acoustic to be done with those. What there is, is context: if the
/// rows on both sides agree, no hand-off happened across this one.
///
/// That argument only holds while the speech is CONTINUOUS. 600 ms rather than
/// the 2 000 ms this shipped with, because two seconds of silence is ample room
/// for somebody else to say a word — and measured on a real Speechmatics
/// capture, that is exactly what happened: at 2 000 ms the fill reached across a
/// ~1 s gap and gave a brief participant's fragment to the speaker on either
/// side of it. At 600 ms it does not fire there, and time-weighted purity is
/// unchanged at 97.5%.
///
/// The trade this encodes is the one the owner has been explicit about twice: a
/// row with somebody else's name is worse than a row with no name.
pub const NEIGHBOUR_FILL_GAP_MS: i64 = 600;

/// Above this, two enrolled profiles are treated as the same person rather than
/// as rivals competing to name a cluster. See the naming step for what it costs
/// when they are not.
pub const DUPLICATE_PROFILE_COSINE: f32 = 0.80;

/// One transcript row as this pass sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttributionRow {
    /// Stable identity of the row in the caller's store. Never interpreted.
    pub id: String,
    pub start_ms: i64,
    pub end_ms: i64,
    /// The reader corrected this row. It is used as evidence — a corrected row
    /// is the most reliable label in the meeting — and never overwritten.
    pub locked_speaker: Option<String>,
}

/// What the pass decided for one row.
#[derive(Debug, Clone, PartialEq)]
pub struct RowVerdict {
    pub id: String,
    /// The cluster this row belongs to, if any. Local to this run.
    pub cluster: Option<usize>,
    /// The library profile id the cluster carries, if it earned one.
    pub speaker: Option<String>,
    /// Similarity that decided it, for diagnostics and gates.
    pub score: f32,
    pub reason: Reason,
    /// Profiles vetoed by negative evidence or incompatible simultaneous rows,
    /// preserved through saved-owner reconciliation.
    pub rejected_profile_ids: Vec<String>,
    /// Qualified candidate clusters refused by a hard membership constraint.
    /// Retained even without a library identity; absent evidence leaves this empty.
    pub refused_clusters: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The reader's own decision. Returned unchanged.
    Locked,
    /// Long enough to have founded or joined a cluster in stage 1.
    Founded,
    /// Recognised in stage 2 against an established cluster.
    Recognised,
    /// Carried no embeddable voiced audio.
    NoVoicedAudio,
    /// Embeddable, but no cluster won by a decisive enough margin.
    Ambiguous,
    /// Too short to embed, but the rows on both sides agree on who was
    /// speaking, so no hand-off happened across it.
    Enclosed,
    /// Too short to found a speaker alone, but enough other unexplained rows
    /// resemble it that together they are somebody.
    Corroborated,
    /// Alone and too short to found, but an enrolled voice matches it
    /// decisively — corroboration from outside the meeting.
    LibraryVouched,
    /// Too little meeting-wide evidence to keep an anonymous owner.
    UnconfirmedSpeaker,
    OutsideSavedRoster,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Locked => "manual",
            Reason::Founded => "row_cluster",
            Reason::Recognised => "row_recognised",
            Reason::NoVoicedAudio => "row_no_voiced_audio",
            Reason::Ambiguous => "row_ambiguous",
            Reason::Enclosed => "row_enclosed_by_agreement",
            Reason::Corroborated => "row_corroborated",
            Reason::LibraryVouched => "row_library_vouched",
            Reason::UnconfirmedSpeaker => "row_unconfirmed_speaker",
            Reason::OutsideSavedRoster => "row_outside_saved_roster",
        }
    }
}

/// Knobs, so a harness can sweep them without editing constants.
#[derive(Debug, Clone, Copy)]
pub struct Opts {
    /// Optional participant count supplied for saved reanalysis.
    pub expected_speaker_count: Option<usize>,
    pub found_z: f32,
    pub found_raw_floor: f32,
    /// The plain cosine two founding groups must reach on average ([`FOUND_GROUP_RAW_FLOOR`]).
    /// `None` restores the per-pair [`Opts::found_raw_floor`] for founding.
    pub found_group_raw_floor: Option<f32>,
    pub assign_z: f32,
    pub assign_z_margin: f32,
    pub corroborate_z: f32,
    pub min_rows_to_corroborate: usize,
    pub min_voiced_samples: usize,
    pub min_voiced_to_found: usize,
    pub library_margin: f32,
    pub library_similarity: f32,
    pub library_share_of_best: f32,
    pub library_share_of_best_brief: f32,
    /// Cohort z a library match needs. See [`library_match_z`].
    pub library_cohort_z: f32,
    /// The same for a group of [`super::gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z`]
    /// rows or more.
    pub library_cohort_z_settled: f32,
    /// Raw cosine a match needs before its cohort z counts. See [`library_match_z`].
    pub library_cohort_floor: f32,
    pub neighbour_fill_gap_ms: i64,
    /// Which rows the voice check heard may still be named by agreeing neighbours (LUM-0310).
    /// See the neighbour-fill step in [`attribute_observed_rows_with_reader_rows`] for the
    /// measurement.
    pub heard_fill: HeardFill,
    /// Let a decisive library match keep two voices apart. See
    /// [`decisive_profile`].
    pub library_separates: bool,
    /// Let a row still unexplained after corroboration join the corroborated group it
    /// decisively matches (LUM-0313). See stage 3c of
    /// [`attribute_observed_rows_with_reader_rows`].
    /// The live engine uses it only in its final pass; measured that way on every replay leg
    /// (72 runs), no run changed on any measure, and the speaker harness's stray reply is named.
    pub join_leftover_groups: bool,
    /// The two-voice rule (LUM-0311). A row counts as two voices when at least this share of
    /// the speech heard in it was two people talking at once ([`VoiceCounts::reaches`]). Such
    /// rows cannot make a speaker by themselves: a founded group made only of them is
    /// dissolved unless the voice library's naming test approves it when groups are founded
    /// (a later step can still leave it unnamed, and it is then dissolved after naming), and
    /// they take no part in corroboration. They still join a founded group that also holds a
    /// one-voice row, and can
    /// be recognised into an existing speaker. `None` turns the rule off. The live engine
    /// applies it only in its final pass.
    pub two_voice_bar: Option<f32>,
    /// In the overlap rule, a group holding at least this many times the other group's line
    /// time keeps a contested enrolled name, when it also fits that person at least as well;
    /// only the smaller group loses it (LUM-0319). `None` takes the name off both. See
    /// [`OVERLAP_DOMINANCE`].
    pub overlap_dominance: Option<f32>,
    /// Let the turn model's same-speaker readings outvote its separations between two
    /// neighbourhoods of similar rows (LUM-0320). See [`local_separation::corroborate`]. Off,
    /// one separation keeps two neighbourhoods apart however often the model heard them as
    /// one speaker. The live engine applies it in every pass, before Stop only from
    /// [`Opts::live_min_turn_agreements`] readings on; the saved-meeting re-derivation (the
    /// safety net after Stop and the manual action) applies it too.
    pub turn_agreements: bool,
    /// The fewest same-speaker readings between two neighbourhoods that can outvote their
    /// separations; the readings must also outnumber them. 0, the default, lets any majority
    /// count, as at Stop and in saved meetings. The live engine raises it in its passes before
    /// Stop ([`Opts::live_min_turn_agreements`]).
    pub min_turn_agreements: usize,
    /// In the live engine's passes before Stop, the same-speaker readings between two
    /// neighbourhoods outvote their separations only when there are at least this many of them
    /// (LUM-0322, [`LIVE_MIN_TURN_AGREEMENTS`]). `None` keeps the readings for the final pass,
    /// which lets any majority count.
    pub live_min_turn_agreements: Option<usize>,
    /// Let a group holding less line time than the speaker floor join the shown group its voice
    /// clearly matches (LUM-0324; see [`small_groups::join_small_groups`]). The live engine applies
    /// it only in its final pass, at Stop; the saved-meeting re-derivation applies it too.
    pub join_small_groups: bool,
    /// At Stop, report each anonymous speaker under the speaker floor whose voice is clearly its
    /// own, so the transcript buffer keeps it (LUM-0326; see `live_rows::quiet_speakers`). Only
    /// the live engine's final pass reads it.
    pub show_quiet_speakers: bool,
    /// Most rows one pass decides together ([`MEETING_WINDOW_ROWS`]). A meeting with more is
    /// decided in windows of this many, half a window apart (LUM-0328; see [`long_meeting`]).
    pub window_rows: usize,
    /// How many earlier lines of each speaker a live pass also takes once its window no longer
    /// starts the meeting, so a person back after a long silence is grouped with their own
    /// lines (LUM-0330; see `LiveRowAttributor::earlier_units`). `0` takes none. Only the live
    /// engine's passes before Stop read it.
    pub earlier_lines: usize,
    /// Once a live pass can no longer take the whole meeting, the most units its window holds
    /// from then on ([`RECENT_UNITS`], LUM-0330; see `LiveRowAttributor::run`). `0` leaves the
    /// window as large as a pass admits, sliding over the meeting, as it was before. Only the
    /// live engine's passes before Stop read it.
    pub recent_units: usize,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            expected_speaker_count: None,
            found_z: FOUND_Z,
            found_raw_floor: FOUND_RAW_FLOOR,
            found_group_raw_floor: Some(FOUND_GROUP_RAW_FLOOR),
            assign_z: ASSIGN_Z,
            assign_z_margin: ASSIGN_Z_MARGIN,
            corroborate_z: CORROBORATE_Z,
            min_rows_to_corroborate: MIN_ROWS_TO_CORROBORATE,
            min_voiced_samples: MIN_VOICED_SAMPLES,
            min_voiced_to_found: MIN_VOICED_SAMPLES_TO_FOUND,
            library_margin: MIN_LIBRARY_MARGIN,
            library_similarity: MIN_LIBRARY_SIMILARITY,
            library_share_of_best: MIN_LIBRARY_SHARE_OF_BEST,
            library_share_of_best_brief: MIN_LIBRARY_SHARE_OF_BEST_BRIEF,
            library_cohort_z: super::gates::MIN_COHORT_Z_FOR_MATCH,
            library_cohort_z_settled: super::gates::MIN_COHORT_Z_FOR_WELL_EVIDENCED_MATCH,
            library_cohort_floor: super::gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT,
            neighbour_fill_gap_ms: NEIGHBOUR_FILL_GAP_MS,
            heard_fill: HeardFill::MarginOnly,
            library_separates: true,
            join_leftover_groups: true,
            two_voice_bar: Some(TWO_VOICE_BAR),
            overlap_dominance: Some(OVERLAP_DOMINANCE),
            turn_agreements: true,
            min_turn_agreements: 0,
            live_min_turn_agreements: Some(LIVE_MIN_TURN_AGREEMENTS),
            join_small_groups: true,
            show_quiet_speakers: true,
            window_rows: MEETING_WINDOW_ROWS,
            earlier_lines: EARLIER_LINES,
            recent_units: RECENT_UNITS,
        }
    }
}

/// Which heard rows the neighbour fill may name ([`Opts::heard_fill`], LUM-0310). A row
/// with no voice to judge may always be named by agreeing neighbours.
// `Any` and `Never` are measurement settings: only the replay harness builds them.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeardFill {
    /// Any heard row, however its voice scored (the rule before LUM-0310).
    Any,
    /// A heard row only when its voice cleared the recognition bar, lost only on the
    /// runner-up margin, and its best match is the group the agreeing neighbours share:
    /// the voice and the context point at the same person.
    MarginOnly,
    /// No heard row.
    Never,
}

/// An enrolled voice: profile id and its L2-normalised centroid.
pub type LibraryProfile = (String, Vec<f32>);

/// Model-scoped positive and rejected examples from one library snapshot.
#[derive(Clone, Copy)]
pub struct LibraryEvidence<'a> {
    pub profiles: &'a [LibraryProfile],
    pub negatives: &'a [LibraryProfile],
}

/// Rows one pass decides together when a meeting is too long for a single pass (LUM-0328):
/// what [`admit_attribution`] takes at the model's 256 dimensions with up to 24 library vectors,
/// and the live engine's window. On the app's own recording of a public meeting 700 rows are
/// about 24 minutes.
pub const MEETING_WINDOW_ROWS: usize = 700;

/// Most rows a meeting may have. Windows keep the work of each pass bounded however long the
/// meeting is; this bounds the number of passes. At about thirty rows a minute it is a day and
/// a half of meeting.
pub const MAX_MEETING_ROWS: usize = 65_536;

// These are resource limits, not recognition thresholds. A refused pass returns
// no verdicts, so the caller cannot persist a partially analyzed meeting.
pub const MAX_ATTRIBUTION_ROWS: usize = 1_024;
const MAX_LIBRARY_VECTORS: usize = 8_192;
const MAX_EMBEDDING_DIMENSIONS: usize = 256;
const MAX_SCORE_COMPONENTS: usize = 128 * 1024 * 1024;
const MAX_LINKAGE_WORK: usize = 16 * 1024 * 1024;
pub const ATTRIBUTION_LIMIT: &str = "attribution_limit";

pub fn admit_attribution(rows: usize, library: LibraryEvidence<'_>) -> Result<(), String> {
    let vectors = library
        .profiles
        .len()
        .saturating_add(library.negatives.len());
    let dimensions = library
        .profiles
        .iter()
        .chain(library.negatives)
        .map(|(_, v)| v.len())
        .max()
        .unwrap_or(256)
        .max(256);
    // Row pairs, row/centroid library scoring and negative vetoes. Centroids
    // never outnumber rows. The remaining linkage has its own runtime budget.
    let components = rows
        .saturating_mul(rows.saturating_add(vectors.saturating_mul(2)))
        .saturating_mul(dimensions);
    if rows > MAX_ATTRIBUTION_ROWS
        || vectors > MAX_LIBRARY_VECTORS
        || dimensions > MAX_EMBEDDING_DIMENSIONS
        || components > MAX_SCORE_COMPONENTS
    {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    Ok(())
}

/// Whether a meeting of `rows` rows can be attributed at all: in one pass, or in windows when it
/// is too long for one (LUM-0328).
pub fn admit_meeting(rows: usize, library: LibraryEvidence<'_>, opts: Opts) -> Result<(), String> {
    match long_meeting::window_for(rows, library, opts) {
        Some(_) => Ok(()),
        None => admit_attribution(rows, library),
    }
}

struct AttributionWork<'a> {
    remaining: usize,
    cancelled: &'a dyn Fn() -> bool,
    until_poll: usize,
}

impl<'a> AttributionWork<'a> {
    fn new(cancelled: &'a dyn Fn() -> bool) -> Self {
        Self {
            remaining: MAX_LINKAGE_WORK,
            cancelled,
            until_poll: 256,
        }
    }

    fn spend(&mut self, amount: usize) -> Result<(), String> {
        // The production callback consults the meeting store. Poll at outer
        // boundaries and every 256 pair visits, not once per scalar addition.
        if amount == 0 || amount >= self.until_poll {
            if (self.cancelled)() {
                return Err("cancelled".into());
            }
            self.until_poll = 256;
        } else {
            self.until_poll -= amount;
        }
        self.remaining = self
            .remaining
            .checked_sub(amount)
            .ok_or_else(|| ATTRIBUTION_LIMIT.to_string())?;
        Ok(())
    }
}

fn rejected_by_library(candidate: &[f32], negatives: &[&[f32]], threshold: f32) -> bool {
    negatives
        .iter()
        .any(|negative| super::gates::cosine_similarity(candidate, negative) >= threshold)
}

/// The row's own audio, clamped to the recording.
///
/// # Why there is no voice-activity trimming here
///
/// The obvious refinement is to run VAD inside the row and embed only the
/// voiced part, so a long mostly-silent row is judged on what was actually
/// said. It was built, measured, and removed, because it makes the answer
/// worse on every fixture tried:
///
/// | | rows correct | clusters (truth) |
/// | --- | ---: | ---: |
/// | `dominant-live`, raw row audio | **100%** | **5 (5)** |
/// | `dominant-live`, silero-trimmed | 88.6% | 8 (5) |
/// | AMI, raw row audio | 94.3% time-weighted | 5 (4) |
/// | AMI, silero-trimmed | 92.1% time-weighted | 6 (4) |
///
/// Two reasons, and both are about what an embedding is. Concatenating
/// disjoint voiced spans splices audio across the joins, and the model was
/// trained on continuous speech, not on a cut-up of it. And the onsets and
/// offsets VAD trims are not filler — they carry the articulation that
/// distinguishes one voice from another.
///
/// The bounds are already a speech region: the vendor transcribed words from
/// it. Trimming inside it is second-guessing a decision that has more
/// information than this pass does.
pub fn row_samples(pcm16k: &[f32], start_ms: i64, end_ms: i64) -> &[f32] {
    let start = ms_to_sample(start_ms).min(pcm16k.len());
    let end = ms_to_sample(end_ms).clamp(start, pcm16k.len());
    &pcm16k[start..end]
}

fn ms_to_sample(ms: i64) -> usize {
    if ms <= 0 {
        0
    } else {
        (ms as usize).saturating_mul(SAMPLE_RATE) / 1000
    }
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    // Both sides are L2-normalised by the embedder and by `normalise`, so the
    // dot product is the cosine. Guarded against a dimension mismatch rather
    // than trusting it, because a model swap must not silently score garbage.
    if a.len() != b.len() {
        return -1.0;
    }
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn normalise(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// Cohort statistics for one embedding: mean and spread of its similarity to the
/// closest `topn` members of a fixed reference cohort.
///
/// See [`asnorm`] for why this exists.
pub fn cohort_stats(v: &[f32], cohort: &[&[f32]], topn: usize) -> (f32, f32) {
    let mut sims: Vec<f32> = cohort.iter().map(|c| cosine(v, c)).collect();
    sims.sort_by(|a, b| b.total_cmp(a));
    let k = topn.min(sims.len()).max(1);
    let top = &sims[..k];
    let mean = top.iter().sum::<f32>() / k as f32;
    let var = top.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / k as f32;
    (mean, var.sqrt().max(1e-6))
}

/// Adaptive score normalisation: a raw cosine expressed in standard deviations
/// above what each side scores against a fixed reference cohort.
///
/// # Why a raw cosine cannot be thresholded
///
/// Measured on this repository's own fixtures, the similarity between two rows
/// of the **same** speaker whose shorter side is 0.8–1.2 s:
///
/// | fixture | same-speaker min | same-speaker median |
/// | --- | ---: | ---: |
/// | host-led, clean LibriSpeech | 0.237 | 0.355 |
/// | balanced, 8 kbit/s VoIP | 0.331 | **0.634** |
///
/// The same question, the same model, the same row lengths — and the answer
/// moves by a factor of nearly two. A constant bar tuned on one is wrong on the
/// other, and the repository's own status board recorded the same finding from
/// the other direction: on real recordings a same-voice score runs 0.610–0.926
/// where `gates.rs` had assumed ~0.97. **The ordering transfers; the scale does
/// not.**
///
/// Normalising expresses the score relative to the reference cohort; it does
/// not guarantee separation for every recording. Distinct voices can both be
/// unusually similar relative to that cohort. Independently corroborated local
/// speaker changes therefore remain hard exclusions even above the score bar.
/// The online match gate also uses cohort scores
/// ([`super::gates::MIN_COHORT_Z_FOR_CLUSTER_MATCH`]).
pub fn asnorm(cos: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    0.5 * ((cos - a.0) / a.1 + (cos - b.0) / b.1)
}

/// How many cohort members feed [`cohort_stats`]. The cohort ships 16 vectors;
/// the closest ten describe the neighbourhood without letting the far tail
/// flatten the spread.
pub const COHORT_TOP_N: usize = 10;

/// Average-linkage agglomerative clustering over a precomputed similarity
/// matrix, with a hard cannot-link constraint.
///
/// Takes the matrix rather than the embeddings because the score that should
/// drive clustering is not a raw cosine — see [`asnorm`]. Keeping the metric
/// out here means the linkage cannot silently disagree with the bar it is
/// compared against.
///
/// Order-independent: at every step it merges the globally closest pair, so the
/// answer does not depend on the order rows arrived in. That is the property
/// the online path cannot have and the whole reason this pass can do better.
///
/// `cannot_link(i, j)` is respected transitively — a group containing `i` may
/// never absorb a group containing `j`. It carries the one piece of evidence
/// acoustics cannot supply: **two rows that sound alike but happened at the
/// same time are two people**, since nobody talks over themselves.
#[cfg(test)]
pub fn average_linkage_matrix(
    sim: &[Vec<f32>],
    threshold: f32,
    cannot_link: impl Fn(usize, usize) -> bool,
) -> Vec<usize> {
    average_linkage_matrix_cancellable(
        sim,
        threshold,
        cannot_link,
        &mut AttributionWork::new(&|| false),
    )
    .expect("test matrix must fit the attribution budget")
}

/// The pass.
///
/// `pcm16k` is the whole meeting at 16 kHz mono. `rows` are the transcript rows
/// in any order. `library` is the enrolled voices, which may be empty — the
/// clustering does not need it, and without it the verdicts carry a cluster but
/// no name, which is exactly "Speaker 1 / Speaker 2".
#[cfg(test)]
pub fn attribute_rows(
    pcm16k: &[f32],
    rows: &[AttributionRow],
    library: &[LibraryProfile],
    embedder: &SpeakerEmbedder,
    opts: Opts,
) -> Vec<RowVerdict> {
    // Fixture callers have no acoustic turn model, so they supply no local
    // separations: the row-audio algorithm with its admission and work budget.
    admit_attribution(
        rows.len(),
        LibraryEvidence {
            profiles: library,
            negatives: &[],
        },
    )
    .expect("fixture attribution must fit the explicit work budget");
    let observed = observe_rows(pcm16k, rows, embedder, opts);
    attribute_observed_rows(rows, library, opts, &observed)
}

/// Row attribution with independent acoustic turn constraints. Inference runs
/// one bounded context or row at a time so cancellation stops further work.
#[cfg(test)]
pub fn attribute_rows_with_local_turns(
    pcm16k: &[f32],
    rows: &[AttributionRow],
    library: &[LibraryProfile],
    embedder: &SpeakerEmbedder,
    segmenter: &super::segmentation::PyannoteSegmenter,
    opts: Opts,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    attribute_rows_with_library_evidence(
        pcm16k,
        rows,
        LibraryEvidence {
            profiles: library,
            negatives: &[],
        },
        embedder,
        segmenter,
        &[],
        opts,
        cancelled,
    )
}

/// Whose decision a row sits under, when a reader made one and the row is still handed over as
/// an ordinary row: `Some` with the id of the speaker the reader named or of the one a
/// correction gave the row, `Some` with an empty id for a row the reader marked as nobody they
/// can name, and `None` for a row under no decision. The small-group join leaves the groups of
/// rows under a decision where they are (LUM-0324), and a long meeting never joins two speakers
/// that sit under different decisions (LUM-0328).
pub type ReaderRow = Option<String>;

/// Saved attribution: retain the original row-audio algorithm, but refuse work
/// beyond its budget and stop before returning any partial result on cancellation.
/// The segmentation model's readings add different-speaker constraints and each
/// row's voice counts, which can dissolve a founded group made only of two-voice
/// rows ([`Opts::two_voice_bar`]); they never assign an owner on their own.
/// `reader_rows[i]` names the speaker when `rows[i]` is a line of a speaker the reader named: a
/// rename marks the speaker, not its lines, so the small-group join is told which groups to
/// leave where they are (LUM-0324). A list with no entries means no row is under a decision.
#[allow(clippy::too_many_arguments)]
pub fn attribute_rows_with_library_evidence(
    pcm16k: &[f32],
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    embedder: &SpeakerEmbedder,
    segmenter: &super::segmentation::PyannoteSegmenter,
    reader_rows: &[ReaderRow],
    opts: Opts,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    attribute_saved_rows(
        rows,
        library,
        reader_rows,
        opts,
        pcm16k.len(),
        |start, end| segmenter.read_context(&pcm16k[start..end]),
        || observe_rows_cancellable(pcm16k, rows, embedder, opts, cancelled),
        cancelled,
    )
}

/// [`attribute_rows_with_library_evidence`] after the models: `read` gives each context's
/// reading and `observe` each row's own embedding, in that order.
#[allow(clippy::too_many_arguments)]
fn attribute_saved_rows(
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    reader_rows: &[ReaderRow],
    opts: Opts,
    samples: usize,
    read: impl FnMut(usize, usize) -> Result<super::segmentation::ContextReading, String>,
    observe: impl FnOnce() -> Result<Vec<Observed>, String>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    if cancelled() {
        return Err("cancelled".into());
    }
    admit_meeting(rows.len(), library, opts)?;
    let evidence = local_separation::collect(rows, samples, read, cancelled)?;
    let observed = observe()?;
    let mut verdicts = attribute_meeting(
        rows,
        library,
        opts,
        &observed,
        &evidence.separations,
        &evidence.agreements,
        &evidence.voices,
        reader_rows,
        cancelled,
    )?;
    saved_roster::reconcile(
        rows,
        &observed,
        &evidence,
        reader_rows,
        &mut verdicts,
        opts,
        cancelled,
    )?;
    if cancelled() {
        return Err("cancelled".into());
    }
    Ok(verdicts)
}

#[derive(Clone)]
struct Observed {
    index: usize,
    embedding: Vec<f32>,
    voiced: usize,
}

/// One row's own acoustic evidence: everything the pass needs from its audio.
///
/// It depends on nothing but that row's samples, so a live caller computes it
/// once when the row's audio arrives and reuses it on every later pass instead
/// of re-reading audio the capture buffer may already have released.
#[derive(Debug, Clone, PartialEq)]
pub struct RowObservation {
    pub embedding: Vec<f32>,
    /// Samples the embedding was computed from.
    pub voiced: usize,
}

/// Observe one row's samples exactly as the pass observes a row: the same
/// floor, the same explicit-floor embedder entry point. `None` when the row is
/// too short to embed or the embedder refuses it.
pub fn observe_row_samples(
    samples: &[f32],
    embedder: &SpeakerEmbedder,
    opts: Opts,
) -> Option<RowObservation> {
    if samples.len() < opts.min_voiced_samples {
        return None;
    }
    match embedder.embed_samples_16k(samples, opts.min_voiced_samples) {
        // A vector with a non-finite component or no length is not a voice:
        // admitted, it would spoil every comparison that touches it (LUM-0199).
        Ok(Some(embedding)) if super::is_usable_embedding(&embedding) => Some(RowObservation {
            embedding,
            voiced: samples.len(),
        }),
        _ => None,
    }
}

/// How far apart consecutive [`local_separations`] windows start, in 16 kHz samples. A
/// caller that segments audio as it arrives can stop at a multiple of it, so a window
/// still growing is read once per hop rather than once per pass.
pub(crate) use local_separation::HOP_SAMPLES as LOCAL_SEPARATION_HOP_SAMPLES;
pub(crate) use long_meeting::TIE_SHARE;

/// How much of one row the segmentation model heard as one voice and as two at once, in
/// 16 kHz samples summed over every context that covers it (LUM-0311). Contexts overlap by
/// half, so most audio counts twice; only the proportion is used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VoiceCounts {
    pub one: usize,
    pub two: usize,
}

impl VoiceCounts {
    /// The share of the row's heard speech that was two voices at once is at least `bar`.
    /// Written as what qualifies, so a bar that is not a number never does, and a row nothing
    /// was heard in never does.
    pub fn reaches(&self, bar: f32) -> bool {
        let heard = self.one.saturating_add(self.two);
        heard > 0 && self.two as f64 >= f64::from(bar) * heard as f64
    }
}

/// What the segmentation model adds to the rows' own voices — the same evidence the saved
/// pass collects before it clusters, and the live attributor gathers as audio arrives.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LocalEvidence {
    /// Row pairs heard as two different local speakers inside one context (LUM-0303).
    pub separations: Vec<(usize, usize)>,
    /// Row pairs heard as the same local speaker inside one context (LUM-0320).
    pub agreements: Vec<(usize, usize)>,
    /// Each row's speech heard as one voice and as two, in the rows' order (LUM-0311).
    pub voices: Vec<VoiceCounts>,
}

/// [`LocalEvidence`] for `rows`. `samples` is how much audio exists; contexts past it are
/// skipped or truncated, so a live caller can ask again as audio arrives.
pub(crate) fn local_evidence(
    rows: &[AttributionRow],
    samples: usize,
    read: impl FnMut(usize, usize) -> Result<super::segmentation::ContextReading, String>,
    cancelled: &dyn Fn() -> bool,
) -> Result<LocalEvidence, String> {
    local_separation::collect(rows, samples, read, cancelled)
}

/// The pass over observations computed earlier — [`attribute_rows_with_library_evidence`]
/// without the audio. `observations[i]` belongs to `rows[i]`. `reader_rows[i]` says whose
/// decision `rows[i]` sits under although it is handed over as an ordinary row (the live engine
/// lets a corrected row take part like any other, so its speaker can still form a group); the
/// small-group join leaves the groups of such rows where they are (LUM-0324). A list with no
/// entries means no row is under a decision.
#[allow(clippy::too_many_arguments)]
pub fn attribute_observations(
    rows: &[AttributionRow],
    observations: &[Option<RowObservation>],
    library: LibraryEvidence<'_>,
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    voices: &[VoiceCounts],
    reader_rows: &[ReaderRow],
    opts: Opts,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    if observations.len() != rows.len() {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    let observed: Vec<Observed> = observations
        .iter()
        .enumerate()
        .filter_map(|(index, o)| {
            o.as_ref().map(|o| Observed {
                index,
                embedding: o.embedding.clone(),
                voiced: o.voiced,
            })
        })
        .collect();
    attribute_meeting(
        rows,
        library,
        opts,
        &observed,
        separations,
        agreements,
        voices,
        reader_rows,
        cancelled,
    )
}

/// The pass for a meeting of any length: one pass when it fits one, and otherwise windows that
/// overlap, each of them that same pass (LUM-0328; see [`long_meeting`]).
#[allow(clippy::too_many_arguments)]
fn attribute_meeting(
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    voices: &[VoiceCounts],
    reader_rows: &[ReaderRow],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    match long_meeting::window_for(rows.len(), library, opts) {
        Some(window) => long_meeting::attribute(
            rows,
            library,
            opts,
            observed,
            separations,
            agreements,
            voices,
            reader_rows,
            window,
            cancelled,
        ),
        None => attribute_observed_rows_with_reader_rows(
            rows,
            library,
            opts,
            observed,
            separations,
            agreements,
            voices,
            reader_rows,
            cancelled,
        ),
    }
}

#[cfg(test)]
fn observe_rows(
    pcm16k: &[f32],
    rows: &[AttributionRow],
    embedder: &SpeakerEmbedder,
    opts: Opts,
) -> Vec<Observed> {
    observe_rows_cancellable(pcm16k, rows, embedder, opts, &|| false)
        .expect("uncancellable observation cannot be cancelled")
}

fn observe_rows_cancellable(
    pcm16k: &[f32],
    rows: &[AttributionRow],
    embedder: &SpeakerEmbedder,
    opts: Opts,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Observed>, String> {
    let mut observed: Vec<Observed> = Vec::new();

    for (index, row) in rows.iter().enumerate() {
        if cancelled() {
            return Err("cancelled".into());
        }
        let voiced = row_samples(pcm16k, row.start_ms, row.end_ms);
        if voiced.len() < opts.min_voiced_samples {
            continue;
        }
        // `embed_turn_16k` refuses under its own 1 200 ms floor, which is the
        // very refusal this pass exists to avoid, so the short arm goes through
        // the explicit-floor entry point. Everything else about the call —
        // level floor, speech-envelope check, CMN, L2 — is identical.
        let embedded = embedder.embed_samples_16k(voiced, opts.min_voiced_samples);
        match embedded {
            Ok(Some(embedding)) => observed.push(Observed {
                index,
                embedding,
                voiced: voiced.len(),
            }),
            // A refusal or an inference error leaves the row unnamed. It does
            // NOT remove evidence from its neighbours, which is the compounding
            // failure the grid path has: every other row still carries its own
            // audio and is unaffected.
            _ => continue,
        }
    }

    if cancelled() {
        return Err("cancelled".into());
    }
    Ok(observed)
}

#[cfg(test)]
fn attribute_observed_rows(
    rows: &[AttributionRow],
    library: &[LibraryProfile],
    opts: Opts,
    observed: &[Observed],
) -> Vec<RowVerdict> {
    attribute_observed_rows_with_separations(rows, library, opts, observed, &[])
}

#[cfg(test)]
fn attribute_observed_rows_with_separations(
    rows: &[AttributionRow],
    library: &[LibraryProfile],
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
) -> Vec<RowVerdict> {
    attribute_observed_rows_with_evidence(rows, library, opts, observed, separations, &[])
}

#[cfg(test)]
fn attribute_observed_rows_with_evidence(
    rows: &[AttributionRow],
    library: &[LibraryProfile],
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
    voices: &[VoiceCounts],
) -> Vec<RowVerdict> {
    attribute_observed_rows_cancellable(
        rows,
        LibraryEvidence {
            profiles: library,
            negatives: &[],
        },
        opts,
        observed,
        separations,
        &[],
        voices,
        &|| false,
    )
    .expect("uncancellable constraints cannot be cancelled")
}

/// [`attribute_observed_rows_with_reader_rows`] with no rows under a reader's decision, as most
/// tests want.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn attribute_observed_rows_cancellable(
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    voices: &[VoiceCounts],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    attribute_observed_rows_with_reader_rows(
        rows,
        library,
        opts,
        observed,
        separations,
        agreements,
        voices,
        &[],
        cancelled,
    )
}

/// The pass over observations. `reader_rows[i]` says whose decision `rows[i]` sits under
/// although it is handed over as an ordinary row: a live correction (see
/// [`attribute_observations`]) or a line of a speaker the reader named. The small-group join
/// leaves their groups where they are (LUM-0324). A list with no entries means no row is under
/// a decision.
#[allow(clippy::too_many_arguments)]
fn attribute_observed_rows_with_reader_rows(
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    voices: &[VoiceCounts],
    reader_rows: &[ReaderRow],
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    let mut work = AttributionWork::new(cancelled);
    work.spend(0)?;
    admit_attribution(rows.len(), library)?;
    if observed.len() > rows.len()
        || observed
            .iter()
            .any(|o| o.index >= rows.len() || o.embedding.len() > MAX_EMBEDDING_DIMENSIONS)
    {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    let LibraryEvidence {
        profiles: library,
        negatives,
    } = library;
    let mut verdicts: Vec<RowVerdict> = rows
        .iter()
        .map(|r| RowVerdict {
            id: r.id.clone(),
            rejected_profile_ids: Vec::new(),
            refused_clusters: Vec::new(),
            cluster: None,
            speaker: r.locked_speaker.clone(),
            score: 0.0,
            reason: if r.locked_speaker.is_some() {
                Reason::Locked
            } else {
                Reason::NoVoicedAudio
            },
        })
        .collect();

    if observed.is_empty() {
        return Ok(verdicts);
    }

    // Rejection authority is independent of a usable positive centroid. A
    // profile can retain current-model corrections while its centroid is absent
    // or from an older model; its stored meeting name must still be vetoable.
    let mut negative_index: BTreeMap<&str, Vec<&[f32]>> = BTreeMap::new();
    for (id, _) in library {
        negative_index.entry(id.as_str()).or_default();
    }
    for (id, vector) in negatives {
        negative_index.entry(id.as_str()).or_default().push(vector);
    }
    let rejection_ids: Vec<&str> = negative_index.keys().copied().collect();
    let rejection_examples: Vec<&[&[f32]]> = negative_index.values().map(Vec::as_slice).collect();
    let positive_rejection_indices: Vec<usize> = library
        .iter()
        .map(|(id, _)| {
            rejection_ids
                .binary_search(&id.as_str())
                .expect("positive profile is in rejection index")
        })
        .collect();
    let mut row_rejected = vec![vec![false; rejection_ids.len()]; rows.len()];
    for o in observed {
        work.spend(0)?;
        for (p, negatives) in rejection_examples.iter().enumerate() {
            row_rejected[o.index][p] =
                rejected_by_library(&o.embedding, negatives, opts.library_similarity);
        }
    }

    // ---- 2. score every pair the way the bar is calibrated ----------------
    //
    // Cohort-normalised, not raw cosine. A raw cosine's SCALE moves with the
    // recording condition — measured on this repository's own fixtures, two
    // rows of one speaker whose shorter side is 0.8-1.2 s score 0.355 (median)
    // on clean stitched speech and 0.634 on an 8 kbit/s VoIP leg. A constant
    // tuned on either is wrong on the other. See [`asnorm`].
    let cohort =
        super::reference_cohort::reference_cohort_for(super::embedder::EMBEDDING_MODEL_TAG);
    let mut stats = Vec::with_capacity(observed.len());
    for o in observed {
        work.spend(0)?;
        stats.push(cohort_stats(&o.embedding, cohort, COHORT_TOP_N));
    }
    let n = observed.len();
    // The plain cosines are kept beside their normalised scores: corroborating
    // a live pass's separations reads every long pair's cosine, and computing
    // them again made a full window's pass about half as slow again (LUM-0303).
    let mut raw = vec![vec![0.0f32; n]; n];
    let mut sim = vec![vec![0.0f32; n]; n];
    for i in 0..n {
        work.spend(0)?;
        work.spend(n)?;
        // A pair scores the same read from either side, to the last bit (a product and a sum
        // of two terms do not depend on the order of their operands), so each pair is scored
        // once. Scoring every pair twice was half of a pass's time, and most of it in a
        // development build (LUM-0330).
        for j in i..n {
            let cos = cosine(&observed[i].embedding, &observed[j].embedding);
            let score = asnorm(cos, stats[i], stats[j]);
            raw[i][j] = cos;
            raw[j][i] = cos;
            sim[i][j] = score;
            sim[j][i] = score;
        }
    }
    let corroborated = local_separation::corroborate(
        rows,
        observed,
        &raw,
        &sim,
        &stats,
        opts,
        separations,
        agreements,
        cancelled,
    )?;
    let cannot_link = |a: usize, b: usize| {
        let (a, b) = (observed[a].index, observed[b].index);
        rows_overlap(&rows[a], &rows[b]) || corroborated.conflicts(a, b)
    };
    // Which enrolled person each observation decisively is, when the library
    // says so and no correction rejects that person for it. Two enrolments of
    // one voice are one person: without grouping them, a speaker enrolled
    // twice was split in two, their names alternating row by row.
    work.spend(library.len().saturating_mul(library.len()))?;
    let person = duplicate_profile_groups(library);
    let observed_voice: Vec<Option<usize>> = observed
        .iter()
        .map(|o| {
            if !opts.library_separates || library.is_empty() {
                return None;
            }
            decisive_profile(&o.embedding, library, opts)
                .filter(|&p| !row_rejected[o.index][positive_rejection_indices[p]])
                .map(|p| person[p])
        })
        .collect();
    let voices_differ = |a: usize, b: usize| matches!((observed_voice[a], observed_voice[b]), (Some(x), Some(y)) if x != y);

    // ---- 3. stage 1: found the speaker set from rows long enough to trust ---
    //
    // Only rows carrying [`Opts::min_voiced_to_found`] of audio may say that a
    // person exists. That bar is measured, not guessed: below about two seconds
    // the same-speaker and different-speaker score distributions OVERLAP on
    // both fixtures, so a short row cannot settle the question either way. At
    // and above it the original clean/VoIP fixtures separated — same-speaker
    // z ≥ 2.3 against different-speaker z ≤ 1.5. That calibration is not a
    // universal guarantee: independent local constraints veto unsupported
    // merges when new voices also pass the similarity gates.
    //
    // Letting short rows found was the previous shape and it is what made a
    // five-person call render as twelve speakers: every brief row failed to
    // reach any bar tuned for long rows, so each one became its own person.
    let two_voices = |k: usize| {
        opts.two_voice_bar.is_some_and(|bar| {
            voices
                .get(observed[k].index)
                .is_some_and(|counts| counts.reaches(bar))
        })
    };
    let founders: Vec<usize> = (0..n)
        .filter(|&k| {
            observed[k].voiced >= opts.min_voiced_to_found
                && rows[observed[k].index].locked_speaker.is_none()
        })
        .collect();

    // A meeting whose every row is short still deserves an answer. With nothing
    // long enough to found, every automatic observation takes part — less
    // reliable, which is the honest state of that meeting. Reader-supplied
    // owners remain locked evidence; they are never automatic founders.
    let founder_set: Vec<usize> = if founders.is_empty() {
        (0..n)
            .filter(|&k| rows[observed[k].index].locked_speaker.is_none())
            .collect()
    } else {
        founders
    };

    // The conjunction: two groups may only merge where the normalised score clears
    // `found_z` AND the plain cosine is plausible — on average over the two groups'
    // rows ([`FOUND_GROUP_RAW_FLOOR`], the linkage's gate). With the group floor off,
    // implausible pairs are pushed to negative infinity instead, so a group carrying a
    // single such pair is held back by it for good.
    let mut founder_sim = Vec::with_capacity(founder_set.len());
    let mut founder_raw = Vec::new();
    for &a in &founder_set {
        work.spend(founder_set.len())?;
        founder_sim.push(
            founder_set
                .iter()
                .map(|&b| {
                    if opts.found_group_raw_floor.is_none()
                        && a != b
                        && cosine(&observed[a].embedding, &observed[b].embedding)
                            < opts.found_raw_floor
                    {
                        f32::NEG_INFINITY
                    } else {
                        sim[a][b]
                    }
                })
                .collect(),
        );
        if opts.found_group_raw_floor.is_some() {
            founder_raw.push(founder_set.iter().map(|&b| raw[a][b]).collect::<Vec<f32>>());
        }
    }
    let founder_labels = average_linkage_gated_cancellable(
        &founder_sim,
        opts.found_z,
        |i, j| {
            cannot_link(founder_set[i], founder_set[j])
                || voices_differ(founder_set[i], founder_set[j])
        },
        opts.found_group_raw_floor.map(|floor| Gate {
            matrix: &founder_raw,
            floor,
        }),
        &mut work,
    )?;
    let mut cluster_count = founder_labels.iter().copied().max().map_or(0, |m| m + 1);

    // A group every founder of which the segmentation model heard as two people talking
    // at once ([`Opts::two_voice_bar`], LUM-0311) is no speaker. A line holding two voices
    // resembles neither person enough to join them, so on its own it founds a group of its
    // own: on three whole public meetings three quarters of the speech in extra groups was
    // crosstalk, against a quarter in people's main groups. Such lines still take part
    // here, so they join a person's group alongside that person's own lines; taken out of
    // founding altogether they could only be recognised, which a line resembling two
    // people rarely is decisively, and a person's own long lines fell to unnamed. Only a
    // group made of them alone is dissolved; its rows go on to be recognised, like rows too
    // short to found.
    //
    // Nor is a group the voice library's naming test approves when groups are founded
    // ([`library_name_holds`], with the bars the naming step would pick for the group's
    // founders). Dissolved, such a group's lines lost an enrolled person's name — with one
    // speaker enrolled, four AMI cuts lost 1.3–1.8 points of accuracy. A group that only
    // resembles a profile is not exempt. In two narrow cases this is stricter than the naming
    // step: the cohort bar comes from the founders, where a group that grows to ten rows would
    // be named at the settled bar, and the best fit counts groups this step goes on to dissolve.
    //
    // A group kept only this way claims a name more weakly than a person's own group, and is
    // dissolved after naming if it ends without one (LUM-0315; see the naming step): later
    // steps left most kept groups unnamed, and in the overlap rule they clashed with the
    // person's own group, so both lost the name.
    let mut stays = vec![false; cluster_count];
    let mut kept_by_library = vec![false; cluster_count];
    let mut founded_voice: Vec<Vec<f32>> = vec![Vec::new(); cluster_count];
    for (slot, &k) in founder_set.iter().enumerate() {
        let c = founder_labels[slot];
        if !two_voices(k) {
            stays[c] = true;
        }
        if !library.is_empty() && opts.two_voice_bar.is_some() {
            let w = observed[k].voiced as f32;
            let acc = &mut founded_voice[c];
            if acc.is_empty() {
                *acc = vec![0.0; observed[k].embedding.len()];
            }
            for (a, x) in acc.iter_mut().zip(observed[k].embedding.iter()) {
                *a += x * w;
            }
        }
    }
    if stays.iter().any(|stays| !stays) && !library.is_empty() {
        founded_voice.iter_mut().for_each(|voice| normalise(voice));
        let mut founded_best_fit = vec![f32::NEG_INFINITY; library.len()];
        for voice in founded_voice.iter().filter(|voice| !voice.is_empty()) {
            work.spend(library.len())?;
            if let Some((p, score)) = library
                .iter()
                .enumerate()
                .map(|(p, (_, profile))| (p, cosine(voice, profile)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                founded_best_fit[person[p]] = founded_best_fit[person[p]].max(score);
            }
        }
        for c in 0..cluster_count {
            if stays[c] || founded_voice[c].is_empty() {
                continue;
            }
            work.spend(library.len() + cohort.len())?;
            let voice = &founded_voice[c];
            let Some(winner) = decisive_profile(voice, library, opts) else {
                continue;
            };
            let rejection = positive_rejection_indices[winner];
            let refused = rejected_by_library(
                voice,
                rejection_examples[rejection],
                opts.library_similarity,
            ) || founder_set
                .iter()
                .zip(&founder_labels)
                .any(|(&k, &group)| group == c && row_rejected[observed[k].index][rejection]);
            if refused {
                continue;
            }
            let founders = founder_labels.iter().filter(|&&group| group == c).count();
            let share = if founders >= LIBRARY_SHARE_SETTLED_ROWS {
                opts.library_share_of_best
            } else {
                opts.library_share_of_best_brief
            };
            let z_bar = if founders >= super::gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z as usize
            {
                opts.library_cohort_z_settled
            } else {
                opts.library_cohort_z
            };
            let (_, stands_out, fits_share) = library_name_holds(
                voice,
                winner,
                cosine(voice, &library[winner].1),
                library,
                &person,
                cohort,
                &founded_best_fit,
                share,
                z_bar,
                opts,
            );
            stays[c] = stands_out && fits_share;
            kept_by_library[c] = stays[c];
        }
    }
    let mut kept = vec![None; cluster_count];
    cluster_count = 0;
    for (c, stays) in stays.iter().enumerate() {
        if *stays {
            kept[c] = Some(cluster_count);
            cluster_count += 1;
        }
    }
    let (founder_set, founder_labels): (Vec<usize>, Vec<usize>) = founder_set
        .iter()
        .zip(&founder_labels)
        .filter_map(|(&k, &c)| kept[c].map(|c| (k, c)))
        .unzip();
    let mut kept_for_library = vec![false; cluster_count];
    for (old, new) in kept.iter().enumerate() {
        if let Some(new) = new {
            kept_for_library[*new] = kept_by_library[old];
        }
    }
    let kept_for_library = |c: usize| kept_for_library.get(c).copied().unwrap_or(false);
    let mut dissolved_after_naming: std::collections::BTreeSet<usize> =
        std::collections::BTreeSet::new();
    // The group each dissolved row came from, so its refusals still reach the row.
    let mut dissolved_from: Vec<Option<usize>> = vec![None; rows.len()];

    // Cluster centroids, weighted by voiced audio: a cluster's identity should
    // be dominated by the audio that carries the most of it, not by however
    // many rows happened to land in it.
    let mut centroids: Vec<Vec<f32>> = vec![Vec::new(); cluster_count];
    let mut weights: Vec<f32> = vec![0.0; cluster_count];
    for (slot, &k) in founder_set.iter().enumerate() {
        let c = founder_labels[slot];
        let w = observed[k].voiced as f32;
        if centroids[c].is_empty() {
            centroids[c] = observed[k].embedding.iter().map(|x| x * w).collect();
        } else {
            for (acc, x) in centroids[c].iter_mut().zip(observed[k].embedding.iter()) {
                *acc += x * w;
            }
        }
        weights[c] += w;
        verdicts[observed[k].index].cluster = Some(c);
        verdicts[observed[k].index].reason = Reason::Founded;
    }
    for c in centroids.iter_mut() {
        normalise(c);
    }
    let mut centroid_stats: Vec<(f32, f32)> = centroids
        .iter()
        .map(|c| {
            if c.is_empty() {
                (0.0, 1.0)
            } else {
                cohort_stats(c, cohort, COHORT_TOP_N)
            }
        })
        .collect();

    // A row the reader corrected is the most reliable label in the meeting.
    // Fold it into the cluster it matches so the correction improves every
    // other row's answer, without ever changing the corrected row itself.
    for (k, o) in observed.iter().enumerate() {
        work.spend(0)?;
        if rows[o.index].locked_speaker.is_none() {
            continue;
        }
        if let Some((c, _)) = best_two_z(&centroids, &centroid_stats, &o.embedding, stats[k]).0 {
            work.spend(rows.len())?;
            if row_can_join_cluster(rows, o.index, c, &verdicts, &corroborated) {
                verdicts[o.index].cluster = Some(c);
            }
        }
    }

    // ---- 3b. stage 2: recognise the short rows against those centroids -----
    //
    // A centroid is averaged over every row its cluster holds, so it is a far
    // better estimate than any single short row — which is why a row too short
    // to FOUND a speaker can still reliably be RECOGNISED as one.
    // An observed strong match refused by cannot-link is different from no
    // observation. Carry its candidate identity until library naming settles,
    // so the saved planner cannot reinstate that same refused profile.
    let mut membership_refusals: Vec<std::collections::BTreeSet<usize>> =
        vec![Default::default(); rows.len()];
    let mut refused_profiles: Vec<std::collections::BTreeSet<String>> =
        vec![Default::default(); rows.len()];
    let mut residual: Vec<usize> = Vec::new();
    // Each heard row's best group, when it was not placed there: the neighbour fill may use
    // it to name a row whose voice and context agree ([`HeardFill::MarginOnly`]).
    let mut best_match: Vec<Option<usize>> = vec![None; rows.len()];
    // The enrolled person each founded cluster decisively is, if any. A short
    // row that is decisively somebody else is not recognised into it.
    let cluster_voice: Vec<Option<usize>> = centroids
        .iter()
        .map(|centroid| {
            (opts.library_separates && !library.is_empty() && !centroid.is_empty())
                .then(|| decisive_profile(centroid, library, opts))
                .flatten()
                .map(|p| person[p])
        })
        .collect();
    for (k, o) in observed.iter().enumerate() {
        work.spend(0)?;
        if verdicts[o.index].reason == Reason::Locked || founder_set.contains(&k) {
            continue;
        }
        let (best, runner) = best_two_z(&centroids, &centroid_stats, &o.embedding, stats[k]);
        let Some((c, score)) = best else {
            residual.push(k);
            continue;
        };
        let margin = score - runner.map_or(f32::NEG_INFINITY, |(_, s)| s);
        work.spend(rows.len())?;
        let another_person =
            matches!((observed_voice[k], cluster_voice[c]), (Some(x), Some(y)) if x != y);
        if score >= opts.assign_z
            && margin >= opts.assign_z_margin
            && !another_person
            && row_can_join_cluster(rows, o.index, c, &verdicts, &corroborated)
        {
            verdicts[o.index].cluster = Some(c);
            verdicts[o.index].score = score;
            verdicts[o.index].reason = Reason::Recognised;
        } else {
            if score >= opts.assign_z && margin >= opts.assign_z_margin {
                membership_refusals[o.index].insert(c);
            }
            if !another_person {
                best_match[o.index] = Some(c);
            }
            verdicts[o.index].score = score;
            residual.push(k);
        }
    }

    // ---- 3c. stage 3: let unexplained rows corroborate each other ----------
    //
    // A participant who ONLY ever speaks briefly matches no established
    // centroid, because none of them is theirs. Refusing there loses them
    // entirely — the LUM-0193 / LUM-0276 case. Admitting them one row at a time
    // invents a speaker per row, which is the defect this rewrite is fixing.
    //
    // Corroboration is the way between: cluster what is left among itself, and
    // let a group become a person only when **at least two** rows agree. One
    // unexplained row is noise; two that resemble each other are somebody the
    // meeting has not met yet. Offline this is honest in a way the online path
    // could never manage — every sighting is already in hand, so a first
    // sighting can be judged against its own later ones.
    //
    // A row heard as two voices at once takes no part (see stage 1). Two such rows of the
    // same pair of people agree with each other, and the rows of a founded group dissolved
    // there would gather again here around any one-voice line they resemble: on one AMI cut a
    // dissolved group of eleven such rows came back this way and took three short lines of
    // another person with it.
    let first_corroborated = cluster_count;
    let corroborating: Vec<usize> = residual
        .iter()
        .copied()
        .filter(|&k| !two_voices(k))
        .collect();
    if corroborating.len() >= 2 {
        let residual_sim: Vec<Vec<f32>> = corroborating
            .iter()
            .map(|&a| corroborating.iter().map(|&b| sim[a][b]).collect())
            .collect();
        let labels = average_linkage_matrix_cancellable(
            &residual_sim,
            opts.corroborate_z,
            |i, j| cannot_link(corroborating[i], corroborating[j]),
            &mut work,
        )?;
        let groups = labels.iter().copied().max().map_or(0, |m| m + 1);
        for g in 0..groups {
            work.spend(0)?;
            let members: Vec<usize> = (0..corroborating.len())
                .filter(|&slot| labels[slot] == g)
                .map(|slot| corroborating[slot])
                .collect();
            if members.len() < opts.min_rows_to_corroborate {
                continue;
            }
            let c = cluster_count;
            cluster_count += 1;
            let mut centroid: Vec<f32> = vec![0.0; observed[members[0]].embedding.len()];
            let mut w_total = 0.0f32;
            for &k in &members {
                let w = observed[k].voiced as f32;
                for (acc, x) in centroid.iter_mut().zip(observed[k].embedding.iter()) {
                    *acc += x * w;
                }
                w_total += w;
            }
            normalise(&mut centroid);
            centroid_stats.push(cohort_stats(&centroid, cohort, COHORT_TOP_N));
            centroids.push(centroid);
            weights.push(w_total);
            for &k in &members {
                verdicts[observed[k].index].cluster = Some(c);
                verdicts[observed[k].index].reason = Reason::Corroborated;
            }
        }
    }
    let _ = &weights;

    // Corroboration links leftover rows to each other, row by row, so a short row whose own
    // voice is noisy can miss its person's group even when that group's centroid, averaged
    // over several rows, is clearly its best match. On one rendering of the speaker
    // harness's dominant 24k VoIP meeting a 600 ms reply by a brief speaker cleared
    // corroboration; on another it missed by a little and stayed unnamed, though its z
    // against that speaker's group was 0.88 and it beat every other group by 1.20 (LUM-0313).
    //
    // So a row still unexplained here may join a corroborated group that is its best match
    // at the corroboration bar and beats every other group, founded or corroborated, by the
    // recognition margin. Only corroborated groups qualify: a founded group has already
    // refused this row at the recognition bar, and the corroboration bar is not meant to
    // choose between two established speakers. A row whose voice the library decisively
    // names joins only a group the library names as the same person; otherwise it is left
    // for the library to vouch for below, or to stay unnamed.
    if opts.join_leftover_groups {
        for &k in &residual {
            work.spend(0)?;
            let index = observed[k].index;
            if verdicts[index].cluster.is_some() {
                continue;
            }
            let (best, runner) = best_two_z(
                &centroids,
                &centroid_stats,
                &observed[k].embedding,
                stats[k],
            );
            let Some((c, score)) = best else {
                continue;
            };
            let margin = score - runner.map_or(f32::NEG_INFINITY, |(_, s)| s);
            // Written as what qualifies, so a score that is not a number never does.
            let qualifies = c >= first_corroborated
                && score >= opts.corroborate_z
                && margin >= opts.assign_z_margin;
            if !qualifies {
                continue;
            }
            if let Some(voice) = observed_voice[k] {
                work.spend(library.len())?;
                if decisive_profile(&centroids[c], library, opts).map(|p| person[p]) != Some(voice)
                {
                    continue;
                }
            }
            work.spend(rows.len())?;
            if row_can_join_cluster(rows, index, c, &verdicts, &corroborated) {
                verdicts[index].cluster = Some(c);
                verdicts[index].score = score;
                verdicts[index].reason = Reason::Corroborated;
            }
        }
    }

    // An embedded row that reached no cluster is AMBIGUOUS, not silent. The
    // initial reason assumes no audio, which is true for rows that never
    // embedded and false for these — and a reason field that lies is how the
    // last investigation lost four days (LUM-0285).
    let centroids_in_use: std::collections::BTreeSet<usize> =
        verdicts.iter().filter_map(|v| v.cluster).collect();

    let cluster_rejects = |c: usize, centroid: &[f32], p: usize, verdicts: &[RowVerdict]| {
        let rejection = positive_rejection_indices[p];
        rejected_by_library(
            centroid,
            rejection_examples[rejection],
            opts.library_similarity,
        ) || observed
            .iter()
            .any(|o| verdicts[o.index].cluster == Some(c) && row_rejected[o.index][rejection])
    };

    // ---- 3d. a single row the enrolled library vouches for ----------------
    //
    // Corroboration needs two rows, and a participant who speaks **once**, for
    // less than the founding floor, has only one. On the `single-turn` fixture
    // that is a reader with a single 1.3 s contribution, and requiring a partner
    // loses them outright — the LUM-0276 case this engine has lost before.
    //
    // An enrolled voice settles it from outside the meeting. A row that matches
    // a known profile decisively is not a lone unexplained observation; it is a
    // person the library already says exists. That is corroboration from a
    // different direction, and it is the only kind available to somebody who
    // speaks once.
    //
    // Without a library there is nothing to vouch, and the row stays unowned —
    // which is the honest answer rather than a phantom minted from one short
    // observation.
    if !library.is_empty() {
        // Only a profile that NO established cluster already covers may be
        // vouched for. Without this the rescue fires on ordinary ambiguous rows
        // in a meeting where every participant is already found, and hands them
        // to whichever profile they resemble least badly — measured on the
        // balanced leg as 76.7% of rows given the wrong name. The rescue exists
        // for somebody the meeting has NOT established, not as a second opinion
        // about somebody it has.
        let mut profile_taken = vec![false; library.len()];
        for (c, centroid) in centroids.iter().enumerate() {
            work.spend(0)?;
            if centroid.is_empty() || !centroids_in_use.contains(&c) {
                continue;
            }
            if let Some((_, p)) = library
                .iter()
                .enumerate()
                .map(|(p, (_, profile))| (cosine(centroid, profile), p))
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(score, p)| {
                    *score >= opts.library_similarity
                        && !cluster_rejects(c, centroid, *p, &verdicts)
                })
            {
                profile_taken[p] = true;
            }
        }
        let mut cluster_for_profile: BTreeMap<usize, usize> = BTreeMap::new();
        for (k, o) in observed.iter().enumerate() {
            work.spend(0)?;
            if verdicts[o.index].cluster.is_some() || verdicts[o.index].reason == Reason::Locked {
                continue;
            }
            let mut scored: Vec<(f32, usize)> = library
                .iter()
                .enumerate()
                .map(|(p, (_, profile))| (cosine(&o.embedding, profile), p))
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            let Some(&(score, winner)) = scored.first() else {
                continue;
            };
            if score < opts.library_similarity
                || profile_taken[winner]
                || row_rejected[o.index][positive_rejection_indices[winner]]
            {
                continue;
            }
            // Same duplicate-profile rule the naming step uses: a runner-up that
            // is itself the winner's voice is not a rival.
            let rival = scored
                .iter()
                .skip(1)
                .find(|&&(_, p)| {
                    cosine(&library[winner].1, &library[p].1) < DUPLICATE_PROFILE_COSINE
                })
                .map_or(-1.0, |&(s, _)| s);
            if score - rival < opts.library_margin {
                continue;
            }
            // One row is the least evidence there is, so it must stand out from the
            // people it is not by the bar a brief group is named at; otherwise a
            // stranger's single line founds a group named after somebody who is not
            // in the meeting (LUM-0300). See [`library_match_z`].
            work.spend(library.len() + cohort.len())?;
            if score < opts.library_cohort_floor
                || library_match_z(&o.embedding, score, winner, library, &person, cohort)
                    .is_some_and(|z| z < opts.library_cohort_z)
            {
                continue;
            }
            if let Some(&c) = cluster_for_profile.get(&winner) {
                work.spend(rows.len())?;
                if !row_can_join_cluster(rows, o.index, c, &verdicts, &corroborated) {
                    membership_refusals[o.index].insert(c);
                    // The library says this row is that person and cannot-link refused them;
                    // its neighbours must not name it after its acoustic best either.
                    best_match[o.index] = None;
                    continue;
                }
            }
            let c = *cluster_for_profile.entry(winner).or_insert_with(|| {
                let c = cluster_count;
                cluster_count += 1;
                let mut centroid = o.embedding.clone();
                normalise(&mut centroid);
                centroid_stats.push(cohort_stats(&centroid, cohort, COHORT_TOP_N));
                centroids.push(centroid);
                weights.push(observed[k].voiced as f32);
                c
            });
            verdicts[o.index].cluster = Some(c);
            verdicts[o.index].score = score;
            verdicts[o.index].reason = Reason::LibraryVouched;
        }
    }

    for o in observed.iter() {
        let v = &mut verdicts[o.index];
        if v.cluster.is_none() && v.reason == Reason::NoVoicedAudio {
            v.reason = Reason::Ambiguous;
        }
    }

    // ---- 4. name the clusters from the enrolled library -------------------
    //
    // Each cluster takes at most one profile, and a profile may name **more
    // than one** cluster. That asymmetry is deliberate and it is what makes
    // over-splitting harmless.
    //
    // Splitting one person across two clusters and merging two people into one
    // are not symmetric mistakes. A merge is unrecoverable — the rows are
    // already labelled with somebody else's name, which is the owner's first
    // reported symptom. A split is recoverable the moment a library exists: both
    // clusters match the same profile, both get the same name, and the reader
    // sees one person. Measured at the 0.35 linkage bar, the two host-led legs
    // produce 8 clusters for 5 readers and still name every row correctly.
    //
    // The first draft reserved each profile for one cluster. On those same legs
    // that turned the extra clusters into unnamed rows — 91.4% correct with
    // 8.6% unnamed, where allowing reuse reaches 100%.
    let mut cluster_name_conflicts: BTreeMap<usize, std::collections::BTreeSet<String>> =
        BTreeMap::new();
    // Groups the library naming step refused as somebody else (LUM-0300) — for fitting a person
    // far worse than that person's own group does, or no more clearly than people they are not (see
    // [`LIBRARY_VETO_Z`]) — with every enrolment of that person. Recorded as a rejection on their
    // rows so a later saved-meeting pass cannot hand the same stored speaker back to them. A
    // brief group refused by the brief share is recorded too, deliberately: the enrolled person's
    // own short fragments measured at 0.43 or more of the best fit, so a group below 0.4 is
    // somebody else.
    let mut refused_names: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    if !library.is_empty() && cluster_count > 0 {
        // How well the best group in this meeting fits each enrolled PERSON (every enrolment
        // of one voice counts as one, see `duplicate_profile_groups`), among the groups that fit
        // that person better than anyone else: a group that is somebody else enrolled must not
        // raise the bar for the person it merely resembles.
        let mut best_fit = vec![f32::NEG_INFINITY; library.len()];
        for centroid in centroids.iter().filter(|centroid| !centroid.is_empty()) {
            if let Some((p, score)) = library
                .iter()
                .enumerate()
                .map(|(p, (_, profile))| (p, cosine(centroid, profile)))
                .max_by(|a, b| a.1.total_cmp(&b.1))
            {
                best_fit[person[p]] = best_fit[person[p]].max(score);
            }
        }
        let mut cluster_named: BTreeMap<usize, (String, f32)> = BTreeMap::new();
        // Groups refused only for not standing out, with the name they fit (see above).
        let mut contested: BTreeMap<usize, String> = BTreeMap::new();
        for (c, centroid) in centroids.iter().enumerate() {
            work.spend(0)?;
            if centroid.is_empty() {
                continue;
            }
            // Similar enough, and clear of the runner-up *person* by the library margin
            // ([`decisive_profile`]). Two enrolments of one voice sit close to each other,
            // so a runner-up that is the winner's own voice is not a rival: two profiles of
            // one voice (cosine 0.972) once made both unnameable, and a speaker with 472.9 s
            // of speech had to be named by hand.
            let Some(winner) = decisive_profile(centroid, library, opts) else {
                continue;
            };
            let score = cosine(centroid, &library[winner].1);
            if cluster_rejects(c, centroid, winner, &verdicts) {
                continue;
            }
            // Another group in this meeting is this person far more clearly: this
            // one only sounds like them (LUM-0300). See [`MIN_LIBRARY_SHARE_OF_BEST`].
            work.spend(verdicts.len())?;
            let heard = verdicts.iter().filter(|v| v.cluster == Some(c)).count();
            let share = if heard >= LIBRARY_SHARE_SETTLED_ROWS {
                opts.library_share_of_best
            } else {
                opts.library_share_of_best_brief
            };
            // And a group that fits this person no better than it fits people it is
            // not only resembles them, whether or not they are in the meeting
            // (LUM-0300). See [`library_match_z`].
            work.spend(library.len() + cohort.len())?;
            let bar = if heard >= super::gates::MIN_OBSERVATIONS_FOR_RELAXED_COHORT_Z as usize {
                opts.library_cohort_z_settled
            } else {
                opts.library_cohort_z
            };
            let (z, stands_out, fits_share) = library_name_holds(
                centroid, winner, score, library, &person, cohort, &best_fit, share, bar, opts,
            );
            if !fits_share || !stands_out {
                // Kept on the rows as a refusal — a veto a later re-derivation of the saved
                // meeting respects — only when the name is refuted: another group is this
                // person, or this voice is plainly somebody else. A match that merely fell
                // short of the bar is not evidence against the person. See [`LIBRARY_VETO_Z`].
                // The engine calls one observation confidently different only far lower
                // (`gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT_SINGLE_OBS`), so a one-line group
                // under the floor is refused its name but not held against the person.
                let refuted = !fits_share
                    || (heard >= 2 && score < opts.library_cohort_floor)
                    || z.is_some_and(|z| z < LIBRARY_VETO_Z);
                if refuted {
                    let enrolments = library
                        .iter()
                        .enumerate()
                        .filter(|&(q, _)| person[q] == person[winner])
                        .map(|(_, (id, _))| id.clone())
                        .collect();
                    refused_names.insert(c, enrolments);
                }
                // Refused only for not standing out, the group still claims the name for
                // the overlap rule below: two groups heard at the same moment that both fit
                // this person lose the name together, and refusing the weaker one must not
                // hand the name to the stronger (LUM-0300 review).
                if fits_share {
                    contested.insert(c, library[winner].0.clone());
                }
                continue;
            }
            cluster_named.insert(c, (library[winner].0.clone(), score));
        }
        for (index, clusters) in membership_refusals.iter().enumerate() {
            work.spend(clusters.len())?;
            for cluster in clusters {
                if let Some((profile, _)) = cluster_named.get(cluster) {
                    refused_profiles[index].insert(profile.clone());
                }
            }
        }
        // Line time each group holds, and how well each claiming group fits the person it
        // claims, for the overlap rule's size test below (LUM-0319).
        let mut held_ms: BTreeMap<usize, i64> = BTreeMap::new();
        for (v, row) in verdicts.iter().zip(rows) {
            if let Some(c) = v.cluster {
                *held_ms.entry(c).or_default() += (row.end_ms - row.start_ms).max(0);
            }
        }
        let mut claimed_fit: BTreeMap<usize, f32> = BTreeMap::new();
        let claims = cluster_named
            .iter()
            .map(|(c, (profile, _))| (*c, profile))
            .chain(contested.iter().map(|(c, profile)| (*c, profile)));
        for (c, profile) in claims {
            work.spend(library.len())?;
            let fit = library
                .iter()
                .filter(|(id, _)| id == profile)
                .map(|(_, v)| cosine(&centroids[c], v))
                .fold(f32::NEG_INFINITY, f32::max);
            claimed_fit.insert(c, fit);
        }
        let claim = |c: usize| NameClaim {
            kept_for_library: kept_for_library(c),
            named: cluster_named.contains_key(&c),
            held_ms: held_ms.get(&c).copied().unwrap_or(0) as f64,
            fit: claimed_fit.get(&c).copied().unwrap_or(f32::NEG_INFINITY),
        };
        // Naming is another identity join. Independently cannot-linked
        // automatic clusters cannot both regain one identity through the
        // library. Neither has priority merely because it was visited first.
        // Collect all conflicts before removing names so reversal is symmetric;
        // nonoverlapping over-splits may still reuse a profile.
        for (i, a) in verdicts.iter().enumerate() {
            work.spend(rows.len())?;
            if a.reason == Reason::Locked {
                continue;
            }
            let Some(c) = a.cluster else {
                continue;
            };
            let Some(profile) = cluster_named
                .get(&c)
                .map(|(profile, _)| profile)
                .or_else(|| contested.get(&c))
            else {
                continue;
            };
            for (j, b) in verdicts.iter().enumerate().skip(i + 1) {
                if b.reason == Reason::Locked || !rows_overlap(&rows[i], &rows[j]) {
                    continue;
                }
                let Some(other) = b.cluster.filter(|&other| other != c) else {
                    continue;
                };
                if cluster_named
                    .get(&other)
                    .map(|(name, _)| name)
                    .or_else(|| contested.get(&other))
                    .is_some_and(|name| name == profile)
                {
                    // A group kept only because the library approved its crosstalk founders
                    // overlaps the person it resembles by nature, so it is no evidence that the
                    // person's own group is somebody else: it gives the name up alone (LUM-0315).
                    // On the library bench 20 of 30 such groups (everyone enrolled) clashed this
                    // way with the enrolled person's own group, of 100-390 s, and both lost it.
                    //
                    // Between groups of the same standing, a named one that holds at least
                    // [`OVERLAP_DOMINANCE`] times the other's line time and fits the person at
                    // least as well keeps the name (LUM-0319): the other is usually a fragment
                    // of the person's own speech, crosstalk or a stray line. Two groups of
                    // similar size still both lose it. A group that only contests the name
                    // never keeps it, so its lines keep the refusal as before.
                    let (c_loses, other_loses) =
                        overlap_losers(claim(c), claim(other), opts.overlap_dominance);
                    if c_loses {
                        cluster_name_conflicts
                            .entry(c)
                            .or_default()
                            .insert(profile.clone());
                    }
                    if other_loses {
                        cluster_name_conflicts
                            .entry(other)
                            .or_default()
                            .insert(profile.clone());
                    }
                }
            }
        }
        cluster_named.retain(|c, _| !cluster_name_conflicts.contains_key(c));
        for v in verdicts.iter_mut() {
            if v.reason == Reason::Locked {
                continue;
            }
            if let Some(c) = v.cluster {
                if let Some((name, score)) = cluster_named.get(&c) {
                    v.speaker = Some(name.clone());
                    v.score = *score;
                }
            }
        }
        // A group kept only because the library approved it, that ends without the name, is
        // crosstalk after all and is dissolved (LUM-0315); kept, it showed as an extra anonymous
        // speaker. Its rows stay unowned and read "Unknown speaker" at Stop (at the default fill
        // rule the neighbour fill below does not place them), and they keep the group's refusals,
        // so a later saved-meeting pass cannot hand them the person the group gave up or was
        // refused as. A group holding a row a reader decided is left alone.
        dissolved_after_naming = (0..cluster_count)
            .filter(|&c| kept_for_library(c) && !cluster_named.contains_key(&c))
            .filter(|&c| {
                !verdicts
                    .iter()
                    .any(|v| v.cluster == Some(c) && v.reason == Reason::Locked)
            })
            .collect();
        for (v, from) in verdicts.iter_mut().zip(dissolved_from.iter_mut()) {
            if v.reason != Reason::Locked
                && v.cluster
                    .is_some_and(|c| dissolved_after_naming.contains(&c))
            {
                *from = v.cluster.take();
                v.speaker = None;
                v.reason = Reason::Ambiguous;
            }
        }
    }

    // ---- 5. let an unowned row take an owner both its neighbours agree on --
    //
    // This is "borrow from the neighbour", which is the move that produced the
    // wrong rows this ticket is about — so the difference matters.
    //
    // The live path borrows because it has nothing else: it sits at the end of
    // what it has heard, the only evidence near an unowned row is the row
    // before it, and it takes that. It cannot consult the row *after*, because
    // that row has not happened yet.
    //
    // Here both sides exist. So the rule is not "take the previous owner", it
    // is **"take the owner only when the rows on both sides agree"**. Two
    // agreeing neighbours mean no hand-off happened across this row; a
    // disagreement means one did, and precisely then the row keeps no name,
    // because that is the case where guessing produces the reported symptom.
    //
    // It runs AFTER naming, and it compares the **resolved owner** — the
    // library name where there is one, the cluster otherwise. Comparing cluster
    // ids was the first attempt and it barely fired: the 0.50 linkage bar
    // deliberately over-splits, so two rows of one person routinely hold
    // different cluster ids and every comparison read as a disagreement. On
    // real Speechmatics rows that version filled 2 rows out of 51 unowned.
    //
    // Bounded by [`NEIGHBOUR_FILL_GAP_MS`] on each side: past a couple of
    // seconds of silence the neighbours stop describing this row's moment.
    // A row at the very start or end of a meeting has only one side, and one
    // side is not agreement, so it keeps no name.
    //
    // Which rows it may name ([`Opts::heard_fill`], LUM-0310). A row that carried no voice
    // to judge has only context, and on the replay legs (AMI on three services, the
    // LibriSpeech shapes, the held-out look-alikes) every such fill showed the right name.
    // A row the voice check HEARD but could not place is different: its audio is evidence,
    // usually that it is nobody known yet — a new person's first words between two of the
    // current speaker's lines, scoring under the recognition bar against everyone. Judged by
    // the name a reader saw, filling those showed a wrong name 6 times on the replay legs (two
    // newcomer moments, repeated across shapes built from the same recordings) and a right one
    // once, and 20 of 20 times on 16 meetings composed from the public LibriSpeech clips. So a
    // heard row is filled only when its voice cleared the bar AND its best match is the group
    // the agreeing neighbours share (`MarginOnly`): voice and context point at one person, and
    // only the runner-up margin held it back. That kept every leg's final accuracy and made no
    // leg's name changes more frequent (one more wrong first name on AMI Speechmatics), and on
    // the composed meetings cut wrong first names from 23 to 3 and name changes from 21 to 3;
    // the cost there is three more lines that stay unnamed (3 → 6).
    {
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|i| (rows[*i].start_ms, rows[*i].end_ms));
        // Resolved owners read from a snapshot, so a filled row can never
        // become the evidence for the next fill. Otherwise one guess
        // propagates down the transcript — the compounding failure in
        // miniature.
        let settled: Vec<Option<(Option<String>, usize)>> = verdicts
            .iter()
            .map(|v| v.cluster.map(|c| (v.speaker.clone(), c)))
            .collect();
        for (position, &index) in order.iter().enumerate() {
            work.spend(0)?;
            if verdicts[index].reason == Reason::Locked || settled[index].is_some() {
                continue;
            }
            let before = order[..position].iter().rev().find_map(|&i| {
                settled[i]
                    .clone()
                    .map(|o| (o, rows[index].start_ms - rows[i].end_ms))
            });
            let after = order[position + 1..].iter().find_map(|&i| {
                settled[i]
                    .clone()
                    .map(|o| (o, rows[i].start_ms - rows[index].end_ms))
            });
            let (Some((before_owner, before_gap)), Some((after_owner, after_gap))) =
                (before, after)
            else {
                continue;
            };
            if verdicts[index].reason != Reason::NoVoicedAudio
                && !heard_row_may_fill(
                    opts,
                    verdicts[index].score,
                    best_match[index] == Some(before_owner.1),
                )
            {
                continue;
            }
            // Two named rows agree when the NAME matches, whatever cluster each
            // came from. Two unnamed rows can only agree by cluster.
            let agree = match (&before_owner.0, &after_owner.0) {
                (Some(a), Some(b)) => a == b,
                (None, None) => before_owner.1 == after_owner.1,
                _ => false,
            };
            // Rejections are computed only for rows with a voice sample, so this matters only
            // when heard rows may be filled ([`Opts::heard_fill`] other than `Never`).
            let rejected_owner = before_owner.0.as_ref().is_some_and(|id| {
                rejection_ids
                    .binary_search(&id.as_str())
                    .ok()
                    .is_some_and(|rejection| row_rejected[index][rejection])
            });
            work.spend(rows.len().saturating_mul(3))?;
            let compatible_name = before_owner.0.as_ref().is_none_or(|owner| {
                row_can_join_members(rows, index, &verdicts, &corroborated, |v| {
                    v.speaker.as_ref() == Some(owner)
                })
            });
            if !agree
                || rejected_owner
                || before_gap < 0
                || after_gap < 0
                || !row_can_join_cluster(rows, index, before_owner.1, &verdicts, &corroborated)
                || !row_can_join_cluster(rows, index, after_owner.1, &verdicts, &corroborated)
                || !compatible_name
                || before_gap > opts.neighbour_fill_gap_ms
                || after_gap > opts.neighbour_fill_gap_ms
            {
                continue;
            }
            verdicts[index].cluster = Some(before_owner.1);
            verdicts[index].speaker = before_owner.0;
            verdicts[index].reason = Reason::Enclosed;
        }
    }

    // Persist negative authority alongside the decision. Anonymous clusters
    // must not regain a rejected profile through the planner's overlap votes.
    let mut cluster_rejected = vec![vec![false; rejection_ids.len()]; cluster_count];
    for (c, centroid) in centroids.iter().enumerate() {
        work.spend(0)?;
        for (p, negatives) in rejection_examples.iter().enumerate() {
            cluster_rejected[c][p] =
                rejected_by_library(centroid, negatives, opts.library_similarity);
        }
    }
    for (index, v) in verdicts.iter().enumerate() {
        if v.reason == Reason::Locked {
            continue;
        }
        if let Some(c) = v.cluster {
            for (p, rejected) in row_rejected[index].iter().enumerate() {
                cluster_rejected[c][p] |= rejected;
            }
        }
    }
    for (index, v) in verdicts.iter_mut().enumerate() {
        work.spend(0)?;
        if v.reason == Reason::Locked {
            continue;
        }
        v.refused_clusters = membership_refusals[index].iter().copied().collect();
        // A row of a group dissolved after naming answers for that group's refusals too.
        let group = v.cluster.or(dissolved_from[index]);
        v.rejected_profile_ids = rejection_ids
            .iter()
            .enumerate()
            .filter(|(p, _)| {
                row_rejected[index][*p] || group.is_some_and(|c| cluster_rejected[c][*p])
            })
            .map(|(_, id)| (*id).to_string())
            .collect();
        v.rejected_profile_ids
            .extend(refused_profiles[index].iter().cloned());
        if let Some(conflicts) = group.and_then(|c| cluster_name_conflicts.get(&c)) {
            v.rejected_profile_ids.extend(conflicts.iter().cloned());
        }
        if let Some(profiles) = group.and_then(|c| refused_names.get(&c)) {
            v.rejected_profile_ids.extend(profiles.iter().cloned());
        }
        v.rejected_profile_ids.sort();
        v.rejected_profile_ids.dedup();
    }

    // A person's small leftover groups join them (LUM-0324); the groups they leave close up below.
    if opts.join_small_groups {
        let emptied = small_groups::join_small_groups(
            rows,
            observed,
            &mut verdicts,
            reader_rows,
            &corroborated,
            &mut work,
        )?;
        dissolved_after_naming.extend(emptied);
    }

    // Groups dissolved after naming leave no gap in the group numbers, as at founding.
    if !dissolved_after_naming.is_empty() {
        let mut renumber = vec![None; cluster_count];
        let mut next = 0;
        for (c, slot) in renumber.iter_mut().enumerate() {
            if !dissolved_after_naming.contains(&c) {
                *slot = Some(next);
                next += 1;
            }
        }
        let renumbered = |c: usize| renumber.get(c).copied().flatten();
        for v in verdicts.iter_mut() {
            v.cluster = v.cluster.and_then(renumbered);
            v.refused_clusters = v
                .refused_clusters
                .iter()
                .filter_map(|&c| renumbered(c))
                .collect();
        }
    }

    if cancelled() {
        return Err("cancelled".into());
    }
    Ok(verdicts)
}

/// One group's claim on an enrolled name in the overlap rule.
#[derive(Clone, Copy, Debug)]
struct NameClaim {
    /// Kept only because the library approved its crosstalk founders (LUM-0315).
    kept_for_library: bool,
    /// Named by the naming step, not only contesting the name.
    named: bool,
    /// Line time the group holds.
    held_ms: f64,
    /// How well the group fits the person it claims.
    fit: f32,
}

/// Whether each of two groups heard at the same moment, both claiming one enrolled name, loses
/// it. A group kept only for the library gives the name up alone against an ordinary group
/// (LUM-0315). Between groups of the same standing, a named group holding at least `dominance`
/// times the other's line time and fitting the person at least as well keeps it (LUM-0319);
/// otherwise both lose it, as the overlap rule always did (LUM-0300).
fn overlap_losers(a: NameClaim, b: NameClaim, dominance: Option<f32>) -> (bool, bool) {
    if a.kept_for_library != b.kept_for_library {
        return (a.kept_for_library, b.kept_for_library);
    }
    let outweighs = |x: NameClaim, y: NameClaim| {
        x.named
            && x.fit >= y.fit
            && dominance.is_some_and(|ratio| x.held_ms >= f64::from(ratio) * y.held_ms)
    };
    if outweighs(a, b) {
        (false, true)
    } else if outweighs(b, a) {
        (true, false)
    } else {
        (true, true)
    }
}

fn rows_overlap(a: &AttributionRow, b: &AttributionRow) -> bool {
    a.start_ms < b.end_ms && b.start_ms < a.end_ms
}

/// Every later membership join must retain linkage's cannot-link: half-open
/// row overlap, plus any independently corroborated local speaker change.
/// Read current verdicts so earlier short/rescued/filled rows count too.
fn row_can_join_members(
    rows: &[AttributionRow],
    index: usize,
    verdicts: &[RowVerdict],
    separations: &local_separation::CorroboratedSeparations,
    is_member: impl Fn(&RowVerdict) -> bool,
) -> bool {
    verdicts.iter().enumerate().all(|(other, verdict)| {
        other == index
            || !is_member(verdict)
            || !(rows_overlap(&rows[index], &rows[other]) || separations.conflicts(index, other))
    })
}

/// Whether the neighbour fill may name a row whose voice was heard but not placed
/// ([`Opts::heard_fill`], LUM-0310): `score` is its best cohort z against the groups, and
/// `neighbours_are_best` whether the group the agreeing neighbours share is its best match.
/// A best match is recorded only when the library does not say the row is someone else,
/// and the fill checks cannot-link for the neighbours' group itself, so a refused group
/// never passes here.
fn heard_row_may_fill(opts: Opts, score: f32, neighbours_are_best: bool) -> bool {
    match opts.heard_fill {
        HeardFill::Any => true,
        HeardFill::MarginOnly => score >= opts.assign_z && neighbours_are_best,
        HeardFill::Never => false,
    }
}

fn row_can_join_cluster(
    rows: &[AttributionRow],
    index: usize,
    cluster: usize,
    verdicts: &[RowVerdict],
    separations: &local_separation::CorroboratedSeparations,
) -> bool {
    row_can_join_members(rows, index, verdicts, separations, |v| {
        v.cluster == Some(cluster)
    })
}

/// The enrolled profile an embedding decisively matches, by the first of the
/// naming step's tests for a cluster: similar enough on its own, and clear of
/// the runner-up by the library margin (a runner-up that is the winner's own
/// voice is not a rival).
///
/// Two observations that decisively match DIFFERENT enrolled people are two
/// people, however alike they sound to each other. Two synthetic voices on the
/// held-out fixture score as one speaker at the founding bar when cut into
/// ~1.4 s vendor rows, and the library, which names both correctly on their
/// own, was only consulted after they had been merged.
fn decisive_profile(embedding: &[f32], library: &[LibraryProfile], opts: Opts) -> Option<usize> {
    let mut scored: Vec<(f32, usize)> = library
        .iter()
        .enumerate()
        .map(|(p, (_, profile))| (cosine(embedding, profile), p))
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let &(score, winner) = scored.first()?;
    if score < opts.library_similarity {
        return None;
    }
    let rival = scored
        .iter()
        .skip(1)
        .find(|&&(_, p)| cosine(&library[winner].1, &library[p].1) < DUPLICATE_PROFILE_COSINE)
        .map_or(-1.0, |&(s, _)| s);
    (score - rival >= opts.library_margin).then_some(winner)
}

/// Whether a group whose voice decisively matches `winner` at raw cosine `score` earns the name
/// (LUM-0300): it must stand out from the people it is not — the raw floor and the cohort z at
/// `z_bar` ([`library_match_z`]) — and fit at least `share` of `best_fit`, the best fit any
/// group of the meeting has for the same person. Returns the z and both verdicts. The naming
/// step and the two-voice rule ([`Opts::two_voice_bar`]) share it: the rule keeps a group only
/// when this test passes on what is known when groups are founded; a later step can still
/// leave that group unnamed, and it is then dissolved after naming (LUM-0315).
#[allow(clippy::too_many_arguments)]
fn library_name_holds(
    centroid: &[f32],
    winner: usize,
    score: f32,
    library: &[LibraryProfile],
    person: &[usize],
    cohort: &[&[f32]],
    best_fit: &[f32],
    share: f32,
    z_bar: f32,
    opts: Opts,
) -> (Option<f32>, bool, bool) {
    let z = library_match_z(centroid, score, winner, library, person, cohort);
    let stands_out = score >= opts.library_cohort_floor && z.is_none_or(|z| z >= z_bar);
    (z, stands_out, score >= share * best_fit[person[winner]])
}

/// How far a library match stands above what the same voice scores against
/// people it is not, in standard deviations: the cohort z the voice-library
/// matcher already names by ([`super::gates::cohort_normalised_match`]).
///
/// The raw floor ([`MIN_LIBRARY_SIMILARITY`]), the runner-up margin and the
/// share of the best fit ([`MIN_LIBRARY_SHARE_OF_BEST`]) all compare a match with
/// the rest of the library or the meeting. None of them can refuse a stranger
/// when the enrolled person is not in the meeting and no other profile
/// competes: the stranger's group is then the profile's best fit with no rival,
/// and only 0.25 of raw cosine stood in the way (LUM-0300). Most enrolled
/// people are absent from any given meeting.
///
/// The impostors are every other enrolled person, padded with the reference
/// voices that ship with the app when the library is too small to estimate a
/// noise floor from, minus any reference that resembles the matched profile —
/// the cohort the library matcher builds. A voice that resembles many people
/// scores high against all of them, so a middling match to one profile does not
/// stand out, while the enrolled person's own voice does.
///
/// Like the matcher, a raw cosine under [`Opts::library_cohort_floor`] is refused
/// whatever its z: a tight cohort can make a meaningless cosine look like a large z.
///
/// `None` when no cohort can be formed — fewer than
/// [`super::gates::MIN_COHORT_FOR_NORMALISED_MATCH`] other people and no reference
/// set for the embedding model in use. That does not happen in production, where
/// the reference set is built for the shipped model; the other checks would then
/// decide alone (the matcher itself falls back to a fixed cosine floor).
fn library_match_z(
    embedding: &[f32],
    score: f32,
    winner: usize,
    library: &[LibraryProfile],
    person: &[usize],
    references: &[&[f32]],
) -> Option<f32> {
    let mut impostors: Vec<f32> = library
        .iter()
        .enumerate()
        .filter(|&(q, _)| person[q] != person[winner])
        .map(|(_, (_, profile))| cosine(embedding, profile))
        .collect();
    if impostors.len() < super::gates::MIN_COHORT_FOR_NORMALISED_MATCH {
        let own = &library[winner].1;
        impostors.extend(
            references
                .iter()
                .filter(|reference| {
                    cosine(own, reference) < super::gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
                })
                .map(|reference| cosine(embedding, reference)),
        );
    }
    super::gates::cohort_z_score(score, &impostors)
}

/// For each library profile, one index shared by every enrolment of the same
/// voice: profiles at or above [`DUPLICATE_PROFILE_COSINE`] to each other,
/// transitively. The naming step already treats such a runner-up as the same
/// person; this lets the library's separations agree with it.
fn duplicate_profile_groups(library: &[LibraryProfile]) -> Vec<usize> {
    fn root(parent: &mut [usize], mut p: usize) -> usize {
        while parent[p] != p {
            parent[p] = parent[parent[p]];
            p = parent[p];
        }
        p
    }
    let mut parent: Vec<usize> = (0..library.len()).collect();
    for a in 0..library.len() {
        for b in a + 1..library.len() {
            if cosine(&library[a].1, &library[b].1) >= DUPLICATE_PROFILE_COSINE {
                let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
                parent[ra.max(rb)] = ra.min(rb);
            }
        }
    }
    (0..library.len()).map(|p| root(&mut parent, p)).collect()
}

/// A cluster and how well it fits, when one fits at all.
type ClusterFit = Option<(usize, f32)>;

/// Best and runner-up cluster for one embedding, scored the way the bars are
/// calibrated — cohort-normalised, not raw cosine. See [`asnorm`].
fn best_two_z(
    centroids: &[Vec<f32>],
    centroid_stats: &[(f32, f32)],
    embedding: &[f32],
    row_stats: (f32, f32),
) -> (ClusterFit, ClusterFit) {
    let mut best: ClusterFit = None;
    let mut runner: ClusterFit = None;
    for (c, centroid) in centroids.iter().enumerate() {
        if centroid.is_empty() {
            continue;
        }
        let z = asnorm(cosine(centroid, embedding), row_stats, centroid_stats[c]);
        match best {
            Some((_, bs)) if z <= bs => {
                if runner.is_none_or(|(_, rs)| z > rs) {
                    runner = Some((c, z));
                }
            }
            _ => {
                runner = best;
                best = Some((c, z));
            }
        }
    }
    (best, runner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(v: Vec<f32>) -> Vec<f32> {
        let mut v = v;
        normalise(&mut v);
        v
    }

    /// Linkage with nothing forbidden, over raw cosines — the shape these
    /// tests are about. Production clusters on normalised scores instead; what
    /// is pinned here is the linkage rule, not the speaker metric.
    fn unconstrained(embeddings: &[Vec<f32>], threshold: f32) -> Vec<usize> {
        let n = embeddings.len();
        let mut sim = vec![vec![0.0f32; n]; n];
        for (i, row) in sim.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = cosine(&embeddings[i], &embeddings[j]);
            }
        }
        average_linkage_matrix(&sim, threshold, |_, _| false)
    }

    #[test]
    fn a_pair_scores_the_same_read_from_either_side_to_the_last_bit() {
        // LUM-0330: the pass scores each pair of voices once and writes it on both sides of
        // its tables. That is only the same pass if the two readings are equal bit for bit.
        let mut state = 0x0330_u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / 16_777_216.0 * 2.0 - 1.0
        };
        for _ in 0..500 {
            let mut a: Vec<f32> = (0..256).map(|_| next()).collect();
            let mut b: Vec<f32> = (0..256).map(|_| next()).collect();
            normalise(&mut a);
            normalise(&mut b);
            let cos = cosine(&a, &b);
            assert_eq!(cos.to_bits(), cosine(&b, &a).to_bits());
            let stats_a = (0.3 * next(), 0.01 + 0.1 * next().abs());
            let stats_b = (0.3 * next(), 0.01 + 0.1 * next().abs());
            assert_eq!(
                asnorm(cos, stats_a, stats_b).to_bits(),
                asnorm(cos, stats_b, stats_a).to_bits()
            );
        }
    }

    #[test]
    fn average_linkage_is_independent_of_input_order() {
        // Three points: two close together, one far away.
        let a = unit(vec![1.0, 0.0, 0.0]);
        let b = unit(vec![0.95, 0.31, 0.0]);
        let c = unit(vec![0.0, 0.0, 1.0]);
        let forward = unconstrained(&[a.clone(), b.clone(), c.clone()], 0.5);
        let backward = unconstrained(&[c.clone(), b.clone(), a.clone()], 0.5);
        // Same partition, whichever order they arrive in.
        assert_eq!(forward[0], forward[1]);
        assert_ne!(forward[0], forward[2]);
        assert_eq!(backward[1], backward[2]);
        assert_ne!(backward[0], backward[1]);
    }

    #[test]
    fn average_linkage_does_not_chain_through_one_ambiguous_point() {
        // The failure single linkage has: A and C are unrelated, B sits between
        // them, and single linkage would merge all three. Average linkage must
        // not, because the A–C distance is counted in the merge.
        // cos(A, bridge) = cos(bridge, C) = 0.707, cos(A, C) = 0.
        //
        // At 0.60 the bridge merges with A. Single linkage would then admit C
        // on the 0.707 it shares with the bridge alone and collapse all three;
        // average linkage weighs the 0.0 that A contributes, giving 0.354, and
        // refuses. Two clusters is the correct answer and one is the bug.
        let a = unit(vec![1.0, 0.0]);
        let bridge = unit(vec![1.0, 1.0]);
        let c = unit(vec![0.0, 1.0]);
        let labels = unconstrained(&[a, bridge, c], 0.60);
        assert_eq!(labels[0], labels[1], "A and the bridge should have merged");
        assert_ne!(
            labels[0], labels[2],
            "average linkage chained A and C through the bridge point"
        );
    }

    #[test]
    fn a_single_cluster_collapses_when_everything_matches() {
        let a = unit(vec![1.0, 0.0, 0.0]);
        let b = unit(vec![0.99, 0.14, 0.0]);
        let labels = unconstrained(&[a, b], 0.5);
        assert_eq!(labels, vec![0, 0]);
    }

    #[test]
    fn empty_input_is_not_a_panic() {
        assert!(unconstrained(&[], 0.5).is_empty());
    }

    #[test]
    fn best_two_z_reports_the_runner_up_not_just_the_winner() {
        let centroids = vec![
            unit(vec![1.0, 0.0, 0.0]),
            unit(vec![0.0, 1.0, 0.0]),
            unit(vec![0.0, 0.0, 1.0]),
        ];
        // Identity cohort statistics: mean 0, spread 1, so the normalised score
        // is the raw cosine and the ORDERING under test is unobscured.
        let stats = vec![(0.0f32, 1.0f32); centroids.len()];
        let probe = unit(vec![0.9, 0.4, 0.1]);
        let (best, runner) = best_two_z(&centroids, &stats, &probe, (0.0, 1.0));
        assert_eq!(best.map(|(c, _)| c), Some(0));
        assert_eq!(runner.map(|(c, _)| c), Some(1));
        assert!(best.unwrap().1 > runner.unwrap().1);
    }

    /// The scale-free property, stated as a test: multiplying every similarity
    /// by a constant — which is what a change of recording condition does to a
    /// raw cosine — must not change which cluster wins.
    #[test]
    fn normalised_scoring_is_unmoved_by_a_shift_in_scale() {
        let a = asnorm(0.90, (0.50, 0.10), (0.50, 0.10));
        let b = asnorm(0.45, (0.25, 0.05), (0.25, 0.05));
        assert!(
            (a - b).abs() < 1e-4,
            "a condition that halves every cosine must leave the z-score alone: {a} vs {b}"
        );
    }

    #[test]
    fn row_samples_returns_exactly_the_rows_own_span() {
        let pcm: Vec<f32> = (0..SAMPLE_RATE).map(|i| (i as f32).sin()).collect();
        assert_eq!(row_samples(&pcm, 100, 600).len(), SAMPLE_RATE / 1000 * 500);
    }

    #[test]
    fn row_samples_clamps_bounds_past_the_end_of_the_recording() {
        // A vendor final can carry an end past the last captured sample when
        // the stream is cut. That must clamp, not panic.
        let pcm = vec![0.1f32; SAMPLE_RATE];
        let got = row_samples(&pcm, 900, 5_000);
        assert_eq!(got.len(), SAMPLE_RATE - ms_to_sample(900));
    }

    #[test]
    fn a_reversed_row_yields_nothing_rather_than_panicking() {
        let pcm = vec![0.1f32; SAMPLE_RATE];
        assert!(row_samples(&pcm, 800, 200).is_empty());
    }

    #[test]
    fn cosine_refuses_to_score_across_a_dimension_change() {
        assert_eq!(cosine(&[1.0, 0.0], &[1.0, 0.0, 0.0]), -1.0);
    }
}

#[cfg(test)]
#[path = "row_attribution/reliability_tests.rs"]
mod reliability_tests;

#[cfg(test)]
#[path = "row_attribution/leftover_tests.rs"]
pub(crate) mod leftover_tests;

#[cfg(test)]
#[path = "row_attribution/two_voice_tests.rs"]
mod two_voice_tests;

#[cfg(test)]
#[path = "row_attribution/saved_safety_tests.rs"]
mod saved_safety_tests;

#[cfg(test)]
#[path = "row_attribution/integration_review_tests.rs"]
mod integration_review_tests;

#[cfg(test)]
#[path = "row_attribution/library_share_tests.rs"]
mod library_share_tests;

#[cfg(test)]
#[path = "row_attribution/library_cohort_tests.rs"]
mod library_cohort_tests;

#[cfg(test)]
#[path = "row_attribution/linkage_tests.rs"]
mod linkage_tests;

#[cfg(test)]
#[path = "row_attribution/founding_floor_tests.rs"]
mod founding_floor_tests;

#[cfg(test)]
#[path = "row_attribution/kept_group_tests.rs"]
mod kept_group_tests;
#[cfg(test)]
#[path = "row_attribution/overlap_dominance_tests.rs"]
mod overlap_dominance_tests;

#[cfg(test)]
#[path = "row_attribution/small_group_tests.rs"]
mod small_group_tests;

#[cfg(test)]
#[path = "row_attribution/long_meeting_tests.rs"]
mod long_meeting_tests;
