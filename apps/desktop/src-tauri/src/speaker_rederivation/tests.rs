//! LUM-0224 option A — the acceptance criteria, one test each.
//!
//! Every fixture here is synthetic: made-up meeting ids, generated speaker
//! labels, and the word "line" for text. No recording, no participant and no
//! real meeting is involved, and nothing reads or writes the owner's store.

use rusqlite::params;

use super::*;
use crate::db::DbHandle;

// ---------------------------------------------------------------------------
// fixtures
// ---------------------------------------------------------------------------

/// A replay that returns whatever the test decided, without an engine.
///
/// The engine itself is exercised by
/// `speaker_engine::der_eval::captured_live_local_first_replay` on real audio.
/// What is under test here is everything around it: the protection rule, the
/// idempotence rule, the audio checks, the transaction, and cancellation.
struct ScriptedReplay {
    rows: Vec<ReplayedRow>,
    /// Whether the replay stops itself when asked. Set false to prove the
    /// *caller* stops, rather than testing the fake's own good manners.
    observe_cancel: bool,
}

impl ScriptedReplay {
    fn new(rows: Vec<ReplayedRow>) -> Self {
        Self {
            rows,
            observe_cancel: true,
        }
    }
}

impl SpeakerReplaySource for ScriptedReplay {
    fn replay(
        &self,
        _request: &ReplayRequest<'_>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError> {
        if self.observe_cancel && cancelled() {
            return Err(RederiveError::new("cancelled", "stopped"));
        }
        Ok(self.rows.clone())
    }
}

/// Captures what the replay was actually handed, so the library seed can be
/// asserted on rather than assumed (LUM-0245).
struct CapturingReplay {
    seen_embeddings: std::sync::Mutex<Vec<(String, Vec<f32>)>>,
    seen_names: std::sync::Mutex<Vec<(String, String)>>,
    seen_reader_named: std::sync::Mutex<Vec<String>>,
}

impl CapturingReplay {
    fn new() -> Self {
        Self {
            seen_embeddings: std::sync::Mutex::new(Vec::new()),
            seen_names: std::sync::Mutex::new(Vec::new()),
            seen_reader_named: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl SpeakerReplaySource for CapturingReplay {
    fn replay(
        &self,
        request: &ReplayRequest<'_>,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError> {
        *self.seen_embeddings.lock().unwrap() = request.profile_embeddings.clone();
        *self.seen_names.lock().unwrap() = request.profile_names.clone();
        *self.seen_reader_named.lock().unwrap() = request.reader_named_speakers.clone();
        Ok(Vec::new())
    }
}

struct FailingReplay(&'static str);

impl SpeakerReplaySource for FailingReplay {
    fn replay(
        &self,
        _request: &ReplayRequest<'_>,
        _cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<ReplayedRow>, RederiveError> {
        Err(RederiveError::new(
            self.0,
            "the recording could not be read",
        ))
    }
}

fn segment(
    id: &str,
    start_ms: i64,
    end_ms: i64,
    speaker_id: Option<&str>,
    turn_key: Option<&str>,
    reason: Option<&str>,
) -> TranscriptSegmentRow {
    TranscriptSegmentRow {
        presentation: None,
        id: id.to_string(),
        meeting_id: "m-test".to_string(),
        start_ms,
        end_ms,
        text: "line".to_string(),
        language: Some("en".to_string()),
        confidence: None,
        speaker_id: speaker_id.map(str::to_string),
        turn_key: turn_key.map(str::to_string),
        speaker_updated_at: reason.map(|_| 1),
        speaker_update_reason: reason.map(str::to_string),
        created_at: 0,
    }
}

fn replayed(segment_id: &str, turn_group: &str, cluster_id: Option<&str>) -> ReplayedRow {
    ReplayedRow {
        require_admitted_owner: false,
        clear_automatic_owner: false,
        rejected_profile_ids: Vec::new(),
        refused_cluster_ids: Vec::new(),
        segment_id: segment_id.to_string(),
        turn_group: turn_group.to_string(),
        cluster_id: cluster_id.map(str::to_string),
        recognised_name: None,
        recognised_profile_id: None,
    }
}

/// The same row, but the replay engine recognised the cluster as an enrolled
/// voice (LUM-0245).
fn replayed_recognised(
    segment_id: &str,
    turn_group: &str,
    cluster_id: &str,
    name: &str,
    profile_id: &str,
) -> ReplayedRow {
    ReplayedRow {
        require_admitted_owner: false,
        clear_automatic_owner: false,
        rejected_profile_ids: Vec::new(),
        refused_cluster_ids: Vec::new(),
        segment_id: segment_id.to_string(),
        turn_group: turn_group.to_string(),
        cluster_id: Some(cluster_id.to_string()),
        recognised_name: Some(name.to_string()),
        recognised_profile_id: Some(profile_id.to_string()),
    }
}

#[test]
fn saved_roster_reuses_library_ids_and_clears_discarded_automatic_labels() {
    let mut existing = speaker_row("person", "S1");
    existing.voice_profile_id = Some("profile".into());
    existing.match_source = "voice_library".into();
    let stored = vec![
        segment("known", 0, 2000, Some("old-auto"), None, None),
        segment("fragment", 2000, 3500, Some("old-auto"), None, None),
        segment("silent", 3500, 3700, Some("another-old"), None, None),
        segment(
            "manual",
            4000,
            5000,
            Some("reader-choice"),
            None,
            Some("manual_reassign"),
        ),
    ];
    let mut rejected = replayed("fragment", "t2", None);
    rejected.clear_automatic_owner = true;
    let mut silent = replayed("silent", "t3", None);
    silent.require_admitted_owner = true;
    let rows = vec![
        replayed_recognised("known", "t1", "profile", "Reader", "profile"),
        rejected,
        silent,
        replayed("manual", "t4", None),
    ];
    let plan = plan_rederivation(&stored, &rows, &[existing]);
    let owner = |id: &str| {
        plan.rewrites
            .iter()
            .find(|r| r.segment_id == id)
            .map(|r| r.speaker_id.as_deref())
    };
    assert_eq!(owner("known"), Some(Some("person")));
    assert_eq!(owner("fragment"), Some(None));
    assert_eq!(owner("silent"), Some(None));
    assert_eq!(owner("manual"), None);
    assert!(plan.new_speakers.is_empty());
}

fn speaker_row(id: &str, label: &str) -> SpeakerRow {
    SpeakerRow {
        id: id.to_string(),
        meeting_id: "m-test".to_string(),
        label: label.to_string(),
        name: None,
        voice_profile_id: None,
        match_source: "unknown".to_string(),
        created_at: 0,
        updated_at: None,
    }
}

#[test]
fn anonymous_reanalysis_needs_positive_evidence_to_reuse_an_automatic_library_name() {
    let mut speaker = speaker_row("person", "S1");
    speaker.name = Some("Enrolled".into());
    speaker.voice_profile_id = Some("profile".into());
    speaker.match_source = "voice_library".into();
    let stored = vec![segment("r", 0, 2000, Some("person"), None, None)];
    let replay = vec![replayed("r", "t", Some("anonymous"))];
    let plan = plan_rederivation(&stored, &replay, std::slice::from_ref(&speaker));
    assert_eq!(plan.new_speakers.len(), 1);
    assert!(plan.new_speakers[0].voice_profile_id.is_none());
    assert_eq!(
        plan.rewrites[0].speaker_id.as_ref(),
        Some(&plan.new_speakers[0].id)
    );
    speaker.match_source = "manual".into();
    let manually_named = plan_rederivation(&stored, &replay, &[speaker]);
    assert!(manually_named.new_speakers.is_empty());
    assert!(manually_named.rewrites.is_empty());
}

#[test]
fn reader_rename_survives_a_conflicting_fresh_match_with_an_existing_local_speaker() {
    let mut reader = speaker_row("reader", "S1");
    reader.match_source = "manual".into();
    reader.name = Some("Reader name".into());
    let mut other = speaker_row("other", "S2");
    other.voice_profile_id = Some("profile-b".into());
    other.match_source = "voice_library".into();
    let stored = vec![segment("r", 0, 2000, Some("reader"), None, None)];
    let replay = vec![replayed_recognised("r", "t", "profile-b", "B", "profile-b")];
    for roster in [vec![reader.clone()], vec![reader.clone(), other]] {
        let plan = plan_rederivation(&stored, &replay, &roster);
        assert!(plan.rewrites.is_empty());
        assert!(plan.new_speakers.is_empty());
    }
}

#[test]
fn saved_reader_named_and_movable_line_in_one_turn_remain_idempotent() {
    let mut named = speaker_row("named", "S1");
    named.match_source = "manual".into();
    named.name = Some("Reader".into());
    let mut rows = vec![
        segment("fixed", 0, 2000, Some("named"), Some(&key('a')), None),
        segment("movable", 2000, 3400, Some("auto"), None, None),
    ];
    let replay = vec![
        replayed("fixed", "t", Some("c")),
        replayed("movable", "t", Some("c")),
    ];
    let plan = plan_rederivation(&rows, &replay, std::slice::from_ref(&named));
    assert_eq!(plan.protected_rows, 1);
    assert_eq!(plan.rewrites.len(), 1);
    assert_eq!(plan.rewrites[0].segment_id, "movable");
    rows[1].turn_key = Some(plan.rewrites[0].turn_key.clone());
    let second = plan_rederivation(&rows, &replay, &[named]);
    assert!(second.is_empty());
}

/// A persisted turn key is `turn-` plus 32 hex digits and nothing else —
/// `validated_turn_key` drops anything shorter, so a test that invented `"t1"`
/// would silently exercise the no-key path instead of the one it means to.
fn key(nibble: char) -> String {
    format!(
        "turn-{}",
        std::iter::repeat_n(nibble, 32).collect::<String>()
    )
}

/// Create the meeting and its speaker rows; return the real speaker ids.
///
/// Real rows matter: a fixture with orphan `speaker_id` values does not survive
/// the document rebuild that every write path runs.
fn seed_meeting(db: &DbHandle, meeting_id: &str, labels: &[&str]) -> Vec<String> {
    db.insert_meeting(meeting_id).unwrap();
    labels
        .iter()
        .map(|label| db.insert_speaker(meeting_id, label).unwrap().id)
        .collect()
}

#[test]
fn restored_anonymous_speakers_remain_reanalyzable_and_a_later_rename_is_protected() {
    let db = DbHandle::open_in_memory().unwrap();
    let ids = seed_meeting(&db, "m", &["S1", "S2"]);
    seed_rows(
        &db,
        "m",
        &[segment("r", 0, 2000, Some(&ids[0]), None, None)],
    );
    db.with_test_conn(|conn| {
        conn.execute(
            "UPDATE speaker SET match_source='manual',name='  ' WHERE id=?1",
            [&ids[0]],
        )
        .unwrap();
    });
    assert_eq!(db.saved_rederivation_counts("m").unwrap(), (1, 0));
    let rewrite = crate::db::SpeakerRederivationRewrite {
        segment_id: "r".into(),
        speaker_id: Some(ids[1].clone()),
        turn_key: key('c'),
    };
    let plan = plan_rederivation(
        &db.get_transcript_segments("m").unwrap(),
        &[replayed("r", "t", Some("voice"))],
        &db.get_speakers("m").unwrap(),
    );
    assert_eq!(plan.protected_rows, 0);
    db.update_speaker_name(&ids[0], "Reader").unwrap();
    assert_eq!(db.saved_rederivation_counts("m").unwrap(), (1, 1));
    assert!(db
        .apply_speaker_rederivation("m", &[], &[], &[rewrite])
        .unwrap()
        .is_none());
    assert_eq!(
        db.get_transcript_segments("m").unwrap()[0]
            .speaker_id
            .as_ref(),
        Some(&ids[0])
    );
}

/// Insert transcript rows straight through SQL — the shape the existing `db`
/// tests use, and the only way to plant a specific `turn_key` and reason.
fn seed_rows(db: &DbHandle, meeting_id: &str, rows: &[TranscriptSegmentRow]) {
    db.with_test_conn(|conn| {
        for row in rows {
            conn.execute(
                "INSERT INTO transcript_segment
                 (id, meeting_id, start_ms, end_ms, text, language, confidence,
                  speaker_id, turn_key, speaker_updated_at, speaker_update_reason, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'en', NULL, ?6, ?7, ?8, ?9, 0)",
                params![
                    row.id,
                    meeting_id,
                    row.start_ms,
                    row.end_ms,
                    row.text,
                    row.speaker_id,
                    row.turn_key,
                    row.speaker_updated_at,
                    row.speaker_update_reason,
                ],
            )
            .unwrap();
        }
    });
}

/// A stand-in recording that removes itself when the test ends.
///
/// The scripted replay never opens it; it exists so a run gets past the audio
/// check that AC4 covers on its own.
struct AudioFixture(std::path::PathBuf);

impl Drop for AudioFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn with_audio(db: &DbHandle, meeting_id: &str) -> AudioFixture {
    let path = std::env::temp_dir().join(format!("lumen-rederive-{meeting_id}.wav.enc"));
    std::fs::write(&path, vec![0u8; 2048]).unwrap();
    attach_recording(db, meeting_id, &path);
    AudioFixture(path)
}

/// Point the meeting at a file on disk, the way a finished capture does.
fn attach_recording(db: &DbHandle, meeting_id: &str, path: &std::path::Path) {
    let recording_id = format!("rec-{meeting_id}");
    db.insert_recording(&recording_id, meeting_id).unwrap();
    db.finish_recording(&recording_id, path.to_str().unwrap(), 1_000)
        .unwrap();
}

fn read_row(db: &DbHandle, segment_id: &str) -> (Option<String>, Option<String>, Option<String>) {
    db.with_test_conn(|conn| {
        conn.query_row(
            "SELECT speaker_id, turn_key, speaker_update_reason
             FROM transcript_segment WHERE id = ?1",
            params![segment_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap()
    })
}

// ---------------------------------------------------------------------------
// AC2 — a row the reader corrected by hand keeps their correction
// ---------------------------------------------------------------------------

/// The requirement most likely to be got wrong, and the one that destroys trust
/// if it is.
///
/// Three rows in one stored turn. The reader corrected the middle one. The
/// engine now says all three are one different voice. The correction — its
/// speaker, its reason, **and its `turn_key`** — must come through untouched,
/// and the engine's opinion must apply around it rather than through it.
#[test]
fn a_manually_corrected_row_survives_a_rederivation() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-manual-survives";
    let ids = seed_meeting(&db, mid, &["S1", "S2"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment(
                "r2",
                1_000,
                2_000,
                Some(&ids[1]),
                Some(&key('a')),
                Some("manual_sentence_assign"),
            ),
            segment("r3", 2_000, 3_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);

    // The engine now hears the turn break after the corrected line, and hears a
    // second voice it has no row for — so every movable row is a candidate.
    let replay = ScriptedReplay::new(vec![
        replayed("r1", "g1", Some("c1")),
        replayed("r2", "g1", Some("c1")),
        replayed("r3", "g2", Some("c2")),
    ]);
    let outcome = run_rederivation(&db, mid, &replay).expect("run");

    assert_eq!(outcome.status, "changed");
    assert_eq!(outcome.rows_protected, 1);

    assert_eq!(
        read_row(&db, "r2"),
        (
            Some(ids[1].clone()),
            Some(key('a')),
            Some("manual_sentence_assign".to_string())
        ),
        "the reader's row keeps its speaker, its boundary, and its reason"
    );

    // And the rows around it did move, so this did not pass by being a no-op.
    let (_, r1_key, r1_reason) = read_row(&db, "r1");
    assert_eq!(r1_reason.as_deref(), Some(REDERIVED_SPEAKER_REASON));
    assert_ne!(
        r1_key.as_deref(),
        Some(key('a').as_str()),
        "the engine's boundary applies around the correction"
    );
}

/// A protected row casts no vote, so one corrected line cannot drag a whole
/// re-derived cluster onto its speaker.
///
/// The corrected row here is ten times longer than the two around it, so a vote
/// that counted it would win the cluster outright.
#[test]
fn a_protected_row_does_not_vote_in_the_cluster_mapping() {
    let stored = vec![
        segment("r1", 0, 1_000, Some("spk-a"), Some(&key('a')), None),
        segment(
            "r2",
            1_000,
            11_000,
            Some("spk-b"),
            Some(&key('a')),
            Some("manual_meeting_speaker_reassign"),
        ),
        segment("r3", 11_000, 12_000, Some("spk-a"), Some(&key('a')), None),
    ];
    // One cluster, but the engine split the turn, so both movable rows must be
    // rewritten and their new owner is observable.
    let replay = vec![
        replayed("r1", "g1", Some("c1")),
        replayed("r2", "g1", Some("c1")),
        replayed("r3", "g2", Some("c1")),
    ];
    let plan = plan_rederivation(
        &stored,
        &replay,
        &[speaker_row("spk-a", "S1"), speaker_row("spk-b", "S2")],
    );

    assert_eq!(plan.protected_rows, 1);
    assert!(
        !plan
            .rewrites
            .iter()
            .any(|rewrite| rewrite.segment_id == "r2"),
        "the corrected row never appears in the plan at all"
    );
    for id in ["r1", "r3"] {
        let rewrite = plan
            .rewrites
            .iter()
            .find(|rewrite| rewrite.segment_id == id)
            .unwrap_or_else(|| panic!("{id} is rewritten"));
        assert_eq!(
            rewrite.speaker_id.as_deref(),
            Some("spk-a"),
            "{id} maps onto the speaker the unprotected rows carry, not the corrected one"
        );
    }
}

/// The write-side guards, on their own. Even handed a rewrite that targets a
/// corrected row — which the planner never produces — the database must refuse.
#[test]
fn the_write_refuses_a_rewrite_aimed_at_a_corrected_row() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-sql-guard";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            Some("manual_live"),
        )],
    );

    // Guard 1 — the in-transaction re-read catches it and rolls the run back.
    let applied = db
        .apply_speaker_rederivation(
            mid,
            &[],
            &[],
            &[crate::db::SpeakerRederivationRewrite {
                segment_id: "r1".to_string(),
                speaker_id: Some("spk-z".to_string()),
                turn_key: key('b'),
            }],
        )
        .unwrap();
    assert!(applied.is_none(), "the whole run rolls back");
    assert_eq!(
        read_row(&db, "r1"),
        (
            Some(ids[0].clone()),
            Some(key('a')),
            Some("manual_live".to_string())
        ),
    );

    // Guard 2 — the clause itself. The explicit ESCAPE is what makes the `_` in
    // `manual_` a literal underscore rather than a one-character wildcard.
    let matched: i64 = db.with_test_conn(|conn| {
        conn.query_row(
            &format!(
                "SELECT COUNT(*) FROM transcript_segment WHERE id = 'r1' \
                 AND {NOT_MANUAL_REASON_SQL}"
            ),
            [],
            |row| row.get(0),
        )
        .unwrap()
    });
    assert_eq!(matched, 0, "the SQL clause excludes the corrected row");
}

// ---------------------------------------------------------------------------
// AC3 — an unchanged engine writes nothing
// ---------------------------------------------------------------------------

/// Turn keys are minted fresh on every replay, so "unchanged" can only ever be
/// structural. A replay that reproduces the stored grouping and the stored
/// owners must plan zero rewrites and never reach a transaction.
#[test]
fn an_unchanged_engine_reports_no_changes_and_writes_none() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-idempotent";
    let ids = seed_meeting(&db, mid, &["S1", "S2"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r2", 1_000, 2_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r3", 2_000, 3_000, Some(&ids[1]), Some(&key('b')), None),
        ],
    );
    let _audio = with_audio(&db, mid);

    let meeting_updated_at = || -> Option<i64> {
        db.with_test_conn(|conn| {
            conn.query_row(
                "SELECT updated_at FROM meeting WHERE id = ?1",
                params![mid],
                |row| row.get(0),
            )
            .unwrap()
        })
    };
    let before = meeting_updated_at();

    let replay = ScriptedReplay::new(vec![
        replayed("r1", "g1", Some("c1")),
        replayed("r2", "g1", Some("c1")),
        replayed("r3", "g2", Some("c2")),
    ]);
    let outcome = run_rederivation(&db, mid, &replay).expect("run");

    assert_eq!(outcome.status, "unchanged");
    assert_eq!(outcome.rows_rewritten, 0);
    assert_eq!(outcome.rows_examined, 3);

    for (id, want_speaker, want_key) in [
        ("r1", &ids[0], key('a')),
        ("r2", &ids[0], key('a')),
        ("r3", &ids[1], key('b')),
    ] {
        assert_eq!(
            read_row(&db, id),
            (Some(want_speaker.clone()), Some(want_key), None),
            "{id} is byte for byte what it was, its reason included"
        );
    }
    assert_eq!(
        before,
        meeting_updated_at(),
        "no document snapshot, so no `updated_at` bump and no sync push"
    );
}

/// The same meeting a second time, after a run that *did* change it — including
/// a correction, which is the case a naive membership check gets wrong. The
/// protected row keeps a different key from its neighbours forever, so
/// membership has to be compared over movable rows only or every later run
/// rewrites the meeting again.
#[test]
fn a_second_run_after_a_changed_one_writes_nothing() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-idempotent-twice";
    let ids = seed_meeting(&db, mid, &["S1", "S2"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment(
                "r2",
                1_000,
                2_000,
                Some(&ids[1]),
                Some(&key('a')),
                Some("manual_sentence_assign"),
            ),
            segment("r3", 2_000, 3_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);

    let script = || {
        ScriptedReplay::new(vec![
            replayed("r1", "g1", Some("c1")),
            replayed("r2", "g1", Some("c1")),
            replayed("r3", "g2", Some("c2")),
        ])
    };
    assert_eq!(
        run_rederivation(&db, mid, &script())
            .expect("first run")
            .status,
        "changed"
    );
    let after_first: Vec<_> = ["r1", "r2", "r3"]
        .iter()
        .map(|id| read_row(&db, id))
        .collect();

    let second = run_rederivation(&db, mid, &script()).expect("second run");
    assert_eq!(
        second.status, "unchanged",
        "running twice on an unchanged engine changes nothing"
    );
    let after_second: Vec<_> = ["r1", "r2", "r3"]
        .iter()
        .map(|id| read_row(&db, id))
        .collect();
    assert_eq!(after_first, after_second);
}

// ---------------------------------------------------------------------------
// AC4 — missing or unreadable audio says so plainly
// ---------------------------------------------------------------------------

#[test]
fn a_meeting_with_no_recording_reports_it_and_writes_nothing() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-no-audio";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );

    // A replay that would split and rename everything, so silence here would be
    // loud if the audio check did not come first.
    let replay = ScriptedReplay::new(vec![replayed("r1", "g1", Some("c-other"))]);
    let error = run_rederivation(&db, mid, &replay).expect_err("must refuse");

    assert_eq!(error.code, "no_recording");
    assert!(
        error.message.contains("recording"),
        "the reader is told what happened, not just handed a code"
    );
    assert_eq!(
        read_row(&db, "r1"),
        (Some(ids[0].clone()), Some(key('a')), None),
        "nothing was written"
    );
}

#[test]
fn a_recording_whose_file_is_gone_reports_it_and_writes_nothing() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-audio-gone";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let missing = std::env::temp_dir().join(format!("lumen-rederive-absent-{mid}.wav.enc"));
    let _ = std::fs::remove_file(&missing);
    attach_recording(&db, mid, &missing);

    let replay = ScriptedReplay::new(vec![replayed("r1", "g1", Some("c-other"))]);
    let error = run_rederivation(&db, mid, &replay).expect_err("must refuse");

    assert_eq!(error.code, "audio_no_longer_available");
    assert_eq!(
        read_row(&db, "r1"),
        (Some(ids[0].clone()), Some(key('a')), None),
    );
}

/// A recording that exists but cannot be decrypted or decoded surfaces from the
/// replay itself. It is still a plain report, and still nothing written.
#[test]
fn undecryptable_audio_reports_it_and_writes_nothing() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-audio-unreadable";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);

    let error =
        run_rederivation(&db, mid, &FailingReplay("audio_unreadable")).expect_err("must refuse");

    assert_eq!(error.code, "audio_unreadable");
    assert_eq!(
        read_row(&db, "r1"),
        (Some(ids[0].clone()), Some(key('a')), None),
    );
}

#[test]
fn a_recording_of_zero_bytes_reports_it_rather_than_replaying_silence() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-audio-empty";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let path = std::env::temp_dir().join(format!("lumen-rederive-empty-{mid}.wav.enc"));
    std::fs::write(&path, b"").unwrap();
    attach_recording(&db, mid, &path);
    let _cleanup = AudioFixture(path);

    let error = run_rederivation(&db, mid, &ScriptedReplay::new(vec![])).expect_err("must refuse");
    assert_eq!(error.code, "audio_file_empty");
}

// ---------------------------------------------------------------------------
// AC5 — cancelling leaves the transcript readable and internally consistent
// ---------------------------------------------------------------------------

/// Cancelling leaves the transcript byte for byte what it was. There is no
/// half-rewritten state to inspect because the replay writes nothing and the
/// plan lives in memory until one transaction.
#[test]
fn cancelling_midway_leaves_the_transcript_exactly_as_it_was() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-cancel";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r2", 1_000, 2_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);
    let before: Vec<_> = ["r1", "r2"].iter().map(|id| read_row(&db, id)).collect();

    request_cancel(mid);
    // A replay that would split the meeting in two and rename both halves, and
    // that ignores the cancel signal itself — so what is under test is the
    // caller stopping, not the fake being polite.
    let replay = ScriptedReplay {
        rows: vec![
            replayed("r1", "g1", Some("c1")),
            replayed("r2", "g2", Some("c2")),
        ],
        observe_cancel: false,
    };
    let outcome =
        run_rederivation(&db, mid, &replay).expect("a cancel is an outcome, not an error");
    clear_cancel(mid);

    assert_eq!(outcome.status, "cancelled");
    assert_eq!(outcome.rows_rewritten, 0);
    assert_eq!(
        before,
        ["r1", "r2"]
            .iter()
            .map(|id| read_row(&db, id))
            .collect::<Vec<_>>(),
        "not one column moved"
    );
}

/// Moving the session to trash mid-run stops it exactly like every other
/// background pass, and leaves the same nothing behind.
#[test]
fn trashing_the_session_midrun_stops_it_without_writing() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-cancel-trash";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r2", 1_000, 2_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);
    let before: Vec<_> = ["r1", "r2"].iter().map(|id| read_row(&db, id)).collect();

    struct TrashMidRun<'a>(&'a DbHandle, &'a str);
    impl SpeakerReplaySource for TrashMidRun<'_> {
        fn replay(
            &self,
            _request: &ReplayRequest<'_>,
            _cancelled: &dyn Fn() -> bool,
        ) -> Result<Vec<ReplayedRow>, RederiveError> {
            self.0.delete_meeting(self.1).unwrap();
            Ok(vec![
                replayed("r1", "g1", Some("c1")),
                replayed("r2", "g2", Some("c2")),
            ])
        }
    }

    let outcome = run_rederivation(&db, mid, &TrashMidRun(&db, mid)).expect("run");
    assert_eq!(outcome.status, "cancelled");
    assert_eq!(
        before,
        ["r1", "r2"]
            .iter()
            .map(|id| read_row(&db, id))
            .collect::<Vec<_>>(),
    );
}

/// A cancel is a distinct outcome from "nothing changed". Both leave the
/// transcript alone; only one of them means the engine had nothing to say.
#[test]
fn a_cancelled_run_is_not_reported_as_an_unchanged_one() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-cancel-vocabulary";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);

    let identical = || ScriptedReplay {
        rows: vec![replayed("r1", "g1", Some("c1"))],
        observe_cancel: false,
    };

    assert_eq!(
        run_rederivation(&db, mid, &identical())
            .expect("run")
            .status,
        "unchanged"
    );

    request_cancel(mid);
    let stopped = run_rederivation(&db, mid, &identical()).expect("run");
    clear_cancel(mid);
    assert_eq!(stopped.status, "cancelled");
}

/// Two runs can never race the same rows.
#[test]
fn a_second_request_for_the_same_meeting_is_refused_while_one_is_running() {
    let mid = "m-single-flight";
    let first = try_begin(mid).expect("the first run claims the meeting");
    assert!(try_begin(mid).is_none(), "the second request is refused");
    assert!(is_running(mid));
    drop(first);
    assert!(!is_running(mid), "the guard releases on every exit path");
    let again = try_begin(mid).expect("the meeting is free again");
    drop(again);
}

/// Claiming a meeting clears a stale cancel, so a cancel pressed after the last
/// run finished cannot kill the next one before it starts.
#[test]
fn starting_a_run_clears_a_stale_cancel() {
    let mid = "m-stale-cancel";
    request_cancel(mid);
    assert!(is_cancel_requested(mid));
    let guard = try_begin(mid).expect("claim");
    assert!(!is_cancel_requested(mid));
    drop(guard);
}

// ---------------------------------------------------------------------------
// AC1 — a fixed engine's result reaches a saved meeting
// ---------------------------------------------------------------------------

/// The whole point. A meeting stored as one merged turn owned by one voice; an
/// engine that now hears two people; the saved rows come out split and
/// separately owned, with a speaker row minted for the voice that had none.
#[test]
fn a_meeting_recorded_before_a_fix_shows_the_fixed_result() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-fixed";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 2_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r2", 2_000, 3_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);

    let replay = ScriptedReplay::new(vec![
        replayed("r1", "g1", Some("c1")),
        replayed("r2", "g2", Some("c2")),
    ]);
    let outcome = run_rederivation(&db, mid, &replay).expect("run");

    assert_eq!(outcome.status, "changed");
    assert_eq!(outcome.speakers_created, 1, "the second voice gets a row");

    let (owner_1, key_1, reason_1) = read_row(&db, "r1");
    let (owner_2, key_2, _) = read_row(&db, "r2");
    assert_ne!(key_1, key_2, "the merged turn is split");
    assert_ne!(owner_1, owner_2, "and the two halves have different owners");
    assert_eq!(reason_1.as_deref(), Some(REDERIVED_SPEAKER_REASON));
    assert_eq!(
        owner_1.as_deref(),
        Some(ids[0].as_str()),
        "the longer half keeps the reader's existing speaker row"
    );
    assert_eq!(
        db.get_speakers(mid).unwrap().len(),
        2,
        "the new speaker row is durable, not just planned"
    );
}

// ---------------------------------------------------------------------------
// row correspondence and blast radius
// ---------------------------------------------------------------------------

/// `already_committed_in` folds an exactly repeated final into the existing
/// buffer row, so a meeting with one duplicated stored line yields fewer
/// replayed rows than stored rows. Keying on the segment id — never zipping by
/// index — is what stops every later row's owner shifting by one.
#[test]
fn a_duplicated_stored_line_does_not_shift_every_later_rows_owner() {
    let stored = vec![
        segment("r1", 0, 1_000, Some("spk-a"), Some(&key('a')), None),
        segment("r2", 1_000, 2_000, Some("spk-a"), Some(&key('a')), None),
        segment("r3", 2_000, 3_000, Some("spk-b"), Some(&key('b')), None),
    ];
    // The replay folded r2 into r1, so it reports two rows for three.
    let replay = vec![
        replayed("r1", "g1", Some("c1")),
        replayed("r3", "g2", Some("c2")),
    ];
    let plan = plan_rederivation(
        &stored,
        &replay,
        &[speaker_row("spk-a", "S1"), speaker_row("spk-b", "S2")],
    );

    assert!(
        !plan
            .rewrites
            .iter()
            .any(|rewrite| rewrite.segment_id == "r2"),
        "a row the replay never reported is left alone rather than handed its \
         neighbour's answer"
    );
    assert!(
        plan.rewrites
            .iter()
            .find(|rewrite| rewrite.segment_id == "r3")
            .is_none_or(|rewrite| rewrite.speaker_id.as_deref() == Some("spk-b")),
        "r3 kept its own owner rather than inheriting r1's through an index slip"
    );
}

/// Every statement is scoped to the meeting asked for.
#[test]
fn a_rederivation_never_touches_another_meeting() {
    let db = DbHandle::open_in_memory().unwrap();
    let target = seed_meeting(&db, "m-target", &["S1"]);
    seed_rows(
        &db,
        "m-target",
        &[segment(
            "t1",
            0,
            1_000,
            Some(&target[0]),
            Some(&key('a')),
            None,
        )],
    );
    let bystander = seed_meeting(&db, "m-bystander", &["S1"]);
    seed_rows(
        &db,
        "m-bystander",
        &[segment(
            "b1",
            0,
            1_000,
            Some(&bystander[0]),
            Some(&key('a')),
            None,
        )],
    );
    let before = read_row(&db, "b1");

    let applied = db
        .apply_speaker_rederivation(
            "m-target",
            &[],
            &[],
            &[
                crate::db::SpeakerRederivationRewrite {
                    segment_id: "t1".to_string(),
                    speaker_id: Some("spk-z".to_string()),
                    turn_key: key('c'),
                },
                // A rewrite naming a row in another meeting: the in-transaction
                // re-read must reject the whole run rather than reach across.
                crate::db::SpeakerRederivationRewrite {
                    segment_id: "b1".to_string(),
                    speaker_id: Some("spk-z".to_string()),
                    turn_key: key('c'),
                },
            ],
        )
        .unwrap();

    assert!(applied.is_none(), "the cross-meeting run rolls back whole");
    assert_eq!(read_row(&db, "b1"), before, "the bystander is untouched");
    assert_eq!(
        read_row(&db, "t1"),
        (Some(target[0].clone()), Some(key('a')), None),
        "and so is the target, because nothing committed"
    );
}

/// The engine having no opinion about a row is not an opinion that nobody spoke
/// it. Clearing a name the reader can see would be a silent loss.
#[test]
fn a_row_the_engine_has_no_opinion_about_keeps_its_speaker() {
    let stored = vec![
        segment("r1", 0, 1_000, Some("spk-a"), Some(&key('a')), None),
        segment("r2", 1_000, 2_000, Some("spk-a"), Some(&key('a')), None),
    ];
    // Same voice throughout, but the turn splits, so both rows are rewritten.
    let replay = vec![replayed("r1", "g1", None), replayed("r2", "g2", Some("c1"))];
    let plan = plan_rederivation(&stored, &replay, &[speaker_row("spk-a", "S1")]);
    let r1 = plan
        .rewrites
        .iter()
        .find(|rewrite| rewrite.segment_id == "r1")
        .expect("r1 is rewritten because its boundary moved");
    assert_eq!(r1.speaker_id.as_deref(), Some("spk-a"));
}

// ---------------------------------------------------------------------------
// the list that must not drift
// ---------------------------------------------------------------------------

/// `AUTO_HEAL_REASONS` in the frontend is a hand-maintained allowlist that has
/// already drifted once. This is the same idea pointed the other way: collect
/// every literal the four row-reason writers are called with, and require each
/// one to either carry the `manual_` prefix or appear on an explicit
/// not-a-correction list.
///
/// A seventh manual reason added next year is then protected automatically; a
/// non-manual one added next year fails here until somebody decides which it is.
#[test]
fn manual_reason_prefix_covers_every_row_reason_writer() {
    /// Reasons written to `transcript_segment.speaker_update_reason` that are
    /// deliberately NOT the reader's own decision, and so are re-derivable.
    const NOT_A_CORRECTION: &[&str] = &[
        "speechmatics_live",
        "local_first_window",
        "acoustic_relabel_heal",
        "voice_library_wire_redirect",
        "voice_library_overlap_redirect",
        "print_overlap_consolidation",
        "voice_library_live",
        REDERIVED_SPEAKER_REASON,
        // Test-only reasons, kept explicit rather than pattern-matched away.
        "test_merge",
    ];
    const WRITERS: &[&str] = &[
        "assign_speaker_for_range",
        "assign_speaker_to_segment",
        "merge_meeting_speaker_into_target",
        "touch_segments_for_speaker",
    ];

    let mut literals: Vec<(String, String)> = Vec::new();
    // Reported relative to this crate's `src/`, never absolute: a failure here
    // gets pasted into tickets and run logs, and the owner's home directory has
    // no business travelling with it.
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read source tree") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            // This file names the writers in order to scan for them, so scanning
            // it would only ever find its own scanner.
            if path.to_string_lossy().contains("speaker_rederivation") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source file");
            for (number, line) in text.lines().enumerate() {
                if !WRITERS.iter().any(|writer| line.contains(writer)) {
                    continue;
                }
                for piece in line.split('"').skip(1).step_by(2) {
                    if piece.contains('_')
                        && piece
                            .chars()
                            .all(|character| character.is_ascii_lowercase() || character == '_')
                    {
                        let shown = path.strip_prefix(&root).unwrap_or(&path);
                        literals.push((
                            format!("src/{}:{}", shown.display(), number + 1),
                            piece.to_string(),
                        ));
                    }
                }
            }
        }
    }

    assert!(
        !literals.is_empty(),
        "the scan found no reason literals at all, so it is no longer checking anything"
    );
    for (site, literal) in literals {
        assert!(
            literal.starts_with(MANUAL_REASON_PREFIX)
                || NOT_A_CORRECTION.contains(&literal.as_str()),
            "`{literal}` (at {site}) is written to speaker_update_reason but is neither \
             prefixed `{MANUAL_REASON_PREFIX}` nor listed as not-a-correction. Decide which \
             it is: a reader's decision must carry the prefix, or a re-derivation will \
             overwrite it."
        );
    }
}

#[test]
fn is_manual_reason_reads_the_prefix_and_nothing_else() {
    for reason in [
        "manual_sentence_assign",
        "manual_sentence_assign_voice_profile",
        "manual_sentence_assign_new_name",
        "manual_sentence_reset",
        "manual_meeting_speaker_reassign",
        "manual_live",
    ] {
        assert!(is_manual_reason(Some(reason)), "{reason} is a correction");
    }
    for reason in [
        "local_first_window",
        "speechmatics_live",
        "acoustic_relabel_heal",
        REDERIVED_SPEAKER_REASON,
    ] {
        assert!(!is_manual_reason(Some(reason)), "{reason} is the engine's");
    }
    assert!(!is_manual_reason(None));
}

/// The frontend's `AUTO_HEAL_REASONS` drives the "auto-corrected" marker. If the
/// re-derivation reason ever joined it, the marker would fire on every row of
/// every re-derived meeting and stop meaning anything.
#[test]
fn a_rederived_row_is_not_marked_as_auto_corrected() {
    let transcript_ts = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../src/lib/transcript.ts")
        .canonicalize()
        .expect("locate the renderer's reason set");
    let text = std::fs::read_to_string(transcript_ts).expect("read transcript.ts");
    let start = text
        .find("AUTO_HEAL_REASONS")
        .expect("AUTO_HEAL_REASONS still exists");
    let end = text[start..].find("]);").expect("the set is closed") + start;
    assert!(
        !text[start..end].contains(REDERIVED_SPEAKER_REASON),
        "`{REDERIVED_SPEAKER_REASON}` must stay out of AUTO_HEAL_REASONS"
    );
}

// ---------------------------------------------------------------------------
// LUM-0245 — a re-derivation must be able to recognise enrolled voices
// ---------------------------------------------------------------------------

/// The defect: `EngineReplay` was handed only the audio and the stored finals,
/// so the throwaway buffer it builds had ZERO enrolled candidates. Every
/// cluster came back anonymous, `acoustic_library_match_iter` returned
/// `NoEvidence` for all of them, and re-deriving a saved meeting could produce
/// `Speaker 1`, `Speaker 2`, … and nothing else — however plainly the audio
/// matched somebody in the library. The live session has always seeded this
/// (`ipc/transcription.rs::seed_acoustic_voice_library`); the replay claims to
/// be "the current engine" and was missing the library that engine depends on.
#[test]
fn a_rederivation_is_handed_the_enrolled_voice_library() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-library";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);

    let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
    db.save_voice_profile_acoustic_embedding(
        &profile,
        &[1.0, 0.0, 0.0, 0.0],
        crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
        4,
    )
    .expect("embedding");

    let replay = CapturingReplay::new();
    let _ = run_rederivation(&db, mid, &replay);

    let embeddings = replay.seen_embeddings.lock().unwrap().clone();
    let names = replay.seen_names.lock().unwrap().clone();
    assert_eq!(
        embeddings.len(),
        1,
        "the replay must receive the enrolled library, or it can never print a real name"
    );
    assert_eq!(embeddings[0].0, profile);
    assert_eq!(names.len(), 1);
    assert_eq!(names[0].1, "Ada");
}

#[test]
fn a_speaker_the_reader_renamed_reaches_the_replay() {
    // LUM-0324: a rename marks the speaker row, not its lines, so the replay is told which
    // speakers the reader named.
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-renamed";
    let ids = seed_meeting(&db, mid, &["S1", "S2"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), None, None),
            segment("r2", 1_000, 2_000, Some(&ids[1]), None, None),
        ],
    );
    let _audio = with_audio(&db, mid);
    db.update_speaker_name(&ids[1], "Synthetic B")
        .expect("rename");

    let replay = CapturingReplay::new();
    let _ = run_rederivation(&db, mid, &replay);

    assert_eq!(
        *replay.seen_reader_named.lock().unwrap(),
        vec![ids[1].clone()]
    );
}

#[test]
fn failed_negative_read_does_not_publish_positive_saved_authority() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-negative-failure";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment("r1", 0, 1_000, Some(&ids[0]), None, None)],
    );
    let _audio = with_audio(&db, mid);
    let profile = db.upsert_voice_profile_by_name("Synthetic A").unwrap();
    db.save_voice_profile_acoustic_embedding(
        &profile,
        &[1.0, 0.0, 0.0, 0.0],
        crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
        2,
    )
    .unwrap();
    db.with_test_conn(|conn| {
        conn.execute_batch("DROP TABLE voice_profile_negative_embedding")
            .unwrap();
    });
    let replay = CapturingReplay::new();
    // The reviewed saved path fails closed: an incomplete snapshot is refused
    // before replay, so no positive-only authority can reach it.
    let error = run_rederivation(&db, mid, &replay).unwrap_err();
    assert_eq!(error.code, "voice_library_unavailable");
    assert!(replay.seen_embeddings.lock().unwrap().is_empty());
    assert!(replay.seen_names.lock().unwrap().is_empty());
}

/// A library stored under a DIFFERENT embedding model is not comparable to
/// today's centroids, and handing it over would invite exactly the silent
/// cross-model comparison `EMBEDDING_MODEL_TAG` exists to prevent.
#[test]
fn a_rederivation_ignores_a_library_from_another_embedding_model() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-stale-tag";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);

    let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");
    db.save_voice_profile_acoustic_embedding(
        &profile,
        &[1.0, 0.0, 0.0, 0.0],
        "some-older-model",
        4,
    )
    .expect("embedding");

    let replay = CapturingReplay::new();
    let _ = run_rederivation(&db, mid, &replay);

    assert!(
        replay.seen_embeddings.lock().unwrap().is_empty(),
        "a library from another model must not be handed to the replay"
    );
}

// ---------------------------------------------------------------------------
// LUM-0245 — a recognised cluster is created AS that person
// ---------------------------------------------------------------------------

/// Measured end to end across five real recordings, the named-speaker count was
/// IDENTICAL before and after every re-derivation. The engine was recognising
/// people and the plan was discarding the verdict: `ReplayedRow` carried only a
/// bare cluster id, `new_speakers` carried only `(id, label)`, and the INSERT
/// hard-coded `name = NULL, voice_profile_id = NULL, match_source = 'unknown'`.
/// So a cluster the engine had matched to an enrolled voice was minted as
/// another anonymous `S<n>` and rendered as "Speaker N".
#[test]
fn a_cluster_the_engine_recognised_is_created_under_that_persons_name() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-names-new";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[
            segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
            segment("r2", 1_000, 2_000, Some(&ids[0]), Some(&key('a')), None),
        ],
    );
    let _audio = with_audio(&db, mid);
    let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");

    // The engine hears a second voice it has no row for, and recognises it.
    let replay = ScriptedReplay::new(vec![
        replayed("r1", "g1", Some("c1")),
        replayed_recognised("r2", "g2", "c2", "Ada", &profile),
    ]);
    let outcome = run_rederivation(&db, mid, &replay).expect("run");
    assert_eq!(outcome.status, "changed");
    assert_eq!(outcome.speakers_created, 1);

    let created = db
        .get_speakers(mid)
        .expect("speakers")
        .into_iter()
        .find(|s| !ids.contains(&s.id))
        .expect("the new speaker");
    assert_eq!(created.name.as_deref(), Some("Ada"));
    assert_eq!(created.voice_profile_id.as_deref(), Some(profile.as_str()));
    assert_eq!(created.match_source, "voice_library");
}

/// The safety property, stated as what it actually protects. LUM-0224 AC2 is
/// "a row the reader corrected by hand keeps their correction" — so a speaker
/// row somebody has NAMED, or linked to a profile, or asserted manually, is
/// never renamed or relinked, however confident the engine is. A row that has
/// never carried a name has no correction to protect, and AC1 requires it to be
/// able to show the fixed result.
#[test]
fn a_rederivation_never_overwrites_a_name_somebody_already_gave() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-no-rename";
    let ids = seed_meeting(&db, mid, &["S1"]);
    db.update_speaker_name(&ids[0], "Bernard").expect("named");
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);
    let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");

    // The engine is certain this cluster is Ada. Bernard is the reader's word.
    let replay = ScriptedReplay::new(vec![replayed_recognised("r1", "g1", "c1", "Ada", &profile)]);
    let _ = run_rederivation(&db, mid, &replay);

    let after = db.get_speakers(mid).expect("speakers");
    let original = after.iter().find(|s| s.id == ids[0]).expect("speaker");
    assert_eq!(original.name.as_deref(), Some("Bernard"));
    assert_eq!(original.voice_profile_id, None);
}

/// And the other half: a row nobody ever named DOES take the engine's verdict,
/// which is what makes LUM-0224 AC1 — "shows the fixed result" — true at all.
/// Measured before this, the named speaker count was identical before and after
/// every re-derivation of five real recordings.
#[test]
fn a_row_nobody_ever_named_takes_the_engines_verdict() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "m-rederive-names-existing";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);
    let profile = db.upsert_voice_profile_by_name("Ada").expect("profile");

    let replay = ScriptedReplay::new(vec![replayed_recognised("r1", "g1", "c1", "Ada", &profile)]);
    let _ = run_rederivation(&db, mid, &replay);

    let after = db.get_speakers(mid).expect("speakers");
    let original = after.iter().find(|s| s.id == ids[0]).expect("speaker");
    assert_eq!(original.name.as_deref(), Some("Ada"));
    assert_eq!(original.voice_profile_id.as_deref(), Some(profile.as_str()));
    assert_eq!(original.match_source, "voice_library");
}

// ---------------------------------------------------------------------------
// LUM-0245 — end-to-end re-derivation against a copy of a real database
// ---------------------------------------------------------------------------

/// The one number this work otherwise lacks: what a reader's transcript looks
/// like BEFORE and AFTER a re-derivation through the current engine.
///
/// Everything else measures a component. This runs the whole shipped path —
/// `run_rederivation` with the real `EngineReplay`, the real audio, the real
/// library, and the real write-back — and counts the rows a reader would see
/// as "Unknown speaker" on each side.
///
/// It runs against a COPY of the database, made by the caller, so the real one
/// is never touched. `#[ignore]`d and driven by env vars because it needs local
/// private data and an on-disk recording; it prints no transcript text and no
/// names.
///
/// ```text
/// cp ~/.lumen/lumen.db /tmp/probe.db
/// LUMEN_REDERIVE_DB=/tmp/probe.db LUMEN_REDERIVE_MEETING=<prefix> \
///   cargo test -p lumen --bin lumen speaker_rederivation::tests::rederiving_a_real_meeting \
///   -- --ignored --nocapture
/// ```
#[test]
#[ignore]
fn rederiving_a_real_meeting_changes_what_the_reader_sees() {
    let Ok(db_path) = std::env::var("LUMEN_REDERIVE_DB") else {
        println!("set LUMEN_REDERIVE_DB to a COPY of a database, never the real one");
        return;
    };
    let prefix = std::env::var("LUMEN_REDERIVE_MEETING").unwrap_or_default();
    let db = DbHandle::open_at(std::path::PathBuf::from(&db_path)).expect("open db copy");

    let meeting_id: String = {
        let all = db.list_meetings().expect("meetings");
        all.into_iter()
            .find(|m| m.id.starts_with(&prefix))
            .map(|m| m.id)
            .expect("meeting not found")
    };

    let roster = |db: &DbHandle| -> (usize, usize, usize) {
        let rows = db.get_transcript_segments(&meeting_id).expect("segments");
        let speakers = db.get_speakers(&meeting_id).expect("speakers");
        let owned: std::collections::HashMap<&str, usize> = rows
            .iter()
            .filter_map(|r| r.speaker_id.as_deref())
            .fold(std::collections::HashMap::new(), |mut acc, id| {
                *acc.entry(id).or_insert(0) += 1;
                acc
            });
        let empty = speakers
            .iter()
            .filter(|s| owned.get(s.id.as_str()).copied().unwrap_or(0) == 0)
            .count();
        let tiny = speakers
            .iter()
            .filter(|s| (1..=2).contains(&owned.get(s.id.as_str()).copied().unwrap_or(0)))
            .count();
        (speakers.len(), empty, tiny)
    };

    let unknown_rows = |db: &DbHandle| -> (usize, usize) {
        let rows = db.get_transcript_segments(&meeting_id).expect("segments");
        let speakers = db.get_speakers(&meeting_id).expect("speakers");
        let named: std::collections::HashSet<String> = speakers
            .iter()
            .filter(|s| s.name.as_ref().is_some_and(|n| !n.trim().is_empty()))
            .map(|s| s.id.clone())
            .collect();
        let unknown = rows
            .iter()
            .filter(|r| {
                r.speaker_id
                    .as_ref()
                    .is_none_or(|id| !named.contains(id.as_str()))
            })
            .count();
        (rows.len(), unknown)
    };

    let (total_before, unknown_before) = unknown_rows(&db);
    let named_speakers_before = db
        .get_speakers(&meeting_id)
        .expect("speakers")
        .iter()
        .filter(|s| s.name.as_ref().is_some_and(|n| !n.trim().is_empty()))
        .count();

    let (roster_before, empty_before, tiny_before) = roster(&db);
    println!(
        "BEFORE  rows {total_before}  unknown {unknown_before} ({:.1}%)  named speakers {named_speakers_before}  roster {roster_before} (empty {empty_before}, 1-2 rows {tiny_before})",
        100.0 * unknown_before as f32 / total_before.max(1) as f32
    );

    // Look inside the replay before the plan touches it: how many enrolled
    // voices reached the engine, and how many clusters it actually recognised.
    {
        let tag = crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG;
        let lib = db
            .get_voice_profile_acoustic_embeddings(tag)
            .unwrap_or_default();
        println!("library visible to the run: {} profile(s)", lib.len());
        let stored = db.get_transcript_segments(&meeting_id).expect("segments");
        let audio = crate::speaker_rederivation::resolve_audio(&db, &meeting_id).expect("audio");
        let names: Vec<(String, String)> =
            lib.iter().map(|(i, n, _)| (i.clone(), n.clone())).collect();
        let embs: Vec<(String, Vec<f32>)> = lib.into_iter().map(|(i, _, e)| (i, e)).collect();
        let rows = crate::speaker_rederivation::engine_replay::EngineReplay
            .replay(
                &ReplayRequest {
                    meeting_id: &meeting_id,
                    audio_path: audio,
                    finals: &stored,
                    profile_embeddings: embs,
                    profile_names: names,
                    profile_negatives: Vec::new(),
                    reader_named_speakers: Vec::new(),
                },
                &|| false,
            )
            .expect("replay");
        let recognised = rows.iter().filter(|r| r.recognised_name.is_some()).count();
        let clusters: std::collections::HashSet<&str> = rows
            .iter()
            .filter_map(|r| r.cluster_id.as_deref())
            .collect();
        let named_clusters: std::collections::HashSet<&str> = rows
            .iter()
            .filter(|r| r.recognised_name.is_some())
            .filter_map(|r| r.cluster_id.as_deref())
            .collect();
        let no_opinion = rows.iter().filter(|r| r.cluster_id.is_none()).count();
        // How the replay's own attribution is distributed across its clusters.
        let mut per_cluster: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for r in rows.iter().filter_map(|r| r.cluster_id.as_deref()) {
            *per_cluster.entry(r).or_insert(0) += 1;
        }
        let mut sizes: Vec<usize> = per_cluster.values().copied().collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        println!(
            "replay: {} rows, {} clusters, {} rows recognised across {} cluster(s)",
            rows.len(),
            clusters.len(),
            recognised,
            named_clusters.len()
        );
        println!(
            "replay attribution: {} rows attributed, {} rows NO OPINION ({:.1}%); cluster sizes {:?}",
            rows.len() - no_opinion,
            no_opinion,
            100.0 * no_opinion as f32 / rows.len().max(1) as f32,
            sizes
        );
    }

    let started = std::time::Instant::now();
    let outcome = run_rederivation(
        &db,
        &meeting_id,
        &crate::speaker_rederivation::engine_replay::EngineReplay,
    )
    .expect("rederivation");
    println!(
        "run: status {} examined {} rewritten {} protected {} speakers_created {} in {:.1}s",
        outcome.status,
        outcome.rows_examined,
        outcome.rows_rewritten,
        outcome.rows_protected,
        outcome.speakers_created,
        started.elapsed().as_secs_f32()
    );

    let (total_after, unknown_after) = unknown_rows(&db);
    let named_speakers_after = db
        .get_speakers(&meeting_id)
        .expect("speakers")
        .iter()
        .filter(|s| s.name.as_ref().is_some_and(|n| !n.trim().is_empty()))
        .count();
    let (roster_after, empty_after, tiny_after) = roster(&db);
    println!(
        "AFTER   rows {total_after}  unknown {unknown_after} ({:.1}%)  named speakers {named_speakers_after}  roster {roster_after} (empty {empty_after}, 1-2 rows {tiny_after})",
        100.0 * unknown_after as f32 / total_after.max(1) as f32
    );
}

#[test]
fn explicit_replay_refusal_leaves_saved_rows_and_speakers_unchanged() {
    for code in [
        "cancelled",
        crate::speaker_engine::row_attribution::ATTRIBUTION_LIMIT,
    ] {
        let db = DbHandle::open_in_memory().unwrap();
        let mid = format!("synthetic-refusal-{code}");
        let ids = seed_meeting(&db, &mid, &["S1"]);
        seed_rows(
            &db,
            &mid,
            &[
                segment("r1", 0, 1_000, Some(&ids[0]), Some(&key('a')), None),
                segment(
                    "r2",
                    1_000,
                    2_000,
                    Some(&ids[0]),
                    Some(&key('a')),
                    Some("manual_sentence_assign"),
                ),
            ],
        );
        let _audio = with_audio(&db, &mid);
        let before_rows = serde_json::to_value(db.get_transcript_segments(&mid).unwrap()).unwrap();
        let before_speakers = serde_json::to_value(db.get_speakers(&mid).unwrap()).unwrap();
        assert_eq!(
            run_rederivation(&db, &mid, &FailingReplay(code))
                .unwrap_err()
                .code,
            code
        );
        assert_eq!(
            serde_json::to_value(db.get_transcript_segments(&mid).unwrap()).unwrap(),
            before_rows
        );
        assert_eq!(
            serde_json::to_value(db.get_speakers(&mid).unwrap()).unwrap(),
            before_speakers
        );
    }
}

#[test]
fn an_explicit_negative_without_a_cluster_clears_only_the_rejected_automatic_owner() {
    let stored = vec![
        segment("r1", 0, 1_000, Some("speaker-a"), Some(&key('a')), None),
        segment(
            "r2",
            1_000,
            2_000,
            Some("speaker-a"),
            Some(&key('b')),
            Some("manual_sentence_assign"),
        ),
        segment("r3", 2_000, 3_000, Some("speaker-a"), Some(&key('c')), None),
    ];
    let mut speaker = speaker_row("speaker-a", "S1");
    speaker.voice_profile_id = Some("profile-a".into());
    let mut replay: Vec<_> = (1..=3)
        .map(|i| replayed(&format!("r{i}"), &format!("g{i}"), None))
        .collect();
    replay[0].rejected_profile_ids.push("profile-a".into());
    replay[1].rejected_profile_ids.push("profile-a".into());
    let plan = plan_rederivation(&stored, &replay, &[speaker]);
    assert_eq!(plan.rewrites.len(), 1);
    assert_eq!(plan.rewrites[0].segment_id, "r1");
    assert_eq!(plan.rewrites[0].speaker_id, None);
    assert_eq!(plan.protected_rows, 1);
}

#[test]
fn incomplete_library_snapshot_never_reaches_replay_or_changes_saved_data() {
    let db = DbHandle::open_in_memory().unwrap();
    let mid = "synthetic-incomplete-library";
    let ids = seed_meeting(&db, mid, &["S1"]);
    seed_rows(
        &db,
        mid,
        &[segment(
            "r1",
            0,
            1_000,
            Some(&ids[0]),
            Some(&key('a')),
            None,
        )],
    );
    let _audio = with_audio(&db, mid);
    let profile = db
        .upsert_voice_profile_by_name("Synthetic positive")
        .unwrap();
    db.save_voice_profile_acoustic_embedding(
        &profile,
        &[1.0, 0.0],
        crate::speaker_engine::embedder::EMBEDDING_MODEL_TAG,
        2,
    )
    .unwrap();
    let before_rows = serde_json::to_value(db.get_transcript_segments(mid).unwrap()).unwrap();
    let before_speakers = serde_json::to_value(db.get_speakers(mid).unwrap()).unwrap();
    db.with_test_conn(|conn| {
        conn.execute("DROP TABLE voice_profile_negative_embedding", [])
            .unwrap();
    });
    // Delivering positives after a negative lookup failure reaches this source
    // and yields a different error code, failing the regression.
    let result = run_rederivation(&db, mid, &FailingReplay("replay_should_not_run"));
    assert_eq!(result.unwrap_err().code, "voice_library_unavailable");
    assert_eq!(
        serde_json::to_value(db.get_transcript_segments(mid).unwrap()).unwrap(),
        before_rows
    );
    assert_eq!(
        serde_json::to_value(db.get_speakers(mid).unwrap()).unwrap(),
        before_speakers
    );
}
