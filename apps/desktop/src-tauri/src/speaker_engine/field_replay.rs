//! Field-replay bench (LUM-0245) — why a known voice does not get named.
//!
//! Every other gate in this repository measures the speaker engine on public
//! labelled corpora (LibriSpeech, AMI) or on registered vendor captures. Those
//! legs kept passing while real field meetings kept failing, so they were
//! measuring the wrong condition. This bench measures the failing condition
//! directly: it replays a locally recorded meeting through the exact production
//! embedder, against the local enrolled voice library, and prints — per recorded
//! cluster — whether a library name was reachable at all under today's gates.
//!
//! It is `#[ignore]`d and reads private local data (a local SQLite database and
//! local meeting audio). It prints NO transcript text and NO profile names, only
//! ids truncated to 6 characters, durations, and cosines. Nothing it prints may
//! be committed.
//!
//! ```text
//! LUMEN_REPLAY_MEETING=<meeting-id-prefix> \
//!   cargo test -p lumen speaker_engine::field_replay -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::path::PathBuf;

use super::der_eval::load_16k;
use super::embedder::{self, SpeakerEmbedder, MAX_EMBED_SAMPLES, MIN_EMBED_SAMPLES};
use super::gates;
use super::SpeakerEngine;

const SR: usize = 16_000;

fn l2(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        for x in v.iter_mut() {
            *x /= n;
        }
    }
}

fn db_path() -> PathBuf {
    std::env::var("LUMEN_REPLAY_DB")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".lumen")
                .join("lumen.db")
        })
}

/// Locate the meeting's recording under `~/.lumen/tmp/<meeting_id>_*.wav`.
fn find_wav(meeting_id: &str) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("LUMEN_REPLAY_WAV") {
        return Some(PathBuf::from(p));
    }
    let dir = PathBuf::from(std::env::var("HOME").ok()?)
        .join(".lumen")
        .join("tmp");
    let mut best: Option<(u64, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if name.starts_with(meeting_id) && name.ends_with(".wav") {
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().is_none_or(|(b, _)| len > *b) {
                best = Some((len, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

struct ClusterRow {
    id: String,
    label: String,
    profile: Option<String>,
    source: String,
    segs: Vec<(usize, usize)>, // sample indices @16k
    speech_s: f32,
}

#[test]
#[ignore]
fn field_meeting_library_reachability() {
    let Ok(list) = std::env::var("LUMEN_REPLAY_MEETING") else {
        println!("set LUMEN_REPLAY_MEETING=<meeting-id-prefix>[,<prefix>...] to run this bench");
        return;
    };
    for prefix in list
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        println!("\n\n################ meeting {prefix} ################");
        analyze(&prefix);
    }
}

fn analyze(prefix: &str) {
    let prefix = prefix.to_string();
    let conn = rusqlite::Connection::open_with_flags(
        db_path(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .expect("open local db read-only");

    let meeting_id: String = conn
        .query_row(
            "SELECT id FROM meeting WHERE id LIKE ?1 || '%' AND deleted_at IS NULL LIMIT 1",
            [&prefix],
            |r| r.get(0),
        )
        .expect("meeting not found");

    // ---- library -------------------------------------------------------
    let mut lib: Vec<(String, Vec<f32>)> = conn
        .prepare(
            "SELECT id, acoustic_embedding FROM voice_profile \
             WHERE deleted_at IS NULL AND acoustic_embedding IS NOT NULL \
               AND acoustic_embedding_model = ?1",
        )
        .unwrap()
        .query_map([embedder::EMBEDDING_MODEL_TAG], |r| {
            let id: String = r.get(0)?;
            let blob: Vec<u8> = r.get(1)?;
            Ok((id, blob))
        })
        .unwrap()
        .flatten()
        .map(|(id, blob)| {
            let mut v: Vec<f32> = blob
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            l2(&mut v);
            (id, v)
        })
        .collect();
    lib.sort_by(|a, b| a.0.cmp(&b.0));
    println!("library profiles: {}", lib.len());

    // ---- clusters + segments -------------------------------------------
    let mut clusters: HashMap<String, ClusterRow> = conn
        .prepare(
            "SELECT id, label, voice_profile_id, match_source FROM speaker \
             WHERE meeting_id = ?1 AND deleted_at IS NULL",
        )
        .unwrap()
        .query_map([&meeting_id], |r| {
            Ok(ClusterRow {
                id: r.get(0)?,
                label: r.get(1)?,
                profile: r.get(2)?,
                source: r.get(3)?,
                segs: Vec::new(),
                speech_s: 0.0,
            })
        })
        .unwrap()
        .flatten()
        .map(|c| (c.id.clone(), c))
        .collect();

    let mut rows = conn
        .prepare(
            "SELECT speaker_id, start_ms, end_ms FROM transcript_segment \
             WHERE meeting_id = ?1 AND deleted_at IS NULL AND speaker_id IS NOT NULL \
             ORDER BY start_ms",
        )
        .unwrap();
    let mut n_seg = 0usize;
    for (sid, a_ms, b_ms) in rows
        .query_map([&meeting_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .unwrap()
        .flatten()
    {
        if let Some(c) = clusters.get_mut(&sid) {
            let a = (a_ms.max(0) as usize) * SR / 1000;
            let b = (b_ms.max(0) as usize) * SR / 1000;
            if b > a {
                c.speech_s += (b - a) as f32 / SR as f32;
                c.segs.push((a, b));
                n_seg += 1;
            }
        }
    }
    println!(
        "meeting {} — clusters {} segments {n_seg}",
        &meeting_id[..8],
        clusters.len()
    );

    // ---- audio ---------------------------------------------------------
    let wav = find_wav(&meeting_id).expect("meeting wav not found under ~/.lumen/tmp");
    println!("wav: {}", wav.file_name().unwrap().to_string_lossy());
    let pcm = load_16k(&wav).expect("decode wav");
    println!(
        "pcm 16k samples {} ({:.1} s)",
        pcm.len(),
        pcm.len() as f32 / SR as f32
    );

    let model = embedder::ensure_embedding_model_available().expect("embedding model");
    let emb = SpeakerEmbedder::load(&model).expect("load embedder");

    // ---- per cluster: build every centroid first ------------------------
    let mut ordered: Vec<&ClusterRow> = clusters.values().collect();
    ordered.sort_by(|a, b| b.speech_s.partial_cmp(&a.speech_s).unwrap());

    struct Built {
        label: String,
        source: String,
        profile: Option<String>,
        speech_s: f32,
        segs: usize,
        spans: Vec<(usize, usize)>,
        turns: u32,
        centroid: Vec<f32>,
    }
    let mut built: Vec<Built> = Vec::new();
    for c in &ordered {
        let mut centroid: Vec<f32> = Vec::new();
        let mut turns = 0u32;
        for &(a, b) in &c.segs {
            let b = b.min(pcm.len());
            if b <= a || b - a < MIN_EMBED_SAMPLES {
                continue;
            }
            let slice = if b - a > MAX_EMBED_SAMPLES {
                &pcm[b - MAX_EMBED_SAMPLES..b]
            } else {
                &pcm[a..b]
            };
            if let Ok(Some(mut e)) = emb.embed_turn_16k(slice) {
                l2(&mut e);
                if centroid.is_empty() {
                    centroid = e;
                } else {
                    let n = turns as f32;
                    for (acc, x) in centroid.iter_mut().zip(e.iter()) {
                        *acc = (*acc * n + *x) / (n + 1.0);
                    }
                    l2(&mut centroid);
                }
                turns += 1;
            }
        }
        built.push(Built {
            label: c.label.clone(),
            source: c.source.clone(),
            profile: c.profile.clone(),
            speech_s: c.speech_s,
            segs: c.segs.len(),
            spans: c.segs.clone(),
            turns,
            centroid,
        });
    }

    // Cohort-normalised library score: the library IS the impostor cohort.
    // z = (best - mean(all others)) / std(all others). Scale-free, so it does
    // not depend on the room, the microphone, or the roster size.
    let score_lib = |centroid: &[f32]| -> (f32, String, f32, f32, f32) {
        let mut sims: Vec<(f32, &str)> = lib
            .iter()
            .map(|(pid, v)| (gates::cosine_similarity(centroid, v), pid.as_str()))
            .collect();
        sims.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        let best = sims[0];
        let runner = sims.get(1).map(|x| x.0).unwrap_or(-1.0);
        let rest: Vec<f32> = sims[1..].iter().map(|x| x.0).collect();
        let mean = rest.iter().sum::<f32>() / rest.len().max(1) as f32;
        let var =
            rest.iter().map(|s| (s - mean) * (s - mean)).sum::<f32>() / rest.len().max(1) as f32;
        let sd = var.sqrt().max(1e-6);
        let z = (best.0 - mean) / sd;
        (best.0, best.1.to_string(), runner, z, mean)
    };

    println!(
        "\n{:<5} {:>7} {:>6} {:>6} {:>7} {:>7} {:>7} {:>7}  {:<14} {}",
        "label",
        "speech",
        "segs",
        "turns",
        "cos",
        "runner",
        "margin",
        "Z_LIB",
        "source",
        "verdict@now"
    );
    println!("{}", "-".repeat(104));

    let mut named_truth: Vec<(String, f32, f32)> = Vec::new();
    let mut zrows: Vec<(String, f32, f32, f32, bool, f32)> = Vec::new();

    for b in &built {
        if b.centroid.is_empty() {
            println!(
                "{:<5} {:>6.1}s {:>6} {:>6} {:>7} {:>7} {:>7} {:>7}  {:<14} NO EMBEDDING (< 1.2 s)",
                b.label, b.speech_s, b.segs, 0, "-", "-", "-", "-", b.source
            );
            continue;
        }
        let (best, best_pid, runner, z, _mean) = score_lib(&b.centroid);
        let margin = best - runner;
        let floor = if b.turns < gates::MIN_EMBEDDING_OBSERVATIONS_FOR_AUTHORITY {
            gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
                .max(gates::MIN_ACOUSTIC_COSINE_FOR_SINGLE_OBS_MATCH)
        } else {
            gates::MIN_ACOUSTIC_COSINE_FOR_MATCH
        };
        let names_now = best >= floor && margin >= gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN;
        let verdict = if names_now {
            format!("NAME {}", &best_pid[..6])
        } else if best < floor {
            format!("unknown (cos {best:.2} < floor {floor:.2})")
        } else {
            format!("unknown (margin {margin:.3})")
        };
        println!(
            "{:<5} {:>6.1}s {:>6} {:>6} {:>7.3} {:>7.3} {:>7.3} {:>7.2}  {:<14} {}",
            b.label, b.speech_s, b.segs, b.turns, best, runner, margin, z, b.source, verdict
        );
        zrows.push((b.label.clone(), best, margin, z, names_now, b.speech_s));
        if let Some(p) = &b.profile {
            let cos_truth = lib
                .iter()
                .find(|(id, _)| id == p)
                .map(|(_, v)| gates::cosine_similarity(&b.centroid, v))
                .unwrap_or(f32::NAN);
            let agrees = if *p == best_pid { 1.0 } else { 0.0 };
            named_truth.push((b.label.clone(), cos_truth, agrees));
        }
    }

    println!("\n=== A. Names the PRODUCTION run attached, re-checked against the audio ===");
    println!("   (cos_own = this cluster's own centroid vs the profile it was named with)");
    for (l, c, agrees) in &named_truth {
        let flag = if *c < gates::MIN_ACOUSTIC_COSINE_FOR_MATCH {
            "  <-- WRONG NAME: its own audio refutes it"
        } else if *agrees < 0.5 {
            "  <-- disagrees with today's best match"
        } else {
            ""
        };
        println!("  {l:<5} cos_own = {c:.3}{flag}");
    }

    println!("\n=== B. Cohort-normalised score (library as its own impostor cohort) ===");
    println!("   Z_LIB separates: a real match sits far above the roster's own noise floor.");
    zrows.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap());
    for (l, best, margin, z, now, s) in &zrows {
        println!(
            "  {l:<5} speech {s:>6.1}s  cos {best:.3} margin {margin:.3}  Z {z:>5.2}   today={}",
            if *now { "NAMED" } else { "unknown" }
        );
    }

    // ---- C. In-meeting anchors: does a fragment match a CONFIDENT in-meeting
    // voice better than it matches the enrolled library? Same room, same mic,
    // same session — the enrolled centroid is a different acoustic condition.
    println!("\n=== C. In-meeting anchor test (domain-adapted matching) ===");
    let anchors: Vec<&Built> = built
        .iter()
        .filter(|b| b.turns >= 10 && !b.centroid.is_empty())
        .collect();
    println!(
        "   anchors (>= 10 turns): {}",
        anchors
            .iter()
            .map(|a| a.label.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );
    for b in &built {
        if b.centroid.is_empty() || b.turns >= 10 {
            continue;
        }
        let mut sims: Vec<(f32, &str)> = anchors
            .iter()
            .map(|a| {
                (
                    gates::cosine_similarity(&b.centroid, &a.centroid),
                    a.label.as_str(),
                )
            })
            .collect();
        sims.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let (lib_best, _, _, lib_z, _) = score_lib(&b.centroid);
        let top = sims[0];
        let second = sims.get(1).map(|x| x.0).unwrap_or(-1.0);
        let rest: Vec<f32> = sims[1..].iter().map(|x| x.0).collect();
        let amean = rest.iter().sum::<f32>() / rest.len().max(1) as f32;
        let avar =
            rest.iter().map(|s| (s - amean) * (s - amean)).sum::<f32>() / rest.len().max(1) as f32;
        let az = (top.0 - amean) / avar.sqrt().max(1e-6);
        println!(
            "  {:<5} speech {:>5.1}s  anchor {} cos {:.3} margin {:.3} Z_ANCHOR {:>5.2}   | library cos {:.3} Z_LIB {:.2}",
            b.label,
            b.speech_s,
            top.1,
            top.0,
            top.0 - second,
            az,
            lib_best,
            lib_z
        );
    }

    // ---- D. PROPOSED unified rule -----------------------------------------
    // One question instead of three: among everyone we know about — enrolled
    // profiles AND voices already established in this room — who does this
    // cluster sound like, and is that decisively above the candidate's own
    // noise floor? A profile winner is a NAME; an in-meeting winner is a MERGE
    // (which fixes the over-split and inherits whatever name that voice has).
    #[derive(Clone, PartialEq)]
    enum Cand {
        Profile(String),
        Anchor(String),
    }
    let anchor_set: Vec<&Built> = built
        .iter()
        .filter(|b| b.turns >= 10 && !b.centroid.is_empty())
        .collect();

    let lib_sim = |a: &str, b: &str| -> f32 {
        let va = lib.iter().find(|(id, _)| id == a).map(|(_, v)| v);
        let vb = lib.iter().find(|(id, _)| id == b).map(|(_, v)| v);
        match (va, vb) {
            (Some(x), Some(y)) => gates::cosine_similarity(x, y),
            _ => 0.0,
        }
    };

    let decide = |b: &Built, zmin: f32| -> (Option<Cand>, f32, f32, bool) {
        let mut sims: Vec<(f32, Cand)> = lib
            .iter()
            .map(|(pid, v)| {
                (
                    gates::cosine_similarity(&b.centroid, v),
                    Cand::Profile(pid.clone()),
                )
            })
            .collect();
        for a in &anchor_set {
            if a.label == b.label {
                continue;
            }
            sims.push((
                gates::cosine_similarity(&b.centroid, &a.centroid),
                Cand::Anchor(a.label.clone()),
            ));
        }
        sims.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let (best_cos, best) = (sims[0].0, sims[0].1.clone());
        let runner = sims.get(1).map(|x| x.0).unwrap_or(-1.0);
        let others: Vec<f32> = sims[1..].iter().map(|x| x.0).collect();
        let z = gates::cohort_z_score(best_cos, &others).unwrap_or(f32::NAN);
        // Same-identity exemption. The runner-up margin exists to refuse a
        // choice between two DIFFERENT people. When both candidates resolve to
        // the same person there is no such choice to refuse, and refusing is
        // how a real speaker becomes permanently unnameable. Three shapes:
        //   - two enrolled profiles that are each other's near-duplicate
        //     (one voice enrolled twice — measured at cosine 0.972 here);
        //   - an enrolled profile and the in-meeting voice already carrying it;
        //   - two in-meeting voices already carrying the same profile.
        let ident = |c: &Cand| -> Option<String> {
            match c {
                Cand::Profile(p) => Some(p.clone()),
                Cand::Anchor(l) => anchor_set
                    .iter()
                    .find(|a| &a.label == l)
                    .and_then(|a| a.profile.clone()),
            }
        };
        let runner_cand = sims.get(1).map(|x| x.1.clone());
        let dup = match (ident(&best), runner_cand.as_ref().and_then(|c| ident(c))) {
            (Some(a), Some(c)) => {
                a == c || lib_sim(&a, &c) >= gates::MIN_COSINE_FOR_DUPLICATE_PROFILES
            }
            _ => false,
        };
        let margin_ok = best_cos - runner >= gates::MIN_ACOUSTIC_RUNNER_UP_MARGIN || dup;
        let ok = z.is_finite() && z >= zmin && margin_ok;
        (ok.then_some(best), z, best_cos - runner, dup)
    };

    println!("\n=== D. PROPOSED unified rule, Z sweep ===");
    for zmin in [3.0f32, 3.5, 4.0, 4.5, 5.0] {
        let (mut names, mut merges, mut unknown) = (0, 0, 0);
        for b in &built {
            if b.centroid.is_empty() {
                continue;
            }
            match decide(b, zmin).0 {
                Some(Cand::Profile(_)) => names += 1,
                Some(Cand::Anchor(_)) => merges += 1,
                None => unknown += 1,
            }
        }
        println!(
            "  Z>={zmin:.1}  named {names}  merged-into-a-room-voice {merges}  unknown {unknown}"
        );
    }

    println!(
        "\n  per-cluster at Z >= {:.1} (shipping candidate):",
        gates::MIN_COHORT_Z_FOR_MATCH
    );
    for b in &built {
        if b.centroid.is_empty() {
            continue;
        }
        let (verdict, z, margin, dup) = decide(b, gates::MIN_COHORT_Z_FOR_MATCH);
        let v = match &verdict {
            Some(Cand::Profile(p)) => format!("NAME {}", &p[..6]),
            Some(Cand::Anchor(l)) => format!("MERGE -> {l}"),
            None => "unknown".to_string(),
        };
        let was = match &b.profile {
            Some(p) => format!("was NAME {}", &p[..6]),
            None => "was unknown".to_string(),
        };
        println!(
            "    {:<5} {:>6.1}s turns {:>3}  Z {:>6.2} margin {:.3}{}  {:<18} | {}",
            b.label,
            b.speech_s,
            b.turns,
            z,
            margin,
            if dup {
                " [dup-exempt]"
            } else {
                "             "
            },
            v,
            was
        );
    }

    // ---- E. THE SHIPPED PATH ------------------------------------------------
    // Section D explores a rule; this measures the code that actually ships.
    // A real `SpeakerEngine` is built, the local library is loaded, each
    // recorded cluster's real turn embeddings are fed in through the production
    // entry point, and production's own `apply_acoustic_recognition` decides.
    println!("\n=== E. Production path re-run over the same clusters ===");
    let engine = SpeakerEngine::new(format!("replay-{}", &meeting_id[..8]));
    engine.load_profile_embeddings(lib.iter().map(|(p, v)| (p.clone(), v.clone())).collect());
    engine.load_profile_names(
        lib.iter()
            .map(|(p, _)| (p.clone(), p[..6].to_string()))
            .collect(),
    );

    let (mut kept, mut gained, mut dropped, mut still_unknown, mut changed) = (0, 0, 0, 0, 0);
    for b in &built {
        if b.centroid.is_empty() {
            continue;
        }
        let label = format!("L{}", b.label);
        let Some(resolved) = engine.resolve_label(&label) else {
            continue;
        };
        // Feed the cluster's own centroid as its observations. `embedding_count`
        // drives the evidence-scaled bar, so the count must match reality.
        for _ in 0..b.turns.min(64) {
            engine.attach_embedding_to_cluster(&resolved.cluster_id, &b.centroid, true);
        }
        let rec = engine.apply_acoustic_recognition(&resolved.cluster_id);
        // A recognition that finds the profile already living on another
        // cluster MERGES this one into that holder and reports the holder's id
        // — the over-split heal. Follow the id the engine reports, not the one
        // we asked about, or the row lookup below chases a cluster that no
        // longer exists.
        let landed_on = rec
            .as_ref()
            .map(|r| r.cluster_id.clone())
            .unwrap_or_else(|| resolved.cluster_id.clone());
        let merged = rec.as_ref().is_some_and(|r| r.merged.is_some());
        let got = rec.map(|r| r.profile_id);
        let now = match &got {
            Some(p) => format!("NAME {}", &p[..6]),
            None => "unknown".to_string(),
        };
        let was = match &b.profile {
            Some(p) => format!("was NAME {}", &p[..6]),
            None => "was unknown".to_string(),
        };
        // Truth signal available without asking anyone: a name is supported when
        // the cluster's own audio scores at least the ordinary match floor
        // against the profile it carries.
        let supported = |pid: &str| {
            lib.iter()
                .find(|(id, _)| id == pid)
                .map(|(_, v)| gates::cosine_similarity(&b.centroid, v))
                .unwrap_or(0.0)
        };
        let verdict = match (&b.profile, &got) {
            (Some(old), Some(new)) if old == new => {
                kept += 1;
                "kept".to_string()
            }
            (Some(old), Some(new)) => {
                changed += 1;
                format!(
                    "CHANGED (old audio-support {:.3} -> new {:.3})",
                    supported(old),
                    supported(new)
                )
            }
            (Some(old), None) => {
                dropped += 1;
                format!(
                    "DROPPED (its audio supported the old name at only {:.3})",
                    supported(old)
                )
            }
            (None, Some(new)) => {
                gained += 1;
                format!("GAINED (audio support {:.3})", supported(new))
            }
            (None, None) => {
                still_unknown += 1;
                "unknown".to_string()
            }
        };
        println!(
            "    {:<5} {:>7.1}s turns {:>3}  {:<14} | {:<14} {}{}",
            b.label,
            b.speech_s,
            b.turns,
            now,
            was,
            verdict,
            if merged {
                "  [MERGED into the cluster already holding that voice]"
            } else {
                ""
            }
        );
        // The reported name must actually be on the row the engine renders.
        if let Some(pid) = &got {
            let row_profile = engine
                .snapshot_rows()
                .into_iter()
                .find(|r| r.id == landed_on)
                .and_then(|r| r.voice_profile_id);
            assert_eq!(row_profile.as_deref(), Some(pid.as_str()));
        }
    }
    println!(
        "  kept {kept}  gained {gained}  changed {changed}  dropped {dropped}  still-unknown {still_unknown}"
    );

    // ---- F. In-room absorption over the same engine ------------------------
    let before = engine.snapshot_rows().len();
    let absorbed = engine.consolidate_local_first().len();
    let after = engine.snapshot_rows().len();
    let named_after = engine
        .snapshot_rows()
        .into_iter()
        .filter(|r| r.voice_profile_id.is_some())
        .count();
    println!(
        "\n=== F. In-room absorption ===\n  clusters {before} -> {after} ({absorbed} absorbed),          named {named_after}   [recorded meeting had {} speaker rows]",
        clusters.len()
    );

    // ---- G. TIME TO A NAME --------------------------------------------------
    // "Speaker identification needs to be faster." The honest unit here is not
    // wall-clock but TURNS: how many of a speaker's turns must land before
    // their name appears. Each cluster is replayed turn by turn into its own
    // engine and the turn index where the name first shows is recorded.
    println!("\n=== G. Turns of speech before a name appears ===");
    let mut first_name_turn: Vec<(String, Option<usize>, u32)> = Vec::new();
    for b in &built {
        if b.centroid.is_empty() {
            continue;
        }
        let e = SpeakerEngine::new(format!("lat-{}", b.label));
        e.load_profile_embeddings(lib.iter().map(|(p, v)| (p.clone(), v.clone())).collect());
        e.load_profile_names(
            lib.iter()
                .map(|(p, _)| (p.clone(), p[..6].to_string()))
                .collect(),
        );
        let cid = match e.resolve_label("S1") {
            Some(r) => r.cluster_id,
            None => continue,
        };
        let mut at: Option<usize> = None;
        let mut n = 0usize;
        for &(a, bb) in b.spans.iter() {
            if n >= 8 {
                break;
            }
            let bb = bb.min(pcm.len());
            if bb <= a || bb - a < MIN_EMBED_SAMPLES {
                continue;
            }
            let slice = if bb - a > MAX_EMBED_SAMPLES {
                &pcm[bb - MAX_EMBED_SAMPLES..bb]
            } else {
                &pcm[a..bb]
            };
            let Ok(Some(mut t)) = emb.embed_turn_16k(slice) else {
                continue;
            };
            l2(&mut t);
            n += 1;
            e.attach_embedding_to_cluster(&cid, &t, true);
            if e.apply_acoustic_recognition(&cid).is_some() {
                at = Some(n);
                break;
            }
        }
        first_name_turn.push((b.label.clone(), at, b.turns));
    }
    let named_on_first = first_name_turn
        .iter()
        .filter(|(_, a, _)| *a == Some(1))
        .count();
    let named_at_all = first_name_turn
        .iter()
        .filter(|(_, a, _)| a.is_some())
        .count();
    for (l, at, turns) in &first_name_turn {
        println!(
            "  {l:<5} turns_available {turns:>3}  named after {}",
            match at {
                Some(n) => format!("{n} turn(s)"),
                None => "- (not within 8)".to_string(),
            }
        );
    }
    println!(
        "  named on the FIRST turn: {named_on_first}/{} clusters; named within 8 turns: {named_at_all}",
        first_name_turn.len()
    );

    // ---- H. ROW COVERAGE ----------------------------------------------------
    // Cluster counts overstate what a reader sees: 17 unnamed clusters can be
    // 30 lines out of 1400. The number that matters is what share of the
    // transcript ends up under a name the audio actually supports.
    let seg_total: usize = built.iter().map(|b| b.segs).sum();
    let supported = |c: &Built, pid: &str| -> f32 {
        lib.iter()
            .find(|(id, _)| id == pid)
            .map(|(_, v)| gates::cosine_similarity(&c.centroid, v))
            .unwrap_or(0.0)
    };
    let (mut was_named, mut was_named_right) = (0usize, 0usize);
    for b in &built {
        if let Some(p) = &b.profile {
            was_named += b.segs;
            if !b.centroid.is_empty()
                && supported(b, p) >= gates::MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME
            {
                was_named_right += b.segs;
            }
        }
    }
    // After: re-resolve each cluster against the shipped path once more and
    // count the rows that land under a name its own audio supports.
    let (mut now_named, mut now_named_right) = (0usize, 0usize);
    let after = SpeakerEngine::new(format!("cov-{}", &meeting_id[..8]));
    after.load_profile_embeddings(lib.iter().map(|(p, v)| (p.clone(), v.clone())).collect());
    after.load_profile_names(
        lib.iter()
            .map(|(p, _)| (p.clone(), p[..6].to_string()))
            .collect(),
    );
    for b in &built {
        if b.centroid.is_empty() {
            continue;
        }
        let Some(r) = after.resolve_label(&format!("C{}", b.label)) else {
            continue;
        };
        for _ in 0..b.turns.min(64) {
            after.attach_embedding_to_cluster(&r.cluster_id, &b.centroid, true);
        }
        if let Some(rec) = after.apply_acoustic_recognition(&r.cluster_id) {
            now_named += b.segs;
            if supported(b, &rec.profile_id) >= gates::MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME {
                now_named_right += b.segs;
            }
        }
    }
    let pct = |n: usize| 100.0 * n as f32 / seg_total.max(1) as f32;
    println!(
        "\n=== H. Transcript rows under a name ({seg_total} rows with acoustic evidence) ===\n  \
         before: named {was_named} ({:.1}%), of which the audio supports {was_named_right} ({:.1}%)\n  \
         after:  named {now_named} ({:.1}%), of which the audio supports {now_named_right} ({:.1}%)",
        pct(was_named),
        pct(was_named_right),
        pct(now_named),
        pct(now_named_right)
    );

    // ---- I. UNKNOWN-ROW RESCUE, and whether it can be trusted ---------------
    //
    // The rows a reader actually complains about are the ones that never got a
    // name at all. They are overwhelmingly short, and the finalize heal can only
    // reach them when the SAME speaker is resolved within 750 ms on both sides.
    // Acoustic evidence outranks textual adjacency, and it is available: a
    // window centred on the row can be widened from the recording until the
    // embedder will accept it. That evidence is match-only — it must never
    // originate or teach a voice — so a noisy short window can lose a speaker
    // its identity but never invent one.
    //
    // The trust question is answered inside the same pass. Rows with the SAME
    // speaker resolved on both sides have an independent, non-acoustic answer.
    // If the acoustic verdict AGREES with adjacency on those, the same verdict
    // can be believed on the handoff rows, where adjacency has no answer at all.
    println!("\n=== I. Can acoustic evidence rescue the rows that never got a name? ===");
    let anchors: Vec<(&Built, &str)> = built
        .iter()
        .filter(|b| b.turns >= 10 && !b.centroid.is_empty())
        .map(|b| (b, b.label.as_str()))
        .collect();
    if anchors.len() < 2 {
        println!("  fewer than two established voices — nothing to match against");
        return;
    }
    // Every row in meeting order with its recorded owner, named or not.
    let mut ordered = conn
        .prepare(
            "SELECT t.start_ms, t.end_ms, t.speaker_id, s.name FROM transcript_segment t \
             LEFT JOIN speaker s ON s.id = t.speaker_id \
             WHERE t.meeting_id = ?1 AND t.deleted_at IS NULL ORDER BY t.start_ms",
        )
        .unwrap();
    let all: Vec<(i64, i64, Option<String>, bool)> = ordered
        .query_map([&meeting_id], |r| {
            let name: Option<String> = r.get(3)?;
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<String>>(2)?,
                name.is_some_and(|n| !n.trim().is_empty()),
            ))
        })
        .unwrap()
        .flatten()
        .collect();
    // Which cluster label owns each recorded speaker id, so an acoustic verdict
    // can be compared with the adjacency one.
    let label_of: HashMap<String, String> = clusters
        .values()
        .map(|c| (c.id.clone(), c.label.clone()))
        .collect();

    // Widen a row's span until the embedder will take it, but ONLY into audio
    // no other row claims. Padding across a neighbour's speech was measured
    // first and is a trap: a 0.3 s row widened to 1.4 s is mostly somebody
    // else's voice, so the embedding describes the neighbour and the verdict
    // agrees with independent evidence only ~79% of the time. Clipping at the
    // neighbours' boundaries means the window is this row plus silence, and
    // silence does not sound like anyone.
    let embed_window = |a_ms: i64, b_ms: i64, floor_ms: i64, ceil_ms: i64| -> Option<Vec<f32>> {
        let to_s = |ms: i64| (ms.max(0) as usize) * SR / 1000;
        let (lo_limit, hi_limit) = (to_s(floor_ms), to_s(ceil_ms).min(pcm.len()));
        let centre = to_s((a_ms + b_ms) / 2);
        let half = MIN_EMBED_SAMPLES.div_ceil(2) + SR / 5;
        let lo = centre.saturating_sub(half).max(lo_limit);
        let hi = (centre + half).min(hi_limit);
        if hi <= lo || hi - lo < MIN_EMBED_SAMPLES {
            return None;
        }
        let slice = &pcm[lo..hi.min(lo + MAX_EMBED_SAMPLES)];
        match emb.embed_turn_16k(slice) {
            Ok(Some(mut e)) => {
                l2(&mut e);
                Some(e)
            }
            _ => None,
        }
    };

    let (mut checked, mut resolved, mut refused, mut no_audio) = (0, 0, 0, 0);
    let (mut agree, mut disagree) = (0, 0);
    for (i, (a, b, _sid, named)) in all.iter().enumerate() {
        if *named {
            continue;
        }
        checked += 1;
        // Audio no other row claims: from the previous row's end to the next
        // row's start.
        let floor_ms = all[..i].last().map(|(_, pe, _, _)| *pe).unwrap_or(0);
        let ceil_ms = all
            .get(i + 1)
            .map(|(ns, _, _, _)| *ns)
            .unwrap_or(*b + 10_000);
        let Some(e) = embed_window(*a, *b, floor_ms, ceil_ms) else {
            no_audio += 1;
            continue;
        };
        let mut sims: Vec<(f32, &str)> = anchors
            .iter()
            .map(|(x, l)| (gates::cosine_similarity(&e, &x.centroid), *l))
            .collect();
        sims.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let best = sims[0];
        let second = sims.get(1).map(|x| x.0).unwrap_or(-1.0);
        let decisive = best.0 > gates::MAX_ACOUSTIC_COSINE_FOR_DISTINCT
            && best.0 - second >= gates::MIN_IN_ROOM_MARGIN_FOR_ABSORPTION;
        if !decisive {
            refused += 1;
            continue;
        }
        resolved += 1;
        // Independent check: same named speaker on both sides?
        let left = all[..i]
            .iter()
            .rev()
            .find(|(_, _, s, n)| *n && s.is_some())
            .and_then(|(_, _, s, _)| s.clone());
        let right = all[i + 1..]
            .iter()
            .find(|(_, _, s, n)| *n && s.is_some())
            .and_then(|(_, _, s, _)| s.clone());
        if let (Some(l), Some(r)) = (left, right) {
            if l == r {
                let expected = label_of.get(&l).map(|x| x.as_str());
                if expected == Some(best.1) {
                    agree += 1;
                } else {
                    disagree += 1;
                }
            }
        }
    }
    println!(
        "  unnamed rows {checked}: acoustic verdict DECISIVE for {resolved}, refused {refused}, \
         no usable audio {no_audio}"
    );
    println!(
        "  trust check on the unambiguous subset (same speaker resolved both sides): \
         acoustic AGREES {agree}, disagrees {disagree}"
    );

    // ---- J. Is textual adjacency trustworthy beyond 750 ms? -----------------
    //
    // The finalize heal inherits a speaker only when the SAME speaker is
    // resolved within 750 ms on both sides. Most rows that never get a name
    // have their neighbours further away than that. Widening the window is the
    // obvious move and the code refuses it for a measured reason (LUM-0193):
    // one person's filler and somebody else's interjection have identical
    // shape, so a widened rule silently dissolves a quiet participant into
    // whoever they interrupted.
    //
    // That fear is testable. Take rows long enough to embed WITHOUT padding —
    // so the acoustic verdict is trustworthy on its own — that have the same
    // named speaker on both sides, and ask how often adjacency's answer matches
    // the audio, as the gap to those neighbours grows. If agreement holds out
    // to several seconds, widening is justified by evidence rather than hope.
    println!("\n=== J. Adjacency vs audio, by distance to the nearest named neighbour ===");
    let mut bands: Vec<(&str, i64, i64, usize, usize)> = vec![
        ("<=750ms", 0, 750, 0, 0),
        ("0.75-2s", 750, 2_000, 0, 0),
        ("2-5s", 2_000, 5_000, 0, 0),
        ("5-10s", 5_000, 10_000, 0, 0),
        (">10s", 10_000, i64::MAX, 0, 0),
    ];
    for (i, (a, b, _sid, _named)) in all.iter().enumerate() {
        // Trustworthy embedding only: the row's own audio, no padding at all.
        let (lo, hi) = (
            (*a).max(0) as usize * SR / 1000,
            (*b).max(0) as usize * SR / 1000,
        );
        let hi = hi.min(pcm.len());
        if hi <= lo || hi - lo < MIN_EMBED_SAMPLES {
            continue;
        }
        let left = all[..i]
            .iter()
            .rev()
            .find(|(_, _, s, n)| *n && s.is_some())
            .cloned();
        let right = all[i + 1..]
            .iter()
            .find(|(_, _, s, n)| *n && s.is_some())
            .cloned();
        let (Some(l), Some(r)) = (left, right) else {
            continue;
        };
        if l.2 != r.2 {
            continue; // adjacency has no answer here
        }
        let gap = (a - l.1).max(r.0 - b);
        let Some(expected) = l.2.as_ref().and_then(|id| label_of.get(id)) else {
            continue;
        };
        let slice = &pcm[lo..hi.min(lo + MAX_EMBED_SAMPLES)];
        let Ok(Some(mut e)) = emb.embed_turn_16k(slice) else {
            continue;
        };
        l2(&mut e);
        let mut sims: Vec<(f32, &str)> = anchors
            .iter()
            .map(|(x, lab)| (gates::cosine_similarity(&e, &x.centroid), *lab))
            .collect();
        sims.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap());
        let best = sims[0];
        let second = sims.get(1).map(|x| x.0).unwrap_or(-1.0);
        // Only count rows where the audio has a confident opinion; a row the
        // audio cannot call says nothing about whether adjacency was right.
        if best.0 - second < gates::MIN_IN_ROOM_MARGIN_FOR_ABSORPTION {
            continue;
        }
        for band in bands.iter_mut() {
            if gap >= band.1 && gap < band.2 {
                band.3 += 1;
                if best.1 == expected.as_str() {
                    band.4 += 1;
                }
            }
        }
    }
    for (name, _, _, n, ok) in &bands {
        if *n == 0 {
            println!("  {name:<9} no rows");
        } else {
            println!(
                "  {name:<9} {ok}/{n} adjacency agreed with the audio ({:.0}%)",
                100.0 * *ok as f32 / *n as f32
            );
        }
    }

    // ---- J2. Does the identification gate's number transfer? ----------------
    //
    // The headline "96.7% at 1.3 s chunks" is measured on LibriSpeech read
    // speech against a 20-reader library. A field library is 32 real voices
    // recorded in real rooms, and a claim that does not survive the move is
    // not a claim. This is the same experiment on the same production path,
    // but on THIS recording's audio and THIS library.
    //
    // Truth here is the cluster's own recorded identity, restricted to clusters
    // whose own centroid supports the name they carry — so a cluster the audio
    // refutes is not counted as a recognition failure when the label is what is
    // wrong.
    println!("\n=== J2. Recognition by chunk length, on this recording's own voices ===");
    let supported_named: Vec<(&Built, String)> = built
        .iter()
        .filter(|b| !b.centroid.is_empty() && b.turns >= 10)
        .filter_map(|b| {
            let pid = b.profile.clone()?;
            let cos = lib
                .iter()
                .find(|(id, _)| *id == pid)
                .map(|(_, v)| gates::cosine_similarity(&b.centroid, v))?;
            (cos >= gates::MIN_ACOUSTIC_COSINE_TO_RETAIN_AUTO_NAME).then_some((b, pid))
        })
        .collect();
    println!(
        "  well-evidenced clusters whose own audio supports their name: {}",
        supported_named.len()
    );
    if supported_named.len() < 2 {
        println!("  too few to measure a name choice against");
        return;
    }
    for chunk_ms in [1_300usize, 2_000, 3_000, 5_000] {
        let want = chunk_ms * SR / 1000;
        let engine = SpeakerEngine::new(format!("field-id-{chunk_ms}"));
        engine.load_profile_embeddings(lib.iter().map(|(p, v)| (p.clone(), v.clone())).collect());
        engine.load_profile_names(
            lib.iter()
                .map(|(p, _)| (p.clone(), p[..6].to_string()))
                .collect(),
        );
        let (mut c, mut w, mut r) = (0usize, 0usize, 0usize);
        for (idx, (b, truth)) in supported_named.iter().enumerate() {
            // One chunk per attributed span, capped so a 22-minute speaker does
            // not dominate the total.
            for (n, &(a, e)) in b.spans.iter().enumerate().take(12) {
                let e = e.min(pcm.len());
                if e <= a || e - a < want.max(MIN_EMBED_SAMPLES) {
                    continue;
                }
                // Slice position is the variable, not a detail. Taking the
                // opening of a span means taking whatever the previous speaker
                // left behind; taking the middle means taking this speaker.
                // If boundary contamination is the explanation for wrong names
                // here, the two must differ sharply — and if they do not, the
                // explanation is wrong and something else is.
                let from_middle = std::env::var("LUMEN_REPLAY_SLICE").as_deref() == Ok("middle");
                let span = e - a;
                let start = if from_middle && span > want {
                    a + (span - want) / 2
                } else {
                    a
                };
                let slice = &pcm[start..(start + want).min(e).min(start + MAX_EMBED_SAMPLES)];
                let Ok(Some(mut emb_v)) = emb.embed_turn_16k(slice) else {
                    continue;
                };
                l2(&mut emb_v);
                let Some(res) = engine.resolve_label(&format!("F{idx}-{n}")) else {
                    continue;
                };
                engine.attach_embedding_to_cluster(&res.cluster_id, &emb_v, true);
                match engine.apply_acoustic_recognition(&res.cluster_id) {
                    Some(rec) if rec.profile_id == *truth => c += 1,
                    Some(_) => w += 1,
                    None => r += 1,
                }
            }
        }
        let n = c + w + r;
        if n == 0 {
            println!("  {chunk_ms:>5} ms: no span long enough");
            continue;
        }
        println!(
            "  {chunk_ms:>5} ms: {n:>3} chunks, correct {:.1}%, wrong {:.1}%, refused {r}",
            100.0 * c as f64 / n as f64,
            100.0 * w as f64 / n as f64
        );
    }
}
