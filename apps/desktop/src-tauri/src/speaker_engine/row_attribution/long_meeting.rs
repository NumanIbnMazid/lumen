//! Attribution for a meeting too long for one pass (LUM-0328).
//!
//! The pass scores every pair of rows, so it takes a bounded number of them
//! ([`admit_attribution`]). A longer meeting used to be decided in pieces that never met: the
//! live engine re-clustered its newest rows and left older ones as they were, at Stop too, and
//! the saved pass refused the meeting outright. So past about half an hour nothing looked at
//! the whole meeting, and the rules that tidy speakers at Stop saw only its end.
//!
//! Here the meeting is decided in windows that overlap by half. Each window is an ordinary
//! pass, and a row takes the answer of the window it sits nearest the middle of, so every row
//! is judged with rows on both sides of it. A speaker is carried from one window to the next
//! when most of what a group shares with the window before belonged to that speaker.
//!
//! One more ordinary pass then takes the rows that say most about each speaker found, the
//! tying pass. Speakers whose rows it groups together are one person, heard in distant parts of
//! the meeting or split by a window (a pass leans towards splitting), and the enrolled name it
//! gives a group is that speaker's name everywhere, whatever one window made of it; a name it
//! refuses a group is refused on that speaker's rows.
//!
//! The tying pass sees a sample of each speaker's rows, and what keeps two voices that sound
//! alike apart sits between particular rows, which a sample rarely holds: a change of speaker
//! heard between two neighbours, a row's own refusal of a group. So that evidence is read over
//! every row of the meeting ([`kept_apart`]) and the tying pass is told: between the rows of two
//! speakers kept apart it is handed a change of speaker, as if one had been heard. A group it
//! still makes of two such speakers, each holding enough of the meeting to be a speaker at all
//! (the speaker floor, LUM-0318), is one it could not tell apart ([`decided`]): that group joins
//! nobody and names nobody, and each of its speakers keeps what their own windows said. That
//! can leave one person as two speakers. Two speakers kept apart are never joined, whoever
//! else is ([`join`]): a leftover under the floor that is kept apart from somebody in its group
//! stays as it is, and the others in the group are joined without it.
//!
//! The tying pass is told about a leftover too. A leftover kept apart from a person is either a
//! sliver a window split off them or somebody else who has said little so far, and nothing here
//! can say which. Told, the pass puts later rows that are nearer the leftover with it: a
//! look-alike who said a few lines early keeps their later speech, and a person whose later
//! rows are a little nearer their own sliver stays two speakers (measured on real audio,
//! LUM-0334). Told nothing, it is the other way round, and two people become one.
//!
//! The evidence is used only there. Inside a window the ordinary pass decides, as it does in the
//! live view: two voices that sound alike, with no change of speaker heard between them in that
//! window, are one group in it, and the group is carried on as one of the two speakers. So is a
//! look-alike who says only a line or two beside the other person: the window puts those lines
//! under that person, nothing is then left between two speakers to keep the pair apart, and the
//! tying pass can join the look-alike's later speech to them where one pass would not.
//!
//! Two speakers that sit under different decisions of the reader (a speaker the reader named,
//! a row the reader gave to somebody) are the reader's to join and are never tied. Two
//! stretches of one named speaker are one decision, and are tied like any other two. A speaker
//! sits under the decision that holds most of its line time under a decision, so for a speaker
//! with lines under a name of its own, one line showing another person's name does not count
//! ([`decision_of`]). A speaker nobody named has nothing to outweigh such a line with: two
//! stretches of theirs with a stray line each, under different names, are still kept apart.
//!
//! A meeting one pass admits never comes here, so it is decided exactly as before.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    admit_attribution, attribute_observed_rows_with_reader_rows, covered_ms, rejected_by_library,
    speaker_floor_ms, AttributionRow, LibraryEvidence, Observed, Opts, ReaderRow, Reason,
    RowVerdict, VoiceCounts, ATTRIBUTION_LIMIT, MAX_MEETING_ROWS, MEETING_WINDOW_ROWS,
};

/// Rows of one speaker that stand for them in the tying pass.
const MAX_ANCHORS: usize = 24;

/// The share of the rows standing for a speaker in the tying pass that must sit in another
/// speaker's group before the two are one person, by their length. Rows the tying pass gave no
/// group count against it. Their longest rows are also their cleanest, so a row or two that
/// strays (a line holding two voices, say) should not keep one person apart. The live engine
/// asks the same share of the lines a rename fixed before it calls a group the named speaker's
/// at Stop, and in a live pass that takes earlier lines (LUM-0330) of a speaker's earlier lines
/// before a group is their home, and of what a group's lines show before it is a named
/// speaker's against an unnamed one's earlier lines.
pub(crate) const TIE_SHARE: f64 = 0.8;

/// A window smaller than this decides too little to be worth carrying speakers through.
const MIN_WINDOW_ROWS: usize = 16;

const NONE: usize = usize::MAX;

/// A length (ms of rows) by `(group, speaker)`: how much of what stands for a speaker sits in
/// a group of the tying pass.
type Held = BTreeMap<(usize, usize), i64>;

/// The window to decide `rows` rows in, or `None` when one ordinary pass takes them all (or
/// when no window could: the ordinary pass then reports why). A window smaller than the shipped
/// one is how a test or the replay harness makes a short meeting long: only then does a meeting
/// one pass admits go to windows.
pub(super) fn window_for(rows: usize, library: LibraryEvidence<'_>, opts: Opts) -> Option<usize> {
    let cap = opts.window_rows;
    let made_long = cap < MEETING_WINDOW_ROWS && rows > cap;
    if !made_long && admit_attribution(rows, library).is_ok() {
        return None;
    }
    if rows > MAX_MEETING_ROWS {
        return None;
    }
    let mut window = rows.min(cap);
    while window >= MIN_WINDOW_ROWS && admit_attribution(window, library).is_err() {
        window = window * 3 / 4;
    }
    (window >= MIN_WINDOW_ROWS && window < rows).then_some(window)
}

struct Meeting<'a> {
    rows: &'a [AttributionRow],
    library: LibraryEvidence<'a>,
    opts: Opts,
    observed: &'a [Observed],
    /// Index into `observed` per row; [`NONE`] for a row nothing was heard in.
    observed_at: Vec<usize>,
    separations: &'a [(usize, usize)],
    agreements: &'a [(usize, usize)],
    voices: &'a [VoiceCounts],
    reader_rows: &'a [ReaderRow],
    cancelled: &'a dyn Fn() -> bool,
}

impl Meeting<'_> {
    /// An ordinary pass over `subset` (row indices in time order). Verdicts come back in the
    /// subset's order, with clusters numbered within it. `local` is scratch space, one slot per
    /// row of the meeting, all [`NONE`] on entry and on return. `told` are more pairs of rows to
    /// hand the pass as changes of speaker, beside the ones heard.
    fn pass(
        &self,
        subset: &[usize],
        opts: Opts,
        local: &mut [usize],
        told: &[(usize, usize)],
    ) -> Result<Vec<RowVerdict>, String> {
        for (slot, &row) in subset.iter().enumerate() {
            local[row] = slot;
        }
        let rows: Vec<AttributionRow> = subset.iter().map(|&row| self.rows[row].clone()).collect();
        let observed: Vec<Observed> = subset
            .iter()
            .enumerate()
            .filter(|(_, &row)| self.observed_at[row] != NONE)
            .map(|(slot, &row)| {
                let heard = &self.observed[self.observed_at[row]];
                Observed {
                    index: slot,
                    embedding: heard.embedding.clone(),
                    voiced: heard.voiced,
                }
            })
            .collect();
        let inside = |pairs: &[(usize, usize)]| -> Vec<(usize, usize)> {
            pairs
                .iter()
                .filter_map(|&(a, b)| {
                    let (a, b) = (*local.get(a)?, *local.get(b)?);
                    (a != NONE && b != NONE).then_some((a, b))
                })
                .collect()
        };
        let mut separations = inside(self.separations);
        separations.extend(inside(told));
        let agreements = inside(self.agreements);
        // Both are by row index, and either may be empty for "none".
        let voices: Vec<VoiceCounts> = if self.voices.is_empty() {
            Vec::new()
        } else {
            subset
                .iter()
                .map(|&row| self.voices.get(row).copied().unwrap_or_default())
                .collect()
        };
        let reader_rows: Vec<ReaderRow> = if self.reader_rows.is_empty() {
            Vec::new()
        } else {
            subset
                .iter()
                .map(|&row| self.reader_rows.get(row).cloned().flatten())
                .collect()
        };
        let verdicts = attribute_observed_rows_with_reader_rows(
            &rows,
            self.library,
            opts,
            &observed,
            &separations,
            &agreements,
            &voices,
            &reader_rows,
            self.cancelled,
        );
        for &row in subset {
            local[row] = NONE;
        }
        verdicts
    }

    /// What a row counts for when two passes are compared: its length.
    fn weight(&self, row: usize) -> i64 {
        (self.rows[row].end_ms - self.rows[row].start_ms).max(1)
    }

    /// Whether what was heard in `row` matches one of the reader's rejected examples of
    /// `profile`. The ordinary pass names no group that holds such a row after that person.
    fn reader_rejects(&self, row: usize, profile: &str) -> bool {
        let Some(heard) = self.observed.get(self.observed_at[row]) else {
            return false;
        };
        let rejected: Vec<&[f32]> = self
            .library
            .negatives
            .iter()
            .filter(|(id, _)| id == profile)
            .map(|(_, example)| example.as_slice())
            .collect();
        rejected_by_library(&heard.embedding, &rejected, self.opts.library_similarity)
    }

    fn two_voices(&self, row: usize) -> bool {
        self.opts.two_voice_bar.is_some_and(|bar| {
            self.voices
                .get(row)
                .is_some_and(|counts| counts.reaches(bar))
        })
    }
}

fn clusters_in(verdicts: &[RowVerdict]) -> usize {
    verdicts
        .iter()
        .filter_map(|v| v.cluster)
        .max()
        .map_or(0, |m| m + 1)
}

/// Pair the clusters of a pass with speakers, given how much each cluster shares with each
/// speaker: one speaker per cluster and one cluster per speaker, the heaviest pairing first.
pub(super) fn pair_up(
    shared: &BTreeMap<(usize, usize), i64>,
    clusters: usize,
) -> Vec<Option<usize>> {
    let mut pairs: Vec<(i64, usize, usize)> = shared
        .iter()
        .map(|(&(cluster, speaker), &weight)| (weight, cluster, speaker))
        .collect();
    pairs.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut of_cluster: Vec<Option<usize>> = vec![None; clusters];
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    for (_, cluster, speaker) in pairs {
        if of_cluster[cluster].is_none() && !taken.contains(&speaker) {
            of_cluster[cluster] = Some(speaker);
            taken.insert(speaker);
        }
    }
    of_cluster
}

fn root(parent: &mut [usize], mut speaker: usize) -> usize {
    while parent[speaker] != speaker {
        parent[speaker] = parent[parent[speaker]];
        speaker = parent[speaker];
    }
    speaker
}

/// One window of a long meeting: it takes positions `first..first + window` and decides the
/// positions in `owned`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Stretch {
    pub(super) first: usize,
    pub(super) owned: std::ops::Range<usize>,
}

/// The windows that decide `rows` positions: half a window apart, the last one ending with the
/// meeting. Each owns the positions nearest its middle, so the cut between two neighbours is
/// the middle of what they share, and every position is owned once.
pub(super) fn plan(rows: usize, window: usize) -> Vec<Stretch> {
    let hop = (window / 2).max(1);
    let mut starts: Vec<usize> = Vec::new();
    let mut start = 0;
    while start + window < rows {
        starts.push(start);
        start += hop;
    }
    starts.push(rows.saturating_sub(window));
    let cuts: Vec<usize> = starts
        .windows(2)
        .map(|pair| (pair[0] + window + pair[1]) / 2)
        .collect();
    starts
        .iter()
        .enumerate()
        .map(|(k, &first)| Stretch {
            first,
            owned: if k == 0 { 0 } else { cuts[k - 1] }..cuts.get(k).copied().unwrap_or(rows),
        })
        .collect()
}

/// Pairs of speakers that are different people on the meeting's own evidence, and so are never
/// tied ([`kept_apart`]).
#[derive(Default)]
pub(super) struct Apart(BTreeSet<(usize, usize)>);

impl Apart {
    fn keep(&mut self, a: usize, b: usize) {
        if a != b {
            self.0.insert((a.min(b), a.max(b)));
        }
    }

    pub(super) fn holds(&self, a: usize, b: usize) -> bool {
        self.0.contains(&(a.min(b), a.max(b)))
    }

    fn pairs(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.0.iter().copied()
    }
}

/// The homes the tying pass may act on (`homes` is by `(group, speaker)`). The pass is told
/// which speakers are kept apart, but it need not heed it: it weighs a told change of speaker
/// like a heard one, against how its own rows fall into voices. A group that is still home to
/// two speakers kept apart, each holding enough of the meeting to be a speaker at all
/// (`is_speaker`: the speaker floor, LUM-0318), is no one person, and the tying pass could not
/// say which of them its other rows are. Such a group is left out: nobody is tied into it, it
/// names nobody and refuses nobody a name, and each of its speakers keeps what their own
/// windows said. A leftover under the floor that is kept apart from somebody in the group does
/// not do that to it; the leftover is only never tied to them ([`join`]).
pub(super) fn decided(mut homes: Held, apart: &Apart, is_speaker: &dyn Fn(usize) -> bool) -> Held {
    let mut at_home: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &(group, speaker) in homes.keys() {
        if is_speaker(speaker) {
            at_home.entry(group).or_default().push(speaker);
        }
    }
    homes.retain(|(group, _), _| {
        let Some(together) = at_home.get(group) else {
            return true;
        };
        !together
            .iter()
            .enumerate()
            .any(|(i, &a)| together[i + 1..].iter().any(|&b| apart.holds(a, b)))
    });
    homes
}

/// Whether each speaker (`members` are its rows) holds enough of the meeting to be a speaker at
/// all: the line time an anonymous speaker needs before it is numbered (LUM-0318), in a meeting
/// whose lines cover what all of `rows` cover.
pub(super) fn holds_the_floor(rows: &[AttributionRow], members: &[Vec<usize>]) -> Vec<bool> {
    let floor = speaker_floor_ms(covered_ms(
        rows.iter().map(|row| (row.start_ms, row.end_ms)).collect(),
    ));
    members
        .iter()
        .map(|held| {
            let line_ms: i64 = held
                .iter()
                .map(|&row| (rows[row].end_ms - rows[row].start_ms).max(0))
                .sum();
            line_ms >= floor
        })
        .collect()
}

/// The reader's decision a speaker sits under, from each of its rows' decision (if any) and
/// length: the one that holds most of the speaker's line time under a decision. When a speaker
/// has lines under a name of its own, one line showing somebody else's name, which the live
/// view gets wrong about one line in ten, does not put the speaker under that name too. Line
/// time under no decision does not count, so a speaker nobody named sits under the name on its
/// one stray line. Two decisions that hold exactly as much are both kept. A row marked as
/// nobody says nothing of who its neighbours are and counts for none.
pub(super) fn decision_of<'a>(
    rows: impl IntoIterator<Item = (Option<&'a str>, i64)>,
) -> BTreeSet<&'a str> {
    let mut held: BTreeMap<&str, i64> = BTreeMap::new();
    for (decision, length) in rows {
        if let Some(id) = decision.filter(|id| !id.is_empty()) {
            *held.entry(id).or_default() += length;
        }
    }
    let most = held.values().copied().max();
    held.into_iter()
        .filter(|(_, length)| Some(*length) == most)
        .map(|(id, _)| id)
        .collect()
}

/// Make the proposed `ties` (`(speaker, into)`, in order) among `speakers` speakers, and return
/// who each speaker ends up as. A tie is passed over when it would make one of two speakers
/// kept apart, counting everybody already joined on either side, or of two speakers that sit
/// under different decisions of the reader (`readers`: the decision each speaker sits under,
/// [`decision_of`]). Those are the reader's to join. Two stretches of one speaker the reader
/// named are one decision, and are joined like any other two.
pub(super) fn join(
    speakers: usize,
    ties: &[(usize, usize)],
    apart: &Apart,
    readers: &[BTreeSet<&str>],
) -> Vec<usize> {
    let mut parent: Vec<usize> = (0..speakers).collect();
    // The speakers each one has been joined with, itself included.
    let mut joined: Vec<Vec<usize>> = (0..speakers).map(|speaker| vec![speaker]).collect();
    for &(speaker, into) in ties {
        let (from, to) = (root(&mut parent, speaker), root(&mut parent, into));
        if from == to {
            continue;
        }
        let kept_apart = joined[from]
            .iter()
            .any(|&a| joined[to].iter().any(|&b| apart.holds(a, b)));
        let decisions = |side: &[usize]| -> BTreeSet<&str> {
            side.iter()
                .flat_map(|&s| readers[s].iter().copied())
                .collect()
        };
        let (ours, theirs) = (decisions(&joined[from]), decisions(&joined[to]));
        let two_decisions =
            !ours.is_empty() && !theirs.is_empty() && ours.union(&theirs).count() > 1;
        if kept_apart || two_decisions {
            continue;
        }
        parent[from] = to;
        let moved = std::mem::take(&mut joined[from]);
        joined[to].extend(moved);
    }
    (0..speakers)
        .map(|speaker| root(&mut parent, speaker))
        .collect()
}

/// The enrolled people each group of a pass is refused as: those every one of its rows is
/// refused. One row's own refusal is not the group's.
pub(super) fn refused_by_group(verdicts: &[RowVerdict], groups: usize) -> Vec<BTreeSet<String>> {
    let mut refused: Vec<Option<BTreeSet<String>>> = vec![None; groups];
    for verdict in verdicts {
        let Some(group) = verdict.cluster else {
            continue;
        };
        let rejected: BTreeSet<String> = verdict.rejected_profile_ids.iter().cloned().collect();
        refused[group] = Some(match refused[group].take() {
            Some(all) => all.intersection(&rejected).cloned().collect(),
            None => rejected,
        });
    }
    refused.into_iter().map(Option::unwrap_or_default).collect()
}

/// The window before the one being decided, for carrying speakers across.
struct Earlier {
    first: usize,
    /// Its cluster per position, from `first` on.
    cluster: Vec<Option<usize>>,
    /// The speaker each of its clusters stands for, where it has one.
    speaker: Vec<Option<usize>>,
}

/// The pass for `rows` when there are more of them than one pass takes, at most `window` of
/// them scored together at a time. Verdicts come back in the rows' order, as from the ordinary
/// pass, with clusters numbered over the whole meeting.
#[allow(clippy::too_many_arguments)]
pub(super) fn attribute(
    rows: &[AttributionRow],
    library: LibraryEvidence<'_>,
    opts: Opts,
    observed: &[Observed],
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    voices: &[VoiceCounts],
    reader_rows: &[ReaderRow],
    window: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<RowVerdict>, String> {
    let n = rows.len();
    if window < 2
        || window >= n
        || n > MAX_MEETING_ROWS
        || observed.len() > n
        || observed.iter().any(|o| o.index >= n)
    {
        return Err(ATTRIBUTION_LIMIT.into());
    }
    let mut observed_at = vec![NONE; n];
    for (k, o) in observed.iter().enumerate() {
        observed_at[o.index] = k;
    }
    let meeting = Meeting {
        rows,
        library,
        opts,
        observed,
        observed_at,
        separations,
        agreements,
        voices,
        reader_rows,
        cancelled,
    };
    // Rows may come in any order; windows are stretches of time.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&row| (rows[row].start_ms, rows[row].end_ms, row));
    let mut position = vec![0usize; n];
    for (p, &row) in order.iter().enumerate() {
        position[row] = p;
    }

    let mut local = vec![NONE; n];
    let mut speaker_of: Vec<Option<usize>> = vec![None; n];
    let mut verdict_of: Vec<Option<RowVerdict>> = vec![None; n];
    let mut refused_of: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut speakers = 0usize;
    let mut earlier: Option<Earlier> = None;
    for stretch in plan(n, window) {
        let first = stretch.first;
        let subset = &order[first..first + window];
        let verdicts = meeting.pass(subset, opts, &mut local, &[])?;
        let clusters = clusters_in(&verdicts);
        // A cluster is an earlier speaker when most of what it shares with the window before
        // belonged to that speaker. Every row the two windows share counts, whichever of them
        // owns it, and so does a row whose earlier group stood for nobody: it speaks for
        // "somebody else". Without that, one stray row could carry a newcomer's whole stretch
        // onto another person's speaker.
        let mut shared: BTreeMap<(usize, usize), i64> = BTreeMap::new();
        let mut shared_in: Vec<i64> = vec![0; clusters];
        if let Some(before) = &earlier {
            for (slot, &row) in subset.iter().enumerate() {
                let Some(cluster) = verdicts[slot].cluster else {
                    continue;
                };
                let Some(group) = (first + slot)
                    .checked_sub(before.first)
                    .and_then(|at| before.cluster.get(at).copied().flatten())
                else {
                    continue;
                };
                shared_in[cluster] += meeting.weight(row);
                if let Some(speaker) = before.speaker[group] {
                    *shared.entry((cluster, speaker)).or_default() += meeting.weight(row);
                }
            }
        }
        shared.retain(|&(cluster, _), weight| *weight * 2 > shared_in[cluster]);
        let mut of_cluster = pair_up(&shared, clusters);
        let owned = |slot: usize| stretch.owned.contains(&(first + slot));
        for (slot, verdict) in verdicts.iter().enumerate() {
            if let (true, Some(cluster)) = (owned(slot), verdict.cluster) {
                if of_cluster[cluster].is_none() {
                    of_cluster[cluster] = Some(speakers);
                    speakers += 1;
                }
            }
        }
        for (slot, &row) in subset.iter().enumerate() {
            if !owned(slot) {
                continue;
            }
            speaker_of[row] = verdicts[slot].cluster.and_then(|c| of_cluster[c]);
            refused_of[row] = verdicts[slot]
                .refused_clusters
                .iter()
                .filter_map(|&c| of_cluster.get(c).copied().flatten())
                .collect();
            verdict_of[row] = Some(verdicts[slot].clone());
        }
        earlier = Some(Earlier {
            first,
            cluster: verdicts.iter().map(|v| v.cluster).collect(),
            speaker: of_cluster,
        });
    }

    let apart = kept_apart(opts, separations, agreements, &speaker_of, &refused_of);

    // The tying pass: an ordinary pass over the rows that say most about each speaker, the
    // longest, heard as one voice where that is known.
    let mut members: Vec<Vec<usize>> = vec![Vec::new(); speakers];
    for &row in &order {
        if let Some(speaker) = speaker_of[row] {
            members[speaker].push(row);
        }
    }
    // The reader's decision each speaker sits under: the speaker a correction gave a row, or
    // the speaker the reader named whose line it is.
    let readers: Vec<BTreeSet<&str>> = members
        .iter()
        .map(|rows| {
            decision_of(rows.iter().map(|&row| {
                let named = meeting.reader_rows.get(row).and_then(|id| id.as_deref());
                let decision = meeting.rows[row].locked_speaker.as_deref().or(named);
                (decision, meeting.weight(row))
            }))
        })
        .collect();
    let mut parent: Vec<usize> = (0..speakers).collect();
    // The name the tying pass gave each speaker it placed (`Some(None)`: placed, no name).
    let mut tied_name: Vec<Option<Option<String>>> = vec![None; speakers];
    // The enrolled people the tying pass refused each speaker's group as.
    let mut refused_as: Vec<BTreeSet<String>> = vec![BTreeSet::new(); speakers];
    let anchors = anchors(&meeting, &members, &position, window);
    if anchors.len() >= 2 {
        // A speaker's rows here are a sample, so how much they hold says nothing about how much
        // the speaker holds: the small-group join, which goes by that, already ran in every window.
        let tying = Opts {
            join_small_groups: false,
            ..opts
        };
        // The tying pass is told which of its speakers the meeting keeps apart, in the only
        // terms a pass has: a change of speaker between two of its rows, here between every
        // standing row of one and every standing row of the other. It then keeps the two in
        // separate groups itself, as it would with the whole meeting in hand, and a third
        // speaker that sounds like both goes to the one it is nearer.
        let mut standing_rows: Vec<Vec<usize>> = vec![Vec::new(); speakers];
        for &row in &anchors {
            if let Some(speaker) = speaker_of[row] {
                standing_rows[speaker].push(row);
            }
        }
        let told: Vec<(usize, usize)> = apart
            .pairs()
            .flat_map(|(a, b)| {
                let (of_a, of_b) = (&standing_rows[a], &standing_rows[b]);
                of_a.iter()
                    .flat_map(move |&x| of_b.iter().map(move |&y| (x, y)))
            })
            .collect();
        let verdicts = meeting.pass(&anchors, tying, &mut local, &told)?;
        let clusters = clusters_in(&verdicts);
        let standing = Standing::of(
            anchors.iter().zip(&verdicts).filter_map(|(&row, verdict)| {
                Some((speaker_of[row]?, verdict.cluster, meeting.weight(row)))
            }),
            speakers,
        );
        let mut cluster_name: Vec<Option<String>> = vec![None; clusters];
        for verdict in &verdicts {
            if let Some(cluster) = verdict.cluster {
                if cluster_name[cluster].is_none() {
                    cluster_name[cluster].clone_from(&verdict.speaker);
                }
            }
        }
        let is_speaker = holds_the_floor(meeting.rows, &members);
        let tied = standing.tied(
            &cluster_name,
            &refused_by_group(&verdicts, clusters),
            &apart,
            &|speaker| is_speaker[speaker],
        );
        parent = join(speakers, &tied.ties, &apart, &readers);
        tied_name = tied.name;
        refused_as = tied.refused;
    }

    // Names. The tying pass saw every speaker side by side, so its name stands. A speaker it
    // did not place keeps the name most of its rows were given in their own windows.
    let mut name: BTreeMap<usize, Option<String>> = BTreeMap::new();
    for speaker in 0..speakers {
        let top = root(&mut parent, speaker);
        if let Some(tied) = &tied_name[top] {
            name.insert(top, tied.clone());
        }
    }
    let from_tying: BTreeSet<usize> = name.keys().copied().collect();
    let mut given: BTreeMap<usize, BTreeMap<Option<String>, i64>> = BTreeMap::new();
    for &row in &order {
        let (Some(speaker), Some(verdict)) = (speaker_of[row], verdict_of[row].as_ref()) else {
            continue;
        };
        if verdict.reason == Reason::Locked {
            continue;
        }
        let top = root(&mut parent, speaker);
        *given
            .entry(top)
            .or_default()
            .entry(verdict.speaker.clone())
            .or_default() += meeting.weight(row);
    }
    for (top, names) in given {
        name.entry(top).or_insert_with(|| {
            names
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
                .and_then(|(name, _)| name)
        });
    }
    // A name the speaker's own rows speak against is not theirs. Against the tying pass's name
    // only the reader's rejected examples count, as in the ordinary pass: a window's refusal of
    // a name is a comparison with the other groups of that window, and the tying pass has
    // compared everybody at once. A name carried over from the windows has had no such
    // comparison, so there any row's refusal counts.
    for &row in &order {
        let (Some(speaker), Some(verdict)) = (speaker_of[row], verdict_of[row].as_mut()) else {
            continue;
        };
        if verdict.reason != Reason::Locked && !refused_as[speaker].is_empty() {
            verdict
                .rejected_profile_ids
                .extend(refused_as[speaker].iter().cloned());
            verdict.rejected_profile_ids.sort();
            verdict.rejected_profile_ids.dedup();
        }
        let top = root(&mut parent, speaker);
        if let Some(Some(named)) = name.get(&top) {
            let refuses = if from_tying.contains(&top) {
                meeting.reader_rejects(row, named)
            } else {
                verdict.rejected_profile_ids.contains(named)
            };
            if refuses {
                name.insert(top, None);
            }
        }
    }

    // Number the speakers in the order they are first heard.
    let mut number: BTreeMap<usize, usize> = BTreeMap::new();
    for &row in &order {
        if let Some(speaker) = speaker_of[row] {
            let top = root(&mut parent, speaker);
            let next = number.len();
            number.entry(top).or_insert(next);
        }
    }
    let mut out: Vec<RowVerdict> = Vec::with_capacity(n);
    for row in 0..n {
        let mut verdict = verdict_of[row]
            .take()
            .ok_or_else(|| ATTRIBUTION_LIMIT.to_string())?;
        let top = speaker_of[row].map(|speaker| root(&mut parent, speaker));
        verdict.cluster = top.map(|top| number[&top]);
        if let (Some(top), true) = (top, verdict.reason != Reason::Locked) {
            verdict.speaker = name.get(&top).cloned().flatten();
            // A window's refusal of the name the whole meeting gives is overruled with it.
            if let Some(named) = &verdict.speaker {
                verdict.rejected_profile_ids.retain(|id| id != named);
            }
        }
        // Never the row's own speaker: a speaker and one its row refused are never joined.
        let mut refused: Vec<usize> = refused_of[row]
            .iter()
            .filter_map(|&speaker| number.get(&root(&mut parent, speaker)).copied())
            .collect();
        refused.sort_unstable();
        refused.dedup();
        verdict.refused_clusters = refused;
        out.push(verdict);
    }
    Ok(out)
}

/// The pairs of speakers the meeting's own evidence keeps apart, read over every row.
/// `speaker_of` and `refused_of` are each row's speaker and the speakers of the groups it
/// refused in its own window.
///
/// - A change of speaker was heard between rows of theirs (`separations`, LUM-0303), unless
///   more pairs of their rows were heard as one speaker than as two (`agreements`,
///   [`Opts::turn_agreements`], LUM-0320). A pair of rows counts once, as in the pass.
/// - A row of one refused the other's group.
///
/// Rows that overlap in time are not read here, though inside one pass they cannot share a
/// group. A speech service hearing one channel gives rows one after another (no neighbouring
/// rows overlap in five saved meetings of 33 to 85 minutes), so in the app there is nothing to
/// read. Rows cut from each speaker's own reference timings do overlap, about one neighbour in
/// three on the long public legs, and there the rule cost far more than it guarded: a window
/// splits one person wherever their own lines overlap, and a single overlapping pair then
/// forbade making them one speaker again (on a 143-minute leg with edge noise, 36% of speech
/// under the right speaker with it against 52% without).
pub(super) fn kept_apart(
    opts: Opts,
    separations: &[(usize, usize)],
    agreements: &[(usize, usize)],
    speaker_of: &[Option<usize>],
    refused_of: &[Vec<usize>],
) -> Apart {
    let mut apart = Apart::default();
    for (row, refused) in refused_of.iter().enumerate() {
        if let Some(speaker) = speaker_of[row] {
            for &other in refused {
                apart.keep(speaker, other);
            }
        }
    }
    let between = |pairs: &[(usize, usize)]| -> BTreeMap<(usize, usize), usize> {
        let distinct: BTreeSet<(usize, usize)> =
            pairs.iter().map(|&(a, b)| (a.min(b), a.max(b))).collect();
        let mut heard = BTreeMap::new();
        for (a, b) in distinct {
            let (Some(Some(x)), Some(Some(y))) = (speaker_of.get(a), speaker_of.get(b)) else {
                continue;
            };
            if x != y {
                *heard.entry((*x.min(y), *x.max(y))).or_default() += 1;
            }
        }
        heard
    };
    let as_one = between(agreements);
    for (&(a, b), &changes) in &between(separations) {
        let agreed = as_one.get(&(a, b)).copied().unwrap_or(0);
        let outvoted =
            opts.turn_agreements && agreed > changes && agreed >= opts.min_turn_agreements;
        if !outvoted {
            apart.keep(a, b);
        }
    }
    apart
}

/// What the tying pass made of the rows standing for each speaker.
pub(super) struct Standing {
    /// The length each speaker's rows hold in each group.
    pub(super) shared: Held,
    /// The length of every row standing for each speaker, given a group or not.
    all: Vec<i64>,
}

impl Standing {
    /// From each standing row's speaker, the group the pass gave it (if any) and its length.
    pub(super) fn of(
        rows: impl IntoIterator<Item = (usize, Option<usize>, i64)>,
        speakers: usize,
    ) -> Self {
        let mut standing = Self {
            shared: BTreeMap::new(),
            all: vec![0; speakers],
        };
        for (speaker, group, length) in rows {
            standing.all[speaker] += length;
            if let Some(group) = group {
                *standing.shared.entry((group, speaker)).or_default() += length;
            }
        }
        standing
    }

    /// Each speaker's home: the group that holds most of what stands for them ([`TIE_SHARE`]),
    /// by `(group, speaker)` with the length held there. A speaker spread thin has none.
    pub(super) fn homes(&self) -> Held {
        self.shared
            .iter()
            .filter(|(&(_, speaker), &length)| self.is_most_of(speaker, length))
            .map(|(&at, &length)| (at, length))
            .collect()
    }

    /// The speaker each of the `groups` goes to, and the homes that stand. A speaker is in the
    /// group that holds most of what stands for them; a group goes to the speaker holding most
    /// of it among those at home in it, and the others at home there are that speaker, heard
    /// far apart or split by a window. A speaker that holds the floor (`is_speaker`) comes
    /// before a leftover, however the rows standing for the two weigh. A few stray rows of a
    /// speaker in some other group give them no claim on it. Groups [`decided`] leaves out go
    /// to nobody.
    pub(super) fn holders(
        &self,
        groups: usize,
        apart: &Apart,
        is_speaker: &dyn Fn(usize) -> bool,
    ) -> (Vec<Option<usize>>, Held) {
        let homes = decided(self.homes(), apart, is_speaker);
        let of = |wanted: bool| -> Held {
            homes
                .iter()
                .filter(|(&(_, speaker), _)| is_speaker(speaker) == wanted)
                .map(|(&at, &length)| (at, length))
                .collect()
        };
        let mut of_group = pair_up(&of(true), groups);
        for (group, leftover) in pair_up(&of(false), groups).into_iter().enumerate() {
            if of_group[group].is_none() {
                of_group[group] = leftover;
            }
        }
        (of_group, homes)
    }

    /// `length` is at least [`TIE_SHARE`] of everything standing for `speaker`.
    fn is_most_of(&self, speaker: usize, length: i64) -> bool {
        length as f64 >= TIE_SHARE * self.all[speaker] as f64
    }

    /// The ties to make, as `(speaker, into)`: most of what stands for `speaker` sits in a
    /// group that went to `into` (`of_group` says which speaker each group went to). Speakers
    /// that hold the floor come first, so a leftover never takes the place of a real piece;
    /// among each the heaviest first.
    pub(super) fn ties(
        &self,
        of_group: &[Option<usize>],
        is_speaker: &dyn Fn(usize) -> bool,
    ) -> Vec<(usize, usize)> {
        let mut ties: Vec<(bool, i64, usize, usize)> = self
            .shared
            .iter()
            .filter_map(|(&(group, speaker), &length)| {
                let into = of_group[group].filter(|into| *into != speaker)?;
                self.is_most_of(speaker, length).then_some((
                    !is_speaker(speaker),
                    length,
                    speaker,
                    into,
                ))
            })
            .collect();
        ties.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.cmp(&a.1))
                .then(a.2.cmp(&b.2))
                .then(a.3.cmp(&b.3))
        });
        ties.into_iter()
            .map(|(_, _, speaker, into)| (speaker, into))
            .collect()
    }

    /// What the tying pass says of each speaker, from the name each group was given (`names`)
    /// and the enrolled people each group is refused as (`refused`). Only the homes that stand
    /// say anything: a group [`decided`] leaves out names nobody and refuses nobody a name, and
    /// a few stray rows in a group bring a speaker neither its name nor its refusals.
    pub(super) fn tied(
        &self,
        names: &[Option<String>],
        refused: &[BTreeSet<String>],
        apart: &Apart,
        is_speaker: &dyn Fn(usize) -> bool,
    ) -> Tied {
        let (of_group, homes) = self.holders(names.len(), apart, is_speaker);
        let mut tied = Tied {
            name: vec![None; self.all.len()],
            refused: vec![BTreeSet::new(); self.all.len()],
            ties: self.ties(&of_group, is_speaker),
        };
        for (group, speaker) in of_group.iter().enumerate() {
            if let Some(speaker) = *speaker {
                tied.name[speaker] = Some(names[group].clone());
            }
        }
        // Seen beside everybody else, a speaker's group can be refused a name its own windows
        // gave it: another group is that person far more clearly (LUM-0300). The refusal goes on
        // the speaker's rows, as the ordinary pass puts it on the group's, so the saved planner
        // cannot hand that person's stored speaker back to them.
        for &(group, speaker) in homes.keys() {
            tied.refused[speaker].clone_from(&refused[group]);
        }
        tied
    }
}

/// What the tying pass says of the speakers it placed ([`Standing::tied`]).
pub(super) struct Tied {
    /// The name of the group that went to each speaker (`Some(None)`: a group with no name).
    pub(super) name: Vec<Option<Option<String>>>,
    /// The enrolled people each speaker's home group is refused as.
    pub(super) refused: Vec<BTreeSet<String>>,
    /// The ties to make, as `(speaker, into)`, in the order to make them.
    pub(super) ties: Vec<(usize, usize)>,
}

/// One row that could stand for its speaker in the tying pass.
#[derive(Debug, Clone, Copy)]
pub(super) struct StandIn {
    pub(super) row: usize,
    /// Samples of voice heard in it.
    pub(super) voiced: usize,
    /// Long enough to found a speaker.
    pub(super) founds: bool,
    /// Heard as two people talking at once.
    pub(super) two_voices: bool,
    /// Carries a reader's own label.
    pub(super) readers_own: bool,
    /// Where it sits in the meeting.
    pub(super) position: usize,
}

/// How many speakers the tying pass takes and how many rows stand for each, for `speakers`
/// speakers found and a window of `window` rows: never more rows than a window in all, at most
/// [`MAX_ANCHORS`] a speaker, at least two a speaker, and so at most half a window of speakers.
pub(super) fn tying_shares(speakers: usize, window: usize) -> (usize, usize) {
    let taken = speakers.min((window / 2).max(1));
    if taken == 0 {
        return (0, 0);
    }
    (taken, (window / taken).clamp(2, MAX_ANCHORS))
}

/// The `each` rows that say most about a speaker: those long enough to found a speaker before
/// shorter ones, those heard as one voice before those heard as two, then the longest, then the
/// earliest. A reader's own row is left out: it is the reader's label, not something the pass
/// heard.
pub(super) fn stand_ins(mut candidates: Vec<StandIn>, each: usize) -> Vec<usize> {
    candidates.retain(|c| !c.readers_own);
    candidates.sort_by(|a, b| {
        b.founds
            .cmp(&a.founds)
            .then(a.two_voices.cmp(&b.two_voices))
            .then(b.voiced.cmp(&a.voiced))
            .then(a.position.cmp(&b.position))
    });
    candidates.into_iter().take(each).map(|c| c.row).collect()
}

/// The rows that stand for each speaker in the tying pass, in time order ([`stand_ins`],
/// [`tying_shares`]). When there are more speakers than the tying pass takes, the ones holding
/// least are left out; they keep their windows' answer.
fn anchors(
    meeting: &Meeting<'_>,
    members: &[Vec<usize>],
    position: &[usize],
    window: usize,
) -> Vec<usize> {
    let held: Vec<i64> = members
        .iter()
        .map(|rows| rows.iter().map(|&row| meeting.weight(row)).sum())
        .collect();
    let mut ranked: Vec<usize> = (0..members.len()).collect();
    ranked.sort_by(|&a, &b| held[b].cmp(&held[a]).then(a.cmp(&b)));
    let (taken, each) = tying_shares(members.len(), window);
    ranked.truncate(taken);
    let mut out: Vec<usize> = Vec::new();
    for speaker in ranked {
        let candidates: Vec<StandIn> = members[speaker]
            .iter()
            .copied()
            .filter(|&row| meeting.observed_at[row] != NONE)
            .map(|row| {
                let voiced = meeting.observed[meeting.observed_at[row]].voiced;
                StandIn {
                    row,
                    voiced,
                    founds: voiced >= meeting.opts.min_voiced_to_found,
                    two_voices: meeting.two_voices(row),
                    readers_own: meeting.rows[row].locked_speaker.is_some(),
                    position: position[row],
                }
            })
            .collect();
        out.extend(stand_ins(candidates, each));
    }
    out.sort_by_key(|&row| position[row]);
    out
}
