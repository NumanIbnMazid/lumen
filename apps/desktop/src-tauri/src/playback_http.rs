//! Loopback HTTP server for session audio playback on Windows WebView2.
//!
//! WebView2 often rejects Tauri `asset://` and large in-memory blob URLs for `<audio>`
//! (`MEDIA_ERR_SRC_NOT_SUPPORTED`). Serving decrypted WAV over `http://127.0.0.1` with
//! `Content-Type: audio/wav` and byte-range support matches what Chromium expects.

use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

use serde::Serialize;
use tiny_http::{Header, Method, Response, Server, StatusCode};

use crate::ipc::pipeline::validated_playback_plaintext_path;

const TOKEN_TTL: Duration = Duration::from_secs(2 * 60 * 60);
const MAX_RANGE_CHUNK_BYTES: usize = 512 * 1024;

static SERVER_PORT: OnceLock<u16> = OnceLock::new();
static MEDIA_REGISTRY: LazyLock<Mutex<HashMap<String, MediaEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

struct MediaEntry {
    path: PathBuf,
    created_at: Instant,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackMediaRegistration {
    pub url: String,
    pub duration_ms: u64,
}

/// Bind `127.0.0.1:0` and serve `GET /playback/{token}` once per process.
pub fn init() -> Result<(), String> {
    if SERVER_PORT.get().is_some() {
        return Ok(());
    }

    let server = Server::http("127.0.0.1:0").map_err(|e| format!("bind playback server: {e}"))?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or_else(|| "playback server address unavailable".to_string())?;
    SERVER_PORT
        .set(port)
        .map_err(|_| "playback server port already set".to_string())?;

    thread::Builder::new()
        .name("lumen-playback-http".into())
        .spawn(move || {
            for request in server.incoming_requests() {
                let response = handle_request(&request);
                if let Err(e) = request.respond(response) {
                    log::warn!("playback http respond: {e}");
                }
            }
        })
        .map_err(|e| format!("spawn playback server thread: {e}"))?;

    log::info!("playback HTTP server listening on 127.0.0.1:{port}");
    Ok(())
}

fn port() -> Result<u16, String> {
    SERVER_PORT
        .get()
        .copied()
        .ok_or_else(|| "playback HTTP server is not running".to_string())
}

fn evict_expired_tokens(registry: &mut HashMap<String, MediaEntry>) {
    let now = Instant::now();
    registry.retain(|_, entry| now.duration_since(entry.created_at) < TOKEN_TTL);
}

/// Register a decrypted WAV and return a loopback URL plus duration for the UI clock.
pub fn register_media(path: &str) -> Result<PlaybackMediaRegistration, String> {
    init()?;
    let file = validated_playback_plaintext_path(path)?;
    let duration_ms = wav_duration_ms_from_header(&file)?;
    let token = uuid::Uuid::new_v4().to_string();
    let mut guard = MEDIA_REGISTRY
        .lock()
        .map_err(|_| "playback registry lock poisoned".to_string())?;
    evict_expired_tokens(&mut guard);
    guard.insert(
        token.clone(),
        MediaEntry {
            path: file,
            created_at: Instant::now(),
        },
    );
    Ok(PlaybackMediaRegistration {
        url: format!("http://127.0.0.1:{}/playback/{}", port()?, token),
        duration_ms,
    })
}

/// Parse WAV header only (RIFF/fmt/data) — O(1) vs decoding the full file.
fn wav_duration_ms_from_header(path: &Path) -> Result<u64, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("wav open: {e}"))?;
    let mut header = [0u8; 44];
    file.read_exact(&mut header)
        .map_err(|e| format!("wav header read: {e}"))?;
    if &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let sample_rate = u32::from_le_bytes(header[24..28].try_into().unwrap());
    let bits_per_sample = u16::from_le_bytes(header[34..36].try_into().unwrap());
    let channels = u16::from_le_bytes(header[22..24].try_into().unwrap());
    let data_size = u32::from_le_bytes(header[40..44].try_into().unwrap()) as u64;
    let bytes_per_frame = (channels as u64) * (bits_per_sample as u64 / 8).max(1);
    let rate = sample_rate.max(1) as u64;
    if bytes_per_frame == 0 {
        return Ok(0);
    }
    let frames = data_size / bytes_per_frame;
    Ok(frames.saturating_mul(1000) / rate)
}

fn handle_request(request: &tiny_http::Request) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    if request.method() != &Method::Get && request.method() != &Method::Head {
        return text_response(StatusCode(405), "method not allowed");
    }

    let url = request.url();
    let path_part = url.split('?').next().unwrap_or(url);
    let Some(token) = path_part.strip_prefix("/playback/") else {
        return text_response(StatusCode(404), "not found");
    };
    if token.contains('/') || token.is_empty() {
        return text_response(StatusCode(404), "not found");
    }

    let path = {
        let mut guard = match MEDIA_REGISTRY.lock() {
            Ok(g) => g,
            Err(_) => return text_response(StatusCode(500), "registry unavailable"),
        };
        evict_expired_tokens(&mut guard);
        match guard.get(token) {
            Some(entry) if Instant::now().duration_since(entry.created_at) < TOKEN_TTL => {
                entry.path.clone()
            }
            _ => return text_response(StatusCode(404), "unknown token"),
        }
    };

    let total = match std::fs::metadata(&path) {
        Ok(m) => m.len(),
        Err(e) => {
            log::warn!("playback metadata {}: {e}", path.display());
            return text_response(StatusCode(404), "file missing");
        }
    };
    if total == 0 {
        return text_response(StatusCode(400), "empty wav");
    }

    let byte_range = parse_range_header(request, total);
    let (start, end_inclusive) = byte_range.unwrap_or((0, total - 1));
    let content_len = end_inclusive.saturating_sub(start).saturating_add(1);
    let read_len = content_len.min(MAX_RANGE_CHUNK_BYTES as u64) as usize;

    let mut file = match std::fs::File::open(&path) {
        Ok(f) => f,
        Err(e) => {
            log::warn!("playback open {}: {e}", path.display());
            return text_response(StatusCode(404), "file missing");
        }
    };
    if file.seek(SeekFrom::Start(start)).is_err() {
        return text_response(StatusCode(500), "seek failed");
    }

    let mut bytes = vec![0u8; read_len];
    if request.method() == &Method::Head {
        bytes.clear();
    } else if file.read_exact(&mut bytes).is_err() {
        return text_response(StatusCode(500), "read failed");
    }

    let status = if byte_range.is_some() {
        StatusCode(206)
    } else {
        StatusCode(200)
    };

    let mut response = Response::from_data(bytes);
    response = response.with_status_code(status);
    if let Ok(ct) = Header::from_bytes(b"Content-Type", b"audio/wav") {
        response = response.with_header(ct);
    }
    if let Ok(ac) = Header::from_bytes(b"Accept-Ranges", b"bytes") {
        response = response.with_header(ac);
    }
    if let Some((s, e)) = byte_range {
        let end = start + read_len as u64 - 1;
        let value = format!("bytes {s}-{end}/{total}");
        if let Ok(cr) = Header::from_bytes(b"Content-Range", value.as_bytes()) {
            response = response.with_header(cr);
        }
        let _ = e;
    }
    response
}

fn parse_range_header(request: &tiny_http::Request, total: u64) -> Option<(u64, u64)> {
    let range_val = request
        .headers()
        .iter()
        .find(|h| h.field.equiv("Range"))
        .map(|h| h.value.as_str());
    parse_bytes_range(range_val, total)
}

/// Parse `Range: bytes=start-end` (inclusive end). Returns `None` when absent or invalid.
pub(crate) fn parse_bytes_range(range_val: Option<&str>, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let spec = range_val?.strip_prefix("bytes=")?;
    let (start_s, end_s) = spec.split_once('-')?;
    let start: u64 = start_s.trim().parse().ok()?;
    let end: u64 = if end_s.trim().is_empty() {
        total - 1
    } else {
        end_s.trim().parse().ok()?
    };
    if start >= total || end >= total || start > end {
        return None;
    }
    Some((start, end))
}

fn text_response(status: StatusCode, body: &str) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let mut response = Response::from_string(body);
    response = response.with_status_code(status);
    if let Ok(ct) = Header::from_bytes(b"Content-Type", b"text/plain; charset=utf-8") {
        response = response.with_header(ct);
    }
    response
}

#[tauri::command]
pub fn register_playback_media_url(path: String) -> Result<PlaybackMediaRegistration, String> {
    register_media(&path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_bytes_range_accepts_suffix_and_closed_ranges() {
        assert_eq!(
            parse_bytes_range(Some("bytes=100-199"), 1000),
            Some((100, 199))
        );
        assert_eq!(
            parse_bytes_range(Some("bytes=500-"), 1000),
            Some((500, 999))
        );
        assert_eq!(parse_bytes_range(None, 1000), None);
        assert_eq!(parse_bytes_range(Some("bytes=2000-"), 1000), None);
    }

    #[test]
    fn register_media_returns_loopback_playback_url() {
        // Not `dirs::home_dir().join(".lumen")` — this test used to write a real WAV
        // into the default application temp root, which is both pollution and, since that
        // directory is the LUM-0148 plaintext-audio hot spot, a bad habit to model.
        let tmp = crate::runtime_paths::lumen_data_dir().join("tmp");
        std::fs::create_dir_all(&tmp).expect("tmp");
        let wav = tmp.join(format!("playback_http_test_{}.wav", uuid::Uuid::new_v4()));
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        {
            let mut writer = hound::WavWriter::create(&wav, spec).expect("create");
            for _ in 0..1600 {
                writer.write_sample(0i16).expect("sample");
            }
            writer.finalize().expect("finalize");
        }

        init().expect("server");
        let reg = register_media(&wav.to_string_lossy()).expect("register");
        assert!(reg.url.starts_with("http://127.0.0.1:"));
        assert!(reg.url.contains("/playback/"));
        assert!(reg.duration_ms >= 90);

        let _ = std::fs::remove_file(&wav);
    }
}
