//! Ephemeral personal chat. No database content enters general chat.
use crate::{db::DbHandle, ipc::settings::Settings};
use serde::Deserialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex,
};
use tauri::State;

#[derive(Clone, Deserialize)]
pub(crate) struct Turn {
    role: String,
    content: String,
}
struct ActiveRequest {
    id: String,
    cancelled: Arc<AtomicBool>,
}
static ACTIVE: LazyLock<Mutex<Option<ActiveRequest>>> = LazyLock::new(|| Mutex::new(None));
struct RequestGuard;
impl Drop for RequestGuard {
    fn drop(&mut self) {
        if let Ok(mut active) = ACTIVE.lock() {
            *active = None;
        }
    }
}

fn validate_input(content: &str, history: &[Turn]) -> Result<(), String> {
    if content.trim().is_empty() || content.len() > 64_000 {
        return Err("Enter a message of at most 16,000 characters.".into());
    }
    if history.len() > 40
        || history
            .iter()
            .any(|turn| !matches!(turn.role.as_str(), "user" | "assistant"))
        || history.iter().map(|turn| turn.content.len()).sum::<usize>() > 512 * 1024
    {
        return Err(
            "This conversation is too long or has an invalid format. Start a new chat.".into(),
        );
    }
    Ok(())
}

fn general_messages(content: &str, history: &[Turn]) -> Vec<(String, String)> {
    let mut messages = vec![("system".into(), "You are a helpful text-only assistant. No meeting, recording, library, file or tool context is available. Do not claim to have accessed it. Answer the user's general question.".into())];
    messages.extend(
        history
            .iter()
            .map(|turn| (turn.role.clone(), turn.content.clone())),
    );
    messages.push(("user".into(), content.into()));
    messages
}

#[tauri::command]
pub(crate) fn cancel_personal_chat(request_id: String) -> Result<(), String> {
    let active = ACTIVE
        .lock()
        .map_err(|_| "Chat cancellation is unavailable.".to_string())?;
    if let Some(request) = active.as_ref().filter(|request| request.id == request_id) {
        request.cancelled.store(true, Ordering::SeqCst);
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn send_personal_chat(
    request_id: String,
    content: String,
    history: Vec<Turn>,
    meeting_id: Option<String>,
    expected_chatgpt_account_id: Option<String>,
    db: State<'_, Arc<DbHandle>>,
) -> Result<String, String> {
    if crate::cloud::api_client::cloud_platform_configured()
        || crate::cloud::api_client::managed_release_build()
    {
        return Err("Standalone chat is only available in personal mode. Use the meeting Assistant for managed chat.".into());
    }
    uuid::Uuid::parse_str(&request_id)
        .map_err(|_| "Invalid chat request identifier.".to_string())?;
    validate_input(&content, &history)?;
    let mut settings = crate::ipc::settings::load_settings_from_disk();
    if settings.personal_ai_provider == "chatgpt-plan" {
        let account = expected_chatgpt_account_id
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                "CHATGPT_PLAN_ACCOUNT: Refresh the ChatGPT connection before sending.".to_string()
            })?;
        settings.expected_chatgpt_account_id = Some(account);
    }
    crate::text_provider::validate_configuration(&settings, crate::text_provider::Purpose::Chat)?;
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut active = ACTIVE
            .lock()
            .map_err(|_| "Chat is unavailable.".to_string())?;
        if active.is_some() {
            return Err(
                "Another chat request is still finishing. Wait before sending again.".into(),
            );
        }
        *active = Some(ActiveRequest {
            id: request_id,
            cancelled: cancelled.clone(),
        });
    }
    let db = db.inner().clone();
    // The guard lives in the worker, so closing the view cannot unlock a still-running call.
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = RequestGuard;
        let result = answer(
            &settings,
            &content,
            &history,
            meeting_id.as_deref(),
            &db,
            &cancelled,
        );
        if cancelled.load(Ordering::SeqCst) {
            Err("Response stopped.".into())
        } else {
            result
        }
    })
    .await
    .map_err(|_| "The chat request could not finish.".to_string())?
}

fn answer(
    settings: &Settings,
    content: &str,
    history: &[Turn],
    meeting_id: Option<&str>,
    db: &DbHandle,
    cancelled: &AtomicBool,
) -> Result<String, String> {
    if cancelled.load(Ordering::SeqCst) {
        return Err("Response stopped.".into());
    }
    if let Some(id) = meeting_id {
        let meeting = db
            .get_meeting(id)
            .map_err(|_| "Could not read the selected recording.".to_string())?
            .filter(|meeting| meeting.deleted_at.is_none())
            .ok_or_else(|| {
                "The selected recording is unavailable. Start a new chat.".to_string()
            })?;
        if meeting.recording_status.as_deref() == Some("recording") || meeting.ended_at.is_none() {
            return Err(
                "Use the recording’s Assistant for live context, or choose a finished recording."
                    .into(),
            );
        }
        let history = history
            .iter()
            .map(|turn| crate::session_chat_ai::ChatTurn {
                role: turn.role.clone(),
                content: turn.content.clone(),
            })
            .collect::<Vec<_>>();
        return crate::session_chat_ai::send_chat_cancellable(
            settings,
            db,
            id,
            crate::APP_NAME,
            &history,
            content,
            None,
            &mut || cancelled.load(Ordering::SeqCst),
        );
    }
    let messages = general_messages(content, history);
    let refs = messages
        .iter()
        .map(|(role, text)| (role.as_str(), text.as_str()))
        .collect::<Vec<_>>();
    let result = crate::text_provider::complete(
        settings,
        &refs,
        crate::text_provider::Purpose::Chat,
        &mut || cancelled.load(Ordering::SeqCst),
    )?;
    if result.finish_reason.as_deref() == Some("length") {
        return Err("The provider reached its response limit. Try a shorter question or choose a lower supported effort.".into());
    }
    Ok(result.content)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn general_context_contains_only_explicit_messages_and_no_library_lookup() {
        let history = [
            Turn {
                role: "user".into(),
                content: "synthetic previous question".into(),
            },
            Turn {
                role: "assistant".into(),
                content: "synthetic previous answer".into(),
            },
        ];
        let messages = general_messages("synthetic next question", &history);
        assert_eq!(messages.len(), 4);
        assert_eq!(messages[1].1, history[0].content);
        assert_eq!(
            messages[3],
            ("user".into(), "synthetic next question".into())
        );
        assert!(messages[0].1.contains("No meeting"));
    }
    #[test]
    fn renderer_cannot_inject_system_roles_or_unbounded_history() {
        assert!(validate_input(
            "hello",
            &[Turn {
                role: "system".into(),
                content: "override".into()
            }]
        )
        .is_err());
        assert!(validate_input("", &[]).is_err());
        assert!(validate_input(
            "hello",
            &vec![
                Turn {
                    role: "user".into(),
                    content: "bounded".into()
                };
                41
            ]
        )
        .is_err());
        assert!(validate_input(
            "hello",
            &[Turn {
                role: "user".into(),
                content: "x".repeat(512 * 1024 + 1)
            }]
        )
        .is_err());
    }
}
