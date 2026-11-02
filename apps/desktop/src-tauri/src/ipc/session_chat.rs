//! IPC commands for the AI Assistant chat feature (brief 0020).
//!
//! `send_chat_message` returns immediately and dispatches a worker thread
//! that calls the selected managed or personal provider, then emits a `chat-response` event.
//! This matches the non-blocking pattern used by `generate_summary`.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

use crate::db::{ChatMessageRow, DbHandle};

static CANCELLED_CHAT_MEETINGS: LazyLock<std::sync::Mutex<HashSet<String>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

fn provider_chat_history(
    rows: &[ChatMessageRow],
    current_user_message_id: &str,
) -> Vec<crate::session_chat_ai::ChatTurn> {
    let prior: Vec<&ChatMessageRow> = rows
        .iter()
        .filter(|row| row.id != current_user_message_id)
        .collect();
    let excluded: HashSet<usize> = prior
        .iter()
        .enumerate()
        .filter(|(_, row)| {
            if row.role != "assistant" {
                return false;
            }
            matches!(
                crate::session_chat_ai::classify_assistant_reply(&row.content),
                "verification_failed" | "not_in_capture"
            )
        })
        .flat_map(|(index, _)| {
            let question = index
                .checked_sub(1)
                .filter(|previous| prior[*previous].role == "user");
            std::iter::once(index).chain(question)
        })
        .collect();

    prior
        .iter()
        .enumerate()
        .filter(|(index, _)| !excluded.contains(index))
        .map(|(_, row)| crate::session_chat_ai::ChatTurn {
            role: row.role.clone(),
            content: row.content.clone(),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_chat_messages(
    meeting_id: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<Vec<ChatMessageRow>, String> {
    db.list_chat_messages_for_meeting(&meeting_id)
        .map_err(|e| e.to_string())
}

/// Clears all chat messages for a session (used by the "Clear chat" button).
#[tauri::command]
pub fn clear_chat_messages(meeting_id: String, db: State<'_, Arc<DbHandle>>) -> Result<(), String> {
    db.delete_chat_messages_for_meeting(&meeting_id)
        .map_err(|e| e.to_string())
}

/// Stops delivery and persistence for the current Assistant request. The
/// provider call may finish in its worker thread, but its result is discarded.
#[tauri::command]
pub fn cancel_chat_response(meeting_id: String) -> Result<(), String> {
    CANCELLED_CHAT_MEETINGS
        .lock()
        .map_err(|_| "Assistant cancellation lock poisoned".to_string())?
        .insert(meeting_id);
    Ok(())
}

/// Persists the user message and spawns an LLM call on a worker thread.
/// Returns immediately; the assistant reply arrives via the `chat-response` event.
#[tauri::command]
pub fn send_chat_message(
    meeting_id: String,
    content: String,
    app: AppHandle,
    db: State<'_, Arc<DbHandle>>,
    audio: State<'_, Arc<crate::audio::RecordingHandle>>,
) -> Result<String, String> {
    let content = content.trim().to_string();
    if content.is_empty() {
        return Err("Message cannot be empty.".into());
    }
    if let Ok(mut cancelled) = CANCELLED_CHAT_MEETINGS.lock() {
        cancelled.remove(&meeting_id);
    }

    let settings =
        super::settings::merge_settings_from_db(&db, super::settings::load_settings_from_disk());

    // Snapshot the live transcript buffer at the exact moment the user hits Send.
    // This gives the AI a point-in-time view: all speech captured up to now,
    // nothing that arrives later. For ended sessions the buffer is None and
    // the AI falls back to reading completed segments from SQLite.
    let live_snapshot = audio.live_transcript_if_matches(&meeting_id).map(|buf| {
        let segments = buf.snapshot_segments();
        let speakers = buf.snapshot_speakers_for_ui();
        let elapsed_ms = segments.iter().map(|s| s.end_ms as u64).max().unwrap_or(0);
        crate::session_chat_ai::LiveSnapshot {
            segments,
            speakers,
            elapsed_ms,
            stream_evidence: buf.stream_evidence_snapshot(),
        }
    });

    // Persist the user message immediately.
    let user_msg_id = Uuid::new_v4().to_string();
    db.insert_chat_message(&user_msg_id, &meeting_id, "user", &content, None)
        .map_err(|e| e.to_string())?;

    // Load conversation history for multi-turn context.
    let history_rows = db
        .list_chat_messages_for_meeting(&meeting_id)
        .map_err(|e| e.to_string())?;

    let assistant_msg_id = Uuid::new_v4().to_string();
    let db_arc = db.inner().clone();
    let meeting_id_clone = meeting_id.clone();
    let assistant_id_clone = assistant_msg_id.clone();
    let model = if crate::cloud::api_client::cloud_platform_configured()
        || crate::cloud::api_client::managed_release_build()
    {
        Some(settings.chat_model.trim().to_string())
    } else {
        crate::text_provider::chat_model_identity(&settings)
    };
    let user_msg_id_clone = user_msg_id.clone();

    std::thread::Builder::new()
        .name("lumen-chat-ai".into())
        .spawn(move || {
            // All rows except the one just inserted become prior context.
            //
            // LUM-0143: refusals are outcomes, not transcript evidence. Replaying
            // one teaches the provider that declining is the expected shape and
            // can anchor a later answer. Drop every verification failure or
            // audited absence together with its question; the complete
            // transcript is supplied again on every turn, so no source evidence
            // is lost and a retry remains a fresh attempt.
            let history = provider_chat_history(&history_rows, &user_msg_id_clone);

            let ask_started = std::time::Instant::now();
            let result = crate::session_chat_ai::send_chat(
                &settings,
                &db_arc,
                &meeting_id_clone,
                crate::APP_NAME,
                &history,
                &content,
                live_snapshot,
            );
            crate::ai_latency::log_ask_latency(crate::ai_latency::AskLatency {
                kind: "chat_session",
                retrieval_ms: 0,
                provider_ms: ask_started.elapsed().as_millis() as u64,
            });

            let cancelled = CANCELLED_CHAT_MEETINGS
                .lock()
                .map(|mut meetings| meetings.remove(&meeting_id_clone))
                .unwrap_or(false);
            if cancelled {
                return;
            }

            match result {
                Ok(reply) => {
                    let outcome = crate::session_chat_ai::classify_assistant_reply(&reply).into();
                    if let Err(e) = db_arc.insert_chat_message(
                        &assistant_id_clone,
                        &meeting_id_clone,
                        "assistant",
                        &reply,
                        model.as_deref(),
                    ) {
                        log::error!("[lumen] chat: failed to persist assistant message: {e}");
                    }
                    let _ = app.emit(
                        "chat-response",
                        ChatResponsePayload {
                            meeting_id: meeting_id_clone,
                            message_id: assistant_id_clone,
                            content: reply,
                            error: None,
                            outcome: Some(outcome),
                        },
                    );
                }
                Err(e) => {
                    log::error!("[lumen] chat: LLM call failed: {e}");
                    let _ = app.emit(
                        "chat-response",
                        ChatResponsePayload {
                            meeting_id: meeting_id_clone,
                            message_id: assistant_id_clone,
                            content: String::new(),
                            error: Some(e),
                            outcome: Some("service_failed".into()),
                        },
                    );
                }
            }
        })
        .map_err(|e| format!("Failed to spawn chat thread: {e}"))?;

    Ok(user_msg_id)
}

#[cfg(test)]
mod tests {
    use super::provider_chat_history;
    use crate::db::ChatMessageRow;

    fn row(id: &str, role: &str, content: &str, created_at: i64) -> ChatMessageRow {
        ChatMessageRow {
            id: id.into(),
            meeting_id: "meeting-1".into(),
            role: role.into(),
            content: content.into(),
            model: None,
            outcome: None,
            created_at,
        }
    }

    #[test]
    fn negative_outcomes_cannot_anchor_the_next_question() {
        let rows = vec![
            row("u1", "user", "Where did it happen?", 1),
            row("a1", "assistant", "Not found in this meeting.", 2),
            row("u2", "user", "Who owned it?", 3),
            row(
                "a2",
                "assistant",
                "I couldn't verify that answer against this meeting's transcript, so I didn't show it. This does not necessarily mean the topic was absent. Retry with evidence or ask a more specific question.",
                4,
            ),
            row("u3", "user", "What was the water like?", 5),
        ];

        let history = provider_chat_history(&rows, "u3");

        assert!(
            history.is_empty(),
            "absence and verification-failure pairs must not enter provider history"
        );
    }

    #[test]
    fn supported_turns_remain_in_history_without_the_current_question() {
        let rows = vec![
            row("u1", "user", "What changed?", 1),
            row("a1", "assistant", "The date moved. [00:12]", 2),
            row("u2", "user", "What is next?", 3),
        ];

        let history = provider_chat_history(&rows, "u2");

        assert_eq!(history.len(), 2);
        assert_eq!(history[0].content, "What changed?");
        assert_eq!(history[1].content, "The date moved. [00:12]");
    }
}

// ---------------------------------------------------------------------------
// Event payload
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatResponsePayload {
    pub meeting_id: String,
    pub message_id: String,
    pub content: String,
    pub error: Option<String>,
    pub outcome: Option<String>,
}

/// Ask across the whole meeting library (LUM-0059 Stage A). Single-turn:
/// retrieval → snippets-only prompt → provider → tagged-citation guard, on a
/// blocking worker so the provider round-trip never stalls the main thread.
#[tauri::command]
pub async fn ask_across_meetings(
    query: String,
    db: State<'_, Arc<DbHandle>>,
) -> Result<crate::cross_meeting_chat::CrossMeetingAnswer, String> {
    let query = query.trim().to_string();
    if query.is_empty() {
        return Err("Question cannot be empty.".into());
    }
    let db = db.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let settings = super::settings::merge_settings_from_db(
            &db,
            super::settings::load_settings_from_disk(),
        );
        crate::cross_meeting_chat::ask_across_meetings(&settings, &db, crate::APP_NAME, &query)
    })
    .await
    .map_err(|e| format!("cross-meeting worker: {e}"))?
}
