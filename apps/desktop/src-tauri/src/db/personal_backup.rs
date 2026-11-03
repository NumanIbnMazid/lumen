//! Portable recording data: explicit fields, consistent reads and atomic imports.
use super::{long_text_codec, params, Connection, DbError, DbHandle, OptionalExtension};
use crate::personal_backup::model::*;
use std::{collections::HashMap, path::PathBuf};
use uuid::Uuid;

pub(crate) struct BackupSnapshot {
    pub recording: PortableRecording,
    pub audio_path: Option<PathBuf>,
}
fn rows<T>(
    conn: &Connection,
    sql: &str,
    id: &str,
    map: impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, DbError> {
    let mut statement = conn.prepare(sql)?;
    let result = statement
        .query_map([id], map)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(result)
}

impl DbHandle {
    pub(crate) fn personal_backup_batch(
        &self,
        cursor: Option<&str>,
        limit: usize,
    ) -> Result<Vec<String>, DbError> {
        let conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let actor = super::meeting_list_scope_user_id();
        let query = "SELECT m.id FROM meeting m WHERE m.deleted_at IS NULL AND m.status IN ('done','interrupted','failed') AND (?1='' OR m.user_id IS NULL OR m.user_id='' OR m.user_id=?1) AND NOT EXISTS (SELECT 1 FROM recording r WHERE r.meeting_id=m.id AND r.status IN ('recording','finalizing')) AND NOT EXISTS (SELECT 1 FROM app_meta a WHERE a.key='personal_backup_restored:' || m.id) ORDER BY CASE WHEN m.id > ?2 THEN 0 ELSE 1 END, m.id LIMIT ?3";
        let mut statement = conn.prepare(query)?;
        let result = statement
            .query_map(
                params![actor, cursor.unwrap_or(""), limit.min(25) as i64],
                |row| row.get(0),
            )?
            .collect::<Result<Vec<String>, _>>()?;
        Ok(result)
    }

    pub(crate) fn personal_backup_snapshot(&self, id: &str) -> Result<BackupSnapshot, DbError> {
        let mut conn = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let actor = super::meeting_list_scope_user_id();
        let mut recording = tx.query_row(
            "SELECT COALESCE(title,'Recording'), created_at, COALESCE(duration_ms,0) FROM meeting WHERE id=?1 AND deleted_at IS NULL AND NOT EXISTS (SELECT 1 FROM recording r WHERE r.meeting_id=meeting.id AND r.status IN ('recording','finalizing')) AND status IN ('done','interrupted','failed') AND (?2='' OR user_id IS NULL OR user_id='' OR user_id=?2)",
            params![id, actor], |r| Ok(PortableRecording { schema: SCHEMA, title:r.get(0)?, created_at:r.get(1)?, duration_ms:r.get(2)?, completion_state:None, speakers:vec![], segments:vec![], summary:None, notes:vec![] })
        ).optional()?.ok_or(DbError::NotFound)?;
        let speakers = rows(&tx, "SELECT id,label,name,match_source FROM speaker WHERE meeting_id=?1 AND deleted_at IS NULL AND EXISTS (SELECT 1 FROM transcript_segment t WHERE t.meeting_id=speaker.meeting_id AND t.speaker_id=speaker.id AND t.deleted_at IS NULL) ORDER BY created_at,id", id, |r| Ok((r.get::<_,String>(0)?,PortableSpeaker {label:r.get(1)?,name:r.get(2)?},r.get::<_,String>(3)?)))?;
        let speakers: Vec<_> = speakers
            .into_iter()
            .filter(|(_, _, source)| !super::speaker_source_is_hidden(source))
            .enumerate()
            .map(|(index, (id, mut speaker, _))| {
                speaker.name = speaker.name.filter(|name| {
                    !name.trim().is_empty()
                        && !name.trim().eq_ignore_ascii_case(speaker.label.trim())
                });
                speaker.label = format!("Speaker {}", index + 1);
                (id, speaker)
            })
            .collect();
        let speaker_indices: HashMap<_, _> = speakers
            .iter()
            .enumerate()
            .map(|(i, (id, _))| (id.clone(), i))
            .collect();
        recording.speakers = speakers.into_iter().map(|(_, speaker)| speaker).collect();
        recording.segments = rows(&tx, "SELECT start_ms,end_ms,text,speaker_id,language FROM transcript_segment WHERE meeting_id=?1 AND deleted_at IS NULL ORDER BY start_ms,created_at,id", id, |r| {
            let speaker:Option<String>=r.get(3)?;
            Ok(PortableSegment {start_ms:r.get(0)?,end_ms:r.get(1)?,text:long_text_codec::decode_from_sqlite(&r.get::<_,String>(2)?),speaker:speaker.and_then(|id|speaker_indices.get(&id).copied()),language:r.get(4)?})
        })?;
        recording.notes = rows(&tx,"SELECT timestamp_ms,text FROM private_note WHERE meeting_id=?1 AND deleted_at IS NULL ORDER BY timestamp_ms,created_at,id",id,|r|Ok(PortableNote {timestamp_ms:r.get(0)?,text:long_text_codec::decode_from_sqlite(&r.get::<_,String>(1)?)}))?;
        let document: Option<Vec<u8>> = tx
            .query_row(
                "SELECT content FROM transcript_document WHERE meeting_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(blob) = document {
            let bytes = super::document_codec::gunzip_json_bytes(&blob).map_err(DbError::Io)?;
            let doc: super::TranscriptJson = serde_json::from_slice(&bytes)?;
            recording.completion_state = doc.metadata.stream_evidence.map(|e| e.completion_state);
        }
        let summary = tx.query_row("SELECT id,title,fallback_notice FROM summary WHERE meeting_id=?1 AND deleted_at IS NULL ORDER BY created_at DESC,id DESC LIMIT 1",[id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<String>>(2)?))).optional()?;
        if let Some((sid, title, fallback_notice)) = summary {
            recording.summary=Some(PortableSummary {
                title, fallback_notice,
                sections:rows(&tx,"SELECT title,content FROM summary_section WHERE summary_id=?1 AND deleted_at IS NULL ORDER BY position,id",&sid,|r|Ok(PortableSection {title:r.get(0)?,content:long_text_codec::decode_from_sqlite(&r.get::<_,String>(1)?)}))?,
                action_items:rows(&tx,"SELECT text FROM summary_action_item WHERE summary_id=?1 AND deleted_at IS NULL ORDER BY position,id",&sid,|r|Ok(long_text_codec::decode_from_sqlite(&r.get::<_,String>(0)?)))?,
                timestamps:rows(&tx,"SELECT label,time_s FROM summary_timestamp WHERE summary_id=?1 AND deleted_at IS NULL ORDER BY time_s,id",&sid,|r|Ok(PortableTimestamp {label:r.get(0)?,time_s:r.get(1)?}))?,
            });
        }
        let audio_path = tx.query_row("SELECT encrypted_path FROM recording WHERE meeting_id=?1 AND status='done' AND deleted_at IS NULL ORDER BY created_at DESC LIMIT 1",[id],|r|r.get::<_,Option<String>>(0)).optional()?.flatten().filter(|p|!p.trim().is_empty()).map(PathBuf::from);
        tx.commit()?;
        Ok(BackupSnapshot {
            recording,
            audio_path,
        })
    }

    pub(crate) fn import_personal_backup(
        &self,
        data: &PortableRecording,
        meeting_id: &str,
        encrypted_path: Option<&str>,
    ) -> Result<(), String> {
        data.validate()?;
        Uuid::parse_str(meeting_id).map_err(|_| "Invalid restore identity.")?;
        let mut conn = self
            .conn
            .lock()
            .map_err(|_| "The library is busy. Try again.")?;
        let tx = conn.transaction().map_err(|e| e.to_string())?;
        let result = (|| -> Result<(), DbError> {
            let now = super::now_ms();
            tx.execute("INSERT INTO meeting(id,title,status,created_at,started_at,ended_at,duration_ms,updated_at) VALUES (?1,?2,'done',?3,?3,?4,?5,?6)",params![meeting_id,data.title,data.created_at,data.created_at.saturating_add(data.duration_ms),data.duration_ms,now])?;
            let speaker_ids: Vec<String> = data
                .speakers
                .iter()
                .map(|_| Uuid::new_v4().to_string())
                .collect();
            let mut doc: super::TranscriptJson = serde_json::from_value(serde_json::json!({
                "schema":super::transcript_document::TRANSCRIPT_DOC_SCHEMA,
                "speakers":data.speakers.iter().zip(&speaker_ids).enumerate().map(|(index,(s,id))|serde_json::json!({"id":id,"label":s.label,"name":s.name,"match_source":"manual","created_at":data.created_at+index as i64,"updated_at":now,"aliases":[]})).collect::<Vec<_>>(),
                "segments":data.segments.iter().enumerate().map(|(index,s)|serde_json::json!({"id":Uuid::new_v4().to_string(),"start_ms":s.start_ms,"end_ms":s.end_ms,"text":s.text,"language":s.language,"speaker_id":s.speaker.map(|i|&speaker_ids[i]),"created_at":data.created_at+index as i64})).collect::<Vec<_>>(),
                "metadata":{"source":"personal_backup","asr_duration_ms":data.duration_ms}
            }))?;
            doc.metadata.stream_evidence = data.completion_state.as_ref().map(|state| {
                crate::live_transcript_buffer::TranscriptStreamEvidence {
                    completion_state: state.clone(),
                    ..Default::default()
                }
            });
            super::materialised_view::apply_transcript_document_in_transaction(
                &tx, meeting_id, &doc,
            )?;
            if let Some(path) = encrypted_path {
                let device: Option<String> = tx
                    .query_row(
                        "SELECT value FROM app_meta WHERE key=?1",
                        [super::INSTALL_DEVICE_ID_META_KEY],
                        |r| r.get(0),
                    )
                    .optional()?;
                tx.execute("INSERT INTO recording(id,meeting_id,status,encrypted_path,duration_ms,created_at,origin_device_id) VALUES (?1,?2,'done',?3,?4,?5,?6)",params![Uuid::new_v4().to_string(),meeting_id,path,data.duration_ms,data.created_at,device])?;
            }
            for (index, note) in data.notes.iter().enumerate() {
                tx.execute("INSERT INTO private_note(id,meeting_id,timestamp_ms,text,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?5)",params![Uuid::new_v4().to_string(),meeting_id,note.timestamp_ms,long_text_codec::encode_for_sqlite_if_beneficial(&note.text),now+index as i64])?;
            }
            if let Some(summary) = &data.summary {
                let sid = Uuid::new_v4().to_string();
                tx.execute("INSERT INTO summary(id,meeting_id,title,template,provider,created_at,fallback_notice) VALUES (?1,?2,?3,'general','personal_backup',?4,?5)",params![sid,meeting_id,summary.title,now,summary.fallback_notice])?;
                for (index, section) in summary.sections.iter().enumerate() {
                    tx.execute("INSERT INTO summary_section(id,summary_id,position,title,content) VALUES (?1,?2,?3,?4,?5)",params![Uuid::new_v4().to_string(),sid,index as i64,section.title,long_text_codec::encode_for_sqlite_if_beneficial(&section.content)])?;
                }
                for (index, text) in summary.action_items.iter().enumerate() {
                    tx.execute("INSERT INTO summary_action_item(id,summary_id,position,text) VALUES (?1,?2,?3,?4)",params![Uuid::new_v4().to_string(),sid,index as i64,long_text_codec::encode_for_sqlite_if_beneficial(text)])?;
                }
                for timestamp in &summary.timestamps {
                    tx.execute("INSERT INTO summary_timestamp(id,summary_id,label,time_s) VALUES (?1,?2,?3,?4)",params![Uuid::new_v4().to_string(),sid,timestamp.label,timestamp.time_s])?;
                }
            }
            tx.execute(
                "INSERT INTO app_meta(key,value) VALUES (?1,'1')",
                [format!("personal_backup_restored:{meeting_id}")],
            )?;
            super::refresh_meeting_search_row(&tx, meeting_id)?;
            Ok(())
        })();
        result.map_err(|_| {
            "Could not restore this recording. No library changes were saved.".to_string()
        })?;
        tx.commit()
            .map_err(|_| "Could not save the restored recording.".to_string())
    }
}
