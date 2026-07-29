//! IPC commands for the AI Assistant chat feature (brief 0020).
//!
//! `send_chat_message` returns immediately and dispatches a worker thread
//! that calls the AssemblyAI LLM Gateway, then emits a `chat-response` event.
//! This matches the non-blocking pattern used by `generate_summary`.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

use crate::db::{ChatMessageRow, DbHandle};

static CANCELLED_CHAT_MEETINGS: LazyLock<std::sync::Mutex<HashSet<String>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashSet::new()));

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
    let model = settings.chat_model.trim().to_string();
    let user_msg_id_clone = user_msg_id.clone();

    std::thread::Builder::new()
        .name("lumen-chat-ai".into())
        .spawn(move || {
            // All rows except the one just inserted become prior context.
            //
            // LUM-0143: a verification failure is this app's own text, not the
            // model's answer, and it says nothing about the meeting. Replaying it
            // as assistant context taught the model that declining was the
            // expected shape — the owner re-asked one question three times and
            // got three identical refusals. Drop each failure together with the
            // question that produced it, so a retry is a genuinely fresh attempt
            // and never leaves two user turns adjacent. True source-silence
            // answers ("Not found in this meeting.") are kept: those are real,
            // grounded outcomes.
            let prior: Vec<&ChatMessageRow> = history_rows
                .iter()
                .filter(|r| r.id != user_msg_id_clone)
                .collect();
            let poisoned: HashSet<usize> = prior
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.role == "assistant"
                        && crate::session_chat_ai::classify_assistant_reply(&r.content)
                            == "verification_failed"
                })
                .flat_map(|(index, _)| {
                    let question = index
                        .checked_sub(1)
                        .filter(|prev| prior[*prev].role == "user");
                    std::iter::once(index).chain(question)
                })
                .collect();
            let history: Vec<crate::session_chat_ai::ChatTurn> = prior
                .iter()
                .enumerate()
                .filter(|(index, _)| !poisoned.contains(index))
                .map(|(_, r)| crate::session_chat_ai::ChatTurn {
                    role: r.role.clone(),
                    content: r.content.clone(),
                })
                .collect();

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
                        Some(&model),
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
