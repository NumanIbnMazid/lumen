//! A consistent read of the positive library and its correction evidence.
use super::*;

#[derive(Default)]
pub(crate) struct VoiceLibrarySnapshot {
    pub(crate) profiles: Vec<(String, String, Vec<f32>)>,
    pub(crate) negatives: Vec<(String, Vec<f32>)>,
}

impl DbHandle {
    pub(crate) fn get_voice_library_snapshot(
        &self,
        model_tag: &str,
    ) -> Result<VoiceLibrarySnapshot, DbError> {
        let scope = voice_library_stamp_user_id();
        let mut conn = self.conn.lock().unwrap();
        let transaction = conn.transaction()?;
        let profiles = read_profiles(&transaction, model_tag, scope.as_deref())?;
        let negatives = read_negatives(&transaction, model_tag, scope.as_deref())?;
        transaction.commit()?;
        Ok(VoiceLibrarySnapshot {
            profiles,
            negatives,
        })
    }
}

pub(super) fn read_profiles(
    conn: &Connection,
    model_tag: &str,
    scope: Option<&str>,
) -> Result<Vec<(String, String, Vec<f32>)>, DbError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, acoustic_embedding FROM voice_profile \
             WHERE deleted_at IS NULL AND acoustic_embedding IS NOT NULL \
               AND acoustic_embedding_model = ?1 \
               AND (?2 IS NULL OR user_id IS NULL OR user_id = ?2)",
    )?;
    let rows = stmt
        .query_map(params![model_tag, scope], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .map(|(id, name, blob)| (id, name, blob_to_embedding(&blob)))
        .filter(|(_, _, emb)| !emb.is_empty())
        .collect())
}

pub(super) fn read_negatives(
    conn: &Connection,
    model_tag: &str,
    scope: Option<&str>,
) -> Result<Vec<(String, Vec<f32>)>, DbError> {
    // Take the NEWEST 256, but hand them back oldest-first so the seed loop's
    // overflow drain (which drops from the front) discards the oldest — the
    // same ordering the in-session append path uses. Returning DESC here made
    // the seed keep the 16 OLDEST negatives and drop the user's most recent
    // corrections.
    let mut stmt = conn.prepare(
        "SELECT voice_profile_id, embedding FROM ( \
               SELECT voice_profile_id, embedding, created_at \
               FROM voice_profile_negative_embedding \
               WHERE deleted_at IS NULL AND embedding_model = ?1 \
                 AND (?2 IS NULL OR user_id IS NULL OR user_id = ?2) \
               ORDER BY created_at DESC LIMIT 256 \
             ) ORDER BY created_at ASC",
    )?;
    let rows = stmt
        .query_map(params![model_tag, scope], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Vec<u8>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows
        .into_iter()
        .map(|(pid, blob)| (pid, blob_to_embedding(&blob)))
        .filter(|(_, emb)| !emb.is_empty())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_library_snapshot_keeps_model_filter_and_newest_negative_order() {
        let db = DbHandle::open_in_memory().unwrap();
        let profile = db.upsert_voice_profile_by_name("Synthetic A").unwrap();
        let stale = db.upsert_voice_profile_by_name("Other model").unwrap();
        db.save_voice_profile_acoustic_embedding(&profile, &[1.0, 0.0], "current", 2)
            .unwrap();
        db.save_voice_profile_acoustic_embedding(&stale, &[0.0, 1.0], "old", 2)
            .unwrap();
        db.with_test_conn(|conn| {
            for index in 1..=260 {
                conn.execute(
                    "INSERT INTO voice_profile_negative_embedding \
                     (id, voice_profile_id, embedding, embedding_model, created_at) \
                     VALUES (?1, ?2, ?3, 'current', ?4)",
                    params![
                        format!("n-{index}"),
                        profile,
                        embedding_to_blob(&[index as f32, 1.0]),
                        index
                    ],
                )
                .unwrap();
            }
            conn.execute(
                "INSERT INTO voice_profile_negative_embedding \
                 (id, voice_profile_id, embedding, embedding_model, created_at) \
                 VALUES ('old-model', ?1, ?2, 'old', 999)",
                params![profile, embedding_to_blob(&[999.0, 1.0])],
            )
            .unwrap();
        });
        let library = db.get_voice_library_snapshot("current").unwrap();
        assert_eq!(
            library.profiles,
            vec![(profile.clone(), "Synthetic A".into(), vec![1.0, 0.0])]
        );
        assert_eq!(library.negatives.len(), 256);
        assert_eq!(
            library.negatives.first().unwrap(),
            &(profile.clone(), vec![5.0, 1.0])
        );
        assert_eq!(
            library.negatives.last().unwrap(),
            &(profile, vec![260.0, 1.0])
        );
        db.with_test_conn(|conn| {
            assert_eq!(
                conn.query_row(
                    "SELECT COUNT(*) FROM voice_profile_negative_embedding",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                261
            );
        });
    }

    #[test]
    fn atomic_library_readers_share_the_captured_scope() {
        let db = DbHandle::open_in_memory().unwrap();
        db.with_test_conn(|conn| {
            for (id, scope) in [("mine", Some("actor-a")), ("theirs", Some("actor-b")), ("local", None)] {
                conn.execute(
                    "INSERT INTO voice_profile (id, name, created_at, user_id, acoustic_embedding, acoustic_embedding_model) \
                     VALUES (?1, ?1, 0, ?2, ?3, 'current')",
                    params![id, scope, embedding_to_blob(&[1.0, 0.0])],
                ).unwrap();
                conn.execute(
                    "INSERT INTO voice_profile_negative_embedding \
                     (id, voice_profile_id, embedding, embedding_model, created_at, user_id) \
                     VALUES (?1, ?1, ?2, 'current', 0, ?3)",
                    params![id, embedding_to_blob(&[0.0, 1.0]), scope],
                ).unwrap();
            }
            let mut positives: Vec<_> = read_profiles(conn, "current", Some("actor-a")).unwrap().into_iter().map(|r| r.0).collect();
            let mut negatives: Vec<_> = read_negatives(conn, "current", Some("actor-a")).unwrap().into_iter().map(|r| r.0).collect();
            positives.sort(); negatives.sort();
            assert_eq!(positives, ["local", "mine"]);
            assert_eq!(negatives, positives);
        });
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
    #[test]
    fn failed_negative_read_cannot_return_a_positive_only_snapshot() {
        let db = DbHandle::open_in_memory().unwrap();
        let profile = db
            .upsert_voice_profile_by_name("Synthetic positive")
            .unwrap();
        db.save_voice_profile_acoustic_embedding(&profile, &[1.0, 0.0], "current", 2)
            .unwrap();
        assert_eq!(
            db.get_voice_profile_acoustic_embeddings("current")
                .unwrap()
                .len(),
            1
        );
        db.with_test_conn(|conn| {
            conn.execute("DROP TABLE voice_profile_negative_embedding", [])
                .unwrap();
        });
        assert!(db.get_voice_library_snapshot("current").is_err());
    }
}
