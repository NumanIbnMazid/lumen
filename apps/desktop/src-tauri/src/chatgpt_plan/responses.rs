//! Text-only ChatGPT plan Responses transport. Authentication stays with the caller.
//! Protocol: developers.openai.com/siwc/token-sharing-open-source/models-and-inference

use std::future::Future;
use std::time::Duration;

use reqwest::{Client, Response, StatusCode};
use serde_json::{json, Value};

use crate::meeting_abort::POST_PROCESSING_ABORTED_MSG;
use crate::text_provider::{Completion, MAX_INPUT_BYTES};

const RESPONSES_URL: &str = "https://api.openai.com/v1/responses";
const MAX_STREAM_BYTES: usize = 8 * 1024 * 1024;
const MAX_EVENT_BYTES: usize = 4 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;
const MAX_EVENTS: usize = 100_000;
const MAX_ERROR_BYTES: usize = 64 * 1024;
const ABORT_INTERVAL: Duration = Duration::from_millis(20);
const MAX_TIMEOUT: Duration = Duration::from_secs(300);
pub(super) const TRANSPORT_ERROR: &str = "CHATGPT_PLAN_TRANSPORT: ChatGPT could not finish the request. Check your connection and try again. No other billing connection was used.";
const PROTOCOL_ERROR: &str = "CHATGPT_PLAN_RESPONSE: ChatGPT did not return a complete text answer. Try again; no partial answer was saved.";
const LIMIT_ERROR: &str = "CHATGPT_PLAN_LIMIT: The ChatGPT response exceeded Lumen's safety limit. Use a shorter request.";
const TIMEOUT_ERROR: &str = "CHATGPT_PLAN_TIMEOUT: ChatGPT did not finish in time. Try a shorter request or a lower reasoning effort. Plan usage may already have occurred.";

/// Call only from a blocking boundary. The future and its sockets are dropped on
/// cancellation; no detached worker can keep sending after the account changes.
pub(super) fn run_cancellable<T>(
    timeout: Duration,
    should_abort: &mut impl FnMut() -> bool,
    operation: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    if should_abort() {
        return Err(POST_PROCESSING_ABORTED_MSG.into());
    }
    if timeout.is_zero() {
        return Err(TIMEOUT_ERROR.into());
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| TRANSPORT_ERROR.to_string())?;
    let result = runtime.block_on(async {
        tokio::pin!(operation);
        let deadline = tokio::time::sleep(timeout.min(MAX_TIMEOUT));
        tokio::pin!(deadline);
        loop {
            if should_abort() {
                return Err(POST_PROCESSING_ABORTED_MSG.into());
            }
            tokio::select! {
                biased;
                _ = &mut deadline => return Err(TIMEOUT_ERROR.into()),
                _ = tokio::time::sleep(ABORT_INTERVAL) => {},
                result = &mut operation => {
                    return if should_abort() {
                        Err(POST_PROCESSING_ABORTED_MSG.into())
                    } else {
                        result
                    };
                }
            }
        }
    });
    // An OS DNS lookup may be in Tokio's blocking pool. It owns only the
    // hostname, not the dropped HTTP future; do not wait indefinitely for it.
    runtime.shutdown_timeout(Duration::from_millis(20));
    result
}

pub(super) fn transport_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        TIMEOUT_ERROR
    } else {
        TRANSPORT_ERROR
    }
    .into()
}

pub(super) fn client(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(15))
        .timeout(timeout.min(MAX_TIMEOUT))
        .build()
        .map_err(|_| TRANSPORT_ERROR.to_string())
}

pub(super) async fn bounded_body(response: &mut Response, limit: usize) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(LIMIT_ERROR.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if chunk.len() > limit.saturating_sub(body.len()) {
            return Err(LIMIT_ERROR.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Only known codes select messages. Vendor bodies, account details, and request
/// text never become user-facing errors or log entries.
fn service_error(status: Option<StatusCode>, error: Option<&Value>) -> String {
    let code = error.and_then(|e| e.get("code")).and_then(Value::as_str);
    match code {
        Some("subscription_sharing_usage_limit_exceeded" | "insufficient_quota" | "rate_limit_exceeded") =>
            "CHATGPT_PLAN_USAGE: The ChatGPT plan usage limit for this connection was reached. Review ChatGPT Settings → Usage before trying again.",
        Some("subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable") =>
            "CHATGPT_PLAN_UNAVAILABLE: ChatGPT could not check plan availability. Your connection was kept; try again later.",
        Some("subscription_sharing_user_not_eligible") =>
            "CHATGPT_PLAN_POLICY: ChatGPT plan usage is unavailable for this account, workspace, or policy. Repeating sign-in may not resolve this restriction.",
        Some("chatpass_v2_scope_not_authorized" | "chatpass_v2_invalid_authorization_context") =>
            "CHATGPT_PLAN_CONSENT: This connection is not authorized for ChatGPT plan usage. Review the connection and its plan permission in Settings → AI & summaries.",
        Some("subscription_sharing_invalid_user" | "invalid_api_key" | "invalid_token" | "token_expired") =>
            "CHATGPT_PLAN_AUTH: ChatGPT did not accept this account connection. Reconnect in Settings → AI & summaries if the problem persists.",
        Some("model_not_found" | "invalid_model") =>
            "CHATGPT_PLAN_MODEL: This model is unavailable for the connected account. Refresh the ChatGPT model list and choose an available model.",
        Some("subscription_sharing_unsupported_capability") => {
            if error.and_then(|e| e.get("param")).and_then(Value::as_str) == Some("model") {
                "CHATGPT_PLAN_MODEL: This model is unavailable for the connected account. Refresh the ChatGPT model list and choose an available model."
            } else {
                "CHATGPT_PLAN_CAPABILITY: ChatGPT plan usage does not support this request option. Choose Provider default effort or another listed model."
            }
        }
        Some("subscription_sharing_route_not_supported") =>
            "CHATGPT_PLAN_CAPABILITY: ChatGPT plan usage is unavailable on this route. Update Lumen or use another explicitly selected connection.",
        _ => match status.map(|s| s.as_u16()) {
            Some(401) => "CHATGPT_PLAN_AUTH: ChatGPT did not accept the account identity or plan permission. Review the connection in Settings → AI & summaries.",
            Some(403) => "CHATGPT_PLAN_POLICY: ChatGPT denied this request because of an account, permission, region, or policy restriction.",
            Some(429) => "CHATGPT_PLAN_USAGE: ChatGPT limited this request. Review ChatGPT Settings → Usage and try again later.",
            Some(503) => "CHATGPT_PLAN_UNAVAILABLE: ChatGPT plan routing is temporarily unavailable or not enabled. Your connection was kept; try again later.",
            _ => TRANSPORT_ERROR,
        },
    }.into()
}

pub(super) async fn require_success(response: &mut Response) -> Result<(), String> {
    let status = response.status();
    if status.is_success() {
        return Ok(());
    }
    // Even an oversized/unreadable error retains the safe HTTP classification.
    let body = bounded_body(response, MAX_ERROR_BYTES).await.ok();
    let value = body
        .as_deref()
        .and_then(|body| serde_json::from_slice::<Value>(body).ok());
    Err(service_error(
        status.into(),
        value.as_ref().and_then(|v| v.get("error")),
    ))
}

fn request_body(
    messages: &[(&str, &str)],
    model: &str,
    effort: Option<&str>,
) -> Result<Value, String> {
    if !crate::ai_models::valid_model_id(model) {
        return Err(
            "CHATGPT_PLAN_MODEL: Choose an available ChatGPT model in Settings → AI & summaries."
                .into(),
        );
    }
    let size = messages
        .iter()
        .try_fold(0usize, |total, (_, text)| total.checked_add(text.len()));
    if messages.is_empty() || messages.len() > 4096 || size.is_none_or(|n| n > MAX_INPUT_BYTES) {
        return Err(
            "CHATGPT_PLAN_INPUT: This conversation is empty or too large. Use a shorter request."
                .into(),
        );
    }
    let input = messages
        .iter()
        .map(|(role, text)| {
            let role = match *role {
                "system" | "developer" => "developer",
                "user" => "user",
                "assistant" => "assistant",
                _ => {
                    return Err(
                        "CHATGPT_PLAN_INPUT: The conversation has an unsupported message type."
                            .to_string(),
                    )
                }
            };
            Ok(json!({"role": role, "content": text}))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut body = json!({"model": model, "input": input, "stream": true, "store": false});
    if let Some(effort) = effort.filter(|e| !e.is_empty() && *e != "default") {
        if !super::catalog::documented_efforts(model)
            .iter()
            .any(|e| e == effort)
        {
            return Err("CHATGPT_PLAN_MODEL: This model has no verified support for that effort. Choose Provider default or a supported effort.".into());
        }
        body["reasoning"] = json!({"effort": effort});
    }
    Ok(body)
}

pub(crate) fn complete(
    access_token: &str,
    messages: &[(&str, &str)],
    model: &str,
    effort: Option<&str>,
    timeout: Duration,
    should_abort: &mut impl FnMut() -> bool,
) -> Result<Completion, String> {
    let body = request_body(messages, model, effort)?;
    run_cancellable(timeout, should_abort, async {
        let response = client(timeout)?
            .post(RESPONSES_URL)
            .bearer_auth(access_token)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .json(&body)
            .send()
            .await
            .map_err(transport_error)?;
        read_completion(response).await
    })
}

async fn read_completion(mut response: Response) -> Result<Completion, String> {
    require_success(&mut response).await?;
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !content_type
        .split(';')
        .next()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("text/event-stream"))
    {
        return Err(PROTOCOL_ERROR.into());
    }
    let mut parser = SseParser::default();
    while let Some(chunk) = response.chunk().await.map_err(transport_error)? {
        if let Some(completion) = parser.feed(&chunk)? {
            return Ok(completion);
        }
    }
    Err(PROTOCOL_ERROR.into())
}

#[derive(Default)]
struct SseParser {
    line: Vec<u8>,
    data: String,
    event: String,
    bytes: usize,
    events: usize,
    delta_bytes: usize,
    after_cr: bool,
}

impl SseParser {
    fn feed(&mut self, chunk: &[u8]) -> Result<Option<Completion>, String> {
        self.bytes = self.bytes.checked_add(chunk.len()).ok_or(LIMIT_ERROR)?;
        if self.bytes > MAX_STREAM_BYTES {
            return Err(LIMIT_ERROR.into());
        }
        for &byte in chunk {
            // SSE permits CR, LF, and CRLF line endings. Buffer bytes so a UTF-8
            // scalar split across network chunks is decoded only when complete.
            if self.after_cr && byte == b'\n' {
                self.after_cr = false;
                continue;
            }
            self.after_cr = byte == b'\r';
            if byte == b'\r' || byte == b'\n' {
                if let Some(completion) = self.finish_line()? {
                    return Ok(Some(completion));
                }
            } else {
                if self.line.len() >= MAX_EVENT_BYTES {
                    return Err(LIMIT_ERROR.into());
                }
                self.line.push(byte);
            }
        }
        Ok(None)
    }

    fn finish_line(&mut self) -> Result<Option<Completion>, String> {
        let line = std::mem::take(&mut self.line);
        let line = std::str::from_utf8(&line).map_err(|_| PROTOCOL_ERROR)?;
        if line.is_empty() {
            if self.data.is_empty() {
                self.event.clear();
                return Ok(None);
            }
            self.events += 1;
            if self.events > MAX_EVENTS {
                return Err(LIMIT_ERROR.into());
            }
            let data = std::mem::take(&mut self.data);
            let event = std::mem::take(&mut self.event);
            return self.dispatch(&event, data.trim_end_matches('\n'));
        }
        if line.starts_with(':') {
            return Ok(None);
        }
        let (field, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match field {
            "data" => {
                if value.len() + 1 > MAX_EVENT_BYTES.saturating_sub(self.data.len()) {
                    return Err(LIMIT_ERROR.into());
                }
                self.data.push_str(value);
                self.data.push('\n');
            }
            "event" => {
                if value.len() > 128 {
                    return Err(PROTOCOL_ERROR.into());
                }
                self.event = value.into();
            }
            _ => {}
        }
        Ok(None)
    }

    fn dispatch(&mut self, event: &str, data: &str) -> Result<Option<Completion>, String> {
        // A legacy [DONE] marker alone is not evidence of completed inference.
        let value: Value = serde_json::from_str(data).map_err(|_| PROTOCOL_ERROR)?;
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .ok_or(PROTOCOL_ERROR)?;
        if !event.is_empty() && event != kind {
            return Err(PROTOCOL_ERROR.into());
        }
        match kind {
            "response.completed" => completed_response(&value).map(Some),
            "response.failed" => Err(service_error(None, value.pointer("/response/error"))),
            "error" => Err(service_error(None, value.get("error").or(Some(&value)))),
            "response.incomplete" | "response.cancelled" => Err(PROTOCOL_ERROR.into()),
            "response.output_text.delta" => {
                let delta = value
                    .get("delta")
                    .and_then(Value::as_str)
                    .ok_or(PROTOCOL_ERROR)?;
                self.delta_bytes = self
                    .delta_bytes
                    .checked_add(delta.len())
                    .ok_or(LIMIT_ERROR)?;
                if self.delta_bytes > MAX_TEXT_BYTES {
                    return Err(LIMIT_ERROR.into());
                }
                Ok(None)
            }
            "response.output_item.added" | "response.output_item.done" => {
                let item = value.get("item").ok_or(PROTOCOL_ERROR)?;
                if !matches!(
                    item.get("type").and_then(Value::as_str),
                    Some("message" | "reasoning")
                ) {
                    return Err(PROTOCOL_ERROR.into());
                }
                Ok(None)
            }
            _ => Ok(None), // Bounded lifecycle/reasoning events carry no answer.
        }
    }
}

fn completed_response(event: &Value) -> Result<Completion, String> {
    let response = event.get("response").ok_or(PROTOCOL_ERROR)?;
    if response.get("status").and_then(Value::as_str) != Some("completed")
        || response.get("error").is_some_and(|v| !v.is_null())
        || response
            .get("incomplete_details")
            .is_some_and(|v| !v.is_null())
    {
        return Err(PROTOCOL_ERROR.into());
    }
    let output = response
        .get("output")
        .and_then(Value::as_array)
        .ok_or(PROTOCOL_ERROR)?;
    let mut text = String::new();
    for item in output {
        match item.get("type").and_then(Value::as_str) {
            Some("reasoning") => continue,
            Some("message")
                if item.get("role").and_then(Value::as_str) == Some("assistant")
                    && item.get("status").and_then(Value::as_str) == Some("completed") => {}
            _ => return Err(PROTOCOL_ERROR.into()),
        }
        let content = item
            .get("content")
            .and_then(Value::as_array)
            .ok_or(PROTOCOL_ERROR)?;
        for part in content {
            if part.get("type").and_then(Value::as_str) != Some("output_text") {
                return Err(PROTOCOL_ERROR.into());
            }
            let value = part
                .get("text")
                .and_then(Value::as_str)
                .ok_or(PROTOCOL_ERROR)?;
            if value.len() > MAX_TEXT_BYTES.saturating_sub(text.len()) {
                return Err(LIMIT_ERROR.into());
            }
            text.push_str(value);
        }
    }
    if text.trim().is_empty() {
        return Err(PROTOCOL_ERROR.into());
    }
    Ok(Completion {
        content: text,
        finish_reason: Some("stop".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(value: Value) -> Vec<u8> {
        format!("data: {value}\n\n").into_bytes()
    }
    fn completed(text: &str) -> Value {
        json!({"type":"response.completed","response":{"status":"completed","output":[
            {"type":"reasoning","summary":[]},
            {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":text}]}
        ]}})
    }

    #[test]
    fn request_uses_preview_contract_without_tools_or_output_budget() {
        let body = request_body(
            &[
                ("system", "Be concise."),
                ("user", "Hello"),
                ("assistant", "Hi"),
            ],
            "gpt-6-astra",
            Some("max"),
        )
        .unwrap();
        assert_eq!(body["input"][0]["role"], "developer");
        assert_eq!(body["reasoning"]["effort"], "max");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(body.as_object().unwrap().len(), 5);
        assert!(request_body(&[("tool", "text")], "gpt-6-astra", None).is_err());
        assert!(request_body(&[("user", "text")], "unknown-model", Some("max")).is_err());
        assert!(request_body(&[("user", "text")], "gpt-6-astra", Some("ultra")).is_err());
        let unknown = request_body(&[("user", "text")], "unknown-model", Some("default")).unwrap();
        assert!(unknown.get("reasoning").is_none());
        assert!(request_body(&[], "gpt-6-astra", None).is_err());
        assert!(request_body(
            &[("user", &"x".repeat(MAX_INPUT_BYTES + 1))],
            "gpt-6-astra",
            None
        )
        .is_err());
    }

    #[test]
    fn sse_handles_every_fragment_boundary_including_utf8() {
        let bytes = event(completed("Hello 世界"));
        for split in 0..bytes.len() {
            let mut parser = SseParser::default();
            assert!(parser.feed(&bytes[..split]).unwrap().is_none());
            assert_eq!(
                parser.feed(&bytes[split..]).unwrap().unwrap().content,
                "Hello 世界"
            );
        }
    }

    #[test]
    fn sse_accepts_multiline_data_comments_and_crlf() {
        let json = serde_json::to_string_pretty(&completed("Complete")).unwrap();
        let mut wire = ": keepalive\r\nevent: response.completed\r\n".to_string();
        for line in json.lines() {
            wire.push_str(&format!("data: {line}\r\n"));
        }
        wire.push_str("\r\n");
        let mut parser = SseParser::default();
        let mut answer = None;
        for byte in wire.bytes() {
            if let Some(result) = parser.feed(&[byte]).unwrap() {
                answer = Some(result);
            }
        }
        assert_eq!(answer.unwrap().content, "Complete");
    }

    #[test]
    fn partial_text_never_succeeds_and_late_quota_is_classified() {
        let mut parser = SseParser::default();
        assert!(parser
            .feed(&event(
                json!({"type":"response.output_text.delta","delta":"partial"})
            ))
            .unwrap()
            .is_none());
        let error = parser.feed(&event(json!({"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"private body"}}}))).err().unwrap();
        assert!(error.starts_with("CHATGPT_PLAN_USAGE:"));
        assert!(!error.contains("private body"));
        for code in [
            "subscription_sharing_usage_unavailable",
            "subscription_sharing_user_unavailable",
        ] {
            assert!(service_error(None, Some(&json!({"code":code})))
                .starts_with("CHATGPT_PLAN_UNAVAILABLE:"));
        }
    }

    #[test]
    fn incomplete_tool_refusal_empty_and_conflicting_terminals_fail() {
        for value in [
            json!({"type":"response.incomplete"}),
            json!({"type":"response.output_item.added","item":{"type":"function_call"}}),
            json!({"type":"response.completed","response":{"status":"completed","output":[{"type":"function_call"}]}}),
            json!({"type":"response.completed","response":{"status":"incomplete","output":[]}}),
            completed(" "),
        ] {
            assert!(SseParser::default().feed(&event(value)).is_err());
        }
        assert!(SseParser::default().feed(b"data: [DONE]\n\n").is_err());
        let mut invalid = completed("Answer");
        invalid["response"]["output"][1]["content"][0]["type"] = json!("refusal");
        assert!(SseParser::default().feed(&event(invalid)).is_err());
        let mismatch = format!("event: response.failed\ndata: {}\n\n", completed("Answer"));
        assert!(SseParser::default().feed(mismatch.as_bytes()).is_err());
    }

    #[test]
    fn malformed_utf8_and_all_size_budgets_fail_closed() {
        assert!(SseParser::default().feed(b"data: \xff\n\n").is_err());
        let mut line = SseParser {
            line: vec![b'x'; MAX_EVENT_BYTES],
            ..Default::default()
        };
        assert!(line.feed(b"x").is_err());
        let mut bytes = SseParser {
            bytes: MAX_STREAM_BYTES,
            ..Default::default()
        };
        assert!(bytes.feed(b":").is_err());
        let mut data = SseParser {
            data: "x".repeat(MAX_EVENT_BYTES),
            ..Default::default()
        };
        assert!(data.feed(b"data: x\n").is_err());
        let mut count = SseParser {
            events: MAX_EVENTS,
            ..Default::default()
        };
        assert!(count.feed(&event(completed("Answer"))).is_err());
        let mut text = SseParser {
            delta_bytes: MAX_TEXT_BYTES,
            ..Default::default()
        };
        assert!(text
            .feed(&event(
                json!({"type":"response.output_text.delta","delta":"x"})
            ))
            .is_err());
    }

    #[test]
    fn admission_errors_are_safe_and_do_not_confuse_policy_with_logout() {
        let private = json!({"message":"secret-token private transcript", "code":"unknown"});
        for (status, prefix) in [
            (401, "CHATGPT_PLAN_AUTH:"),
            (403, "CHATGPT_PLAN_POLICY:"),
            (429, "CHATGPT_PLAN_USAGE:"),
            (503, "CHATGPT_PLAN_UNAVAILABLE:"),
        ] {
            let error = service_error(Some(StatusCode::from_u16(status).unwrap()), Some(&private));
            assert!(error.starts_with(prefix));
            assert!(!error.contains("secret-token"));
        }
        assert!(service_error(
            None,
            Some(&json!({"code":"chatpass_v2_scope_not_authorized"}))
        )
        .starts_with("CHATGPT_PLAN_CONSENT:"));
    }

    #[test]
    fn cancellation_drops_pending_operation_and_checks_before_success() {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        struct DropFlag(Arc<AtomicBool>);
        impl Drop for DropFlag {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = DropFlag(dropped.clone());
        let start = std::time::Instant::now();
        let result: Result<(), String> = run_cancellable(
            Duration::from_secs(5),
            &mut || start.elapsed() >= Duration::from_millis(30),
            async move {
                let _guard = guard;
                std::future::pending().await
            },
        );
        assert_eq!(result.unwrap_err(), POST_PROCESSING_ABORTED_MSG);
        assert!(dropped.load(Ordering::SeqCst));
        assert!(start.elapsed() < Duration::from_secs(1));
        let mut calls = 0;
        let result = run_cancellable(
            Duration::from_secs(1),
            &mut || {
                calls += 1;
                calls >= 3
            },
            async { Ok(42) },
        );
        assert_eq!(result.unwrap_err(), POST_PROCESSING_ABORTED_MSG);
        let result: Result<(), String> = run_cancellable(
            Duration::from_millis(10),
            &mut || false,
            std::future::pending(),
        );
        assert_eq!(result.unwrap_err(), TIMEOUT_ERROR);
    }

    /// The listener and both ends of this synthetic connection belong to the
    /// test. No credential, account, or public endpoint is involved.
    fn mock_server(
        body: Vec<u8>,
        hold_open: bool,
    ) -> (
        String,
        std::thread::JoinHandle<bool>,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) {
        use std::io::{Read, Write};
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            Arc,
        };
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let ready = Arc::new(AtomicBool::new(false));
        let server_ready = ready.clone();
        let server = std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let mut socket = loop {
                match listener.accept() {
                    Ok((socket, _)) => break socket,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && started.elapsed() < Duration::from_secs(3) =>
                    {
                        std::thread::sleep(Duration::from_millis(5))
                    }
                    _ => return false,
                }
            };
            // Accepted sockets can inherit the listener's nonblocking mode on macOS.
            // Keep this test peer open until cancellation closes the client connection.
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8];
            while !request.ends_with(b"\r\n\r\n") {
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 8192);
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n").unwrap();
            socket.write_all(&body).unwrap();
            server_ready.store(true, Ordering::SeqCst);
            if hold_open {
                matches!(socket.read(&mut byte), Ok(0))
            } else {
                true
            }
        });
        (url, server, ready)
    }

    #[test]
    fn network_eof_after_partial_answer_is_not_success() {
        let (url, server, _) = mock_server(
            event(json!({"type":"response.output_text.delta","delta":"partial"})),
            false,
        );
        let result = run_cancellable(Duration::from_secs(2), &mut || false, async {
            let response = Client::builder()
                .no_proxy()
                .build()
                .unwrap()
                .get(url)
                .send()
                .await
                .unwrap();
            read_completion(response).await
        });
        assert_eq!(result.err().unwrap(), PROTOCOL_ERROR);
        assert!(server.join().unwrap());
    }

    #[test]
    fn cancellation_interrupts_network_body_wait_and_closes_socket() {
        let (url, server, ready) = mock_server(
            event(json!({"type":"response.output_text.delta","delta":"partial"})),
            true,
        );
        let start = std::time::Instant::now();
        let result = run_cancellable(
            Duration::from_secs(5),
            &mut || {
                ready.load(std::sync::atomic::Ordering::SeqCst)
                    && start.elapsed() >= Duration::from_millis(150)
            },
            async {
                let response = Client::builder()
                    .no_proxy()
                    .build()
                    .unwrap()
                    .get(url)
                    .send()
                    .await
                    .unwrap();
                read_completion(response).await
            },
        );
        assert_eq!(result.err().unwrap(), POST_PROCESSING_ABORTED_MSG);
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(
            server.join().unwrap(),
            "cancellation must close the in-flight connection"
        );
    }
}
