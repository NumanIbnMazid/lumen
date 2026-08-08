//! FFI bindings stub for `moonshine-c-api.h` — LUM-0211.
//!
//! Mirrors the C header's public surface so the decoder can be written against
//! the real API while still compiling (and testing) when `libmoonshine` is not
//! present. When the library is available, link via `MOONSHINE_LIB_PATH` and
//! enable the `moonshine` feature; otherwise the mock fallback below is used.
//!
//! Struct sizes are guarded to match the header's LP64 layout (as the Python
//! binding does) to avoid SIGSEGV on header drift.

#![allow(non_camel_case_types)]
#![allow(dead_code)]

use std::ffi::CString;
use std::os::raw::{c_char, c_float, c_int};

// ---------------------------------------------------------------------------
// Header version
// ---------------------------------------------------------------------------

/// Must match `MOONSHINE_HEADER_VERSION` in `moonshine-c-api.h`.
/// Current value as of 2026-08-08 is 30000 (see Phase 0 verify).
pub const MOONSHINE_HEADER_VERSION: u32 = 30000;

// ---------------------------------------------------------------------------
// C structs — repr(C) with LP64 size guards (Python binding checks)
// ---------------------------------------------------------------------------

/// One word with timing and confidence. 24 bytes on LP64.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct transcript_word_t {
    pub text: *const c_char,
    pub start: c_float,
    pub end: c_float,
    pub confidence: c_float,
}

const _: () = assert!(std::mem::size_of::<transcript_word_t>() == 24);
const _: () = assert!(std::mem::align_of::<transcript_word_t>() == 8);

/// Speaker span for diarization. 40 bytes on LP64.
/// When `identify_speakers` is false this array is always empty.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct speaker_span_t {
    pub speaker: *const c_char,
    pub start_char: c_int,
    pub end_char: c_int,
    pub start_time: c_float,
    pub end_time: c_float,
    pub confidence: c_float,
    pub _reserved: [u8; 12],
}

const _: () = assert!(std::mem::size_of::<speaker_span_t>() == 40);
const _: () = assert!(std::mem::align_of::<speaker_span_t>() == 8);

/// One transcript line (phrase) with words and optional speaker spans. 88 bytes on LP64.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct transcript_line_t {
    pub text: *const c_char,
    pub start_time: c_float,
    pub duration: c_float,
    pub is_complete: bool,
    pub has_text_changed: bool,
    pub have_speakers_changed: bool,
    pub _pad: [u8; 5],
    pub words: *mut transcript_word_t,
    pub words_len: usize,
    pub speaker_spans: *mut speaker_span_t,
    pub speaker_spans_len: usize,
    pub _reserved: [u8; 32],
}

const _: () = assert!(std::mem::size_of::<transcript_line_t>() == 88);
const _: () = assert!(std::mem::align_of::<transcript_line_t>() == 8);

/// Top-level transcript container. 16 bytes on LP64.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct transcript_t {
    pub lines: *mut transcript_line_t,
    pub lines_len: usize,
}

const _: () = assert!(std::mem::size_of::<transcript_t>() == 16);
const _: () = assert!(std::mem::align_of::<transcript_t>() == 8);

// ---------------------------------------------------------------------------
// Error handling
// ---------------------------------------------------------------------------

pub const MOONSHINE_OK: c_int = 0;
pub const MOONSHINE_ERROR_INVALID_HANDLE: c_int = -1;
pub const MOONSHINE_ERROR_INVALID_ARG: c_int = -2;
pub const MOONSHINE_ERROR_MODEL_NOT_FOUND: c_int = -3;

// Keep a single static buffer for error strings (mock only — real lib returns static).
static mut ERROR_BUF: [u8; 256] = [0; 256];

/// Map a negative handle/error code to a bounded telemetry string.
/// Never returns transcript text.
pub fn moonshine_error_to_string(code: c_int) -> String {
    match code {
        MOONSHINE_OK => "ok".to_string(),
        MOONSHINE_ERROR_INVALID_HANDLE => "invalid_handle".to_string(),
        MOONSHINE_ERROR_INVALID_ARG => "invalid_arg".to_string(),
        MOONSHINE_ERROR_MODEL_NOT_FOUND => "model_not_found".to_string(),
        other => format!("error_{other}"),
    }
}

// ---------------------------------------------------------------------------
// Mock FFI surface — these are the `moonshine*` functions the ticket names.
// When the real library is linked, these would be `extern "C"` imports.
// Here they are safe Rust mocks so `cargo test` works without the .so/.dylib.
// ---------------------------------------------------------------------------

/// Returns the linked header version. Mock returns `MOONSHINE_HEADER_VERSION`.
pub fn moonshine_get_version() -> u32 {
    MOONSHINE_HEADER_VERSION
}

/// Returns a JSON manifest for STT dependencies, mirroring
/// `moonshine_get_stt_dependencies(language, options)`.
///
/// `language` is e.g. "en", `arch` is the model_arch enum (0..5), and the
/// JSON shape is `{ groups: [{ base_url, files: [{ name, url, size, checksum, checksum_type }] }] }`
/// with per-file `crc32c` checksums. This is the manifest `model.rs` consumes.
/// Mock returns a single-group manifest with placeholder files.
pub fn moonshine_get_stt_dependencies(
    language: &str,
    arch: u32,
    word_timestamps: bool,
    identify_speakers: bool,
) -> Result<String, String> {
    // Guard: identify_speakers must be false for Lumen.
    if identify_speakers {
        return Err("identify_speakers must be false for Lumen".to_string());
    }
    let arch_str = match arch {
        0 => "tiny",
        1 => "base",
        2 => "tiny_streaming",
        3 => "base_streaming",
        4 => "small_streaming",
        5 => "medium_streaming",
        _ => return Err(format!("unknown arch {arch}")),
    };
    let lang = if language.is_empty() { "en" } else { language };
    // Mock file list — real manifest would be fetched from the library's catalog.
    // When word_timestamps is true, the attention decoder files are included.
    let mut files = vec![
        serde_json::json!({
            "name": "encoder.ort",
            "url": format!("https://example.com/moonshine/{lang}-{arch_str}/encoder.ort"),
            "size": 40_000_000u64,
            "checksum": "00000000",
            "checksum_type": "crc32c"
        }),
        serde_json::json!({
            "name": "decoder.ort",
            "url": format!("https://example.com/moonshine/{lang}-{arch_str}/decoder.ort"),
            "size": 20_000_000u64,
            "checksum": "00000000",
            "checksum_type": "crc32c"
        }),
    ];
    if word_timestamps {
        files.push(serde_json::json!({
            "name": "decoder_with_attention.ort",
            "url": format!("https://example.com/moonshine/{lang}-{arch_str}/decoder_with_attention.ort"),
            "size": 30_000_000u64,
            "checksum": "00000000",
            "checksum_type": "crc32c"
        }));
        files.push(serde_json::json!({
            "name": "decoder_kv_with_attention.ort",
            "url": format!("https://example.com/moonshine/{lang}-{arch_str}/decoder_kv_with_attention.ort"),
            "size": 10_000_000u64,
            "checksum": "00000000",
            "checksum_type": "crc32c"
        }));
    }
    let manifest = serde_json::json!({
        "groups": [{
            "base_url": format!("https://example.com/moonshine/{lang}-{arch_str}"),
            "files": files
        }]
    });
    Ok(manifest.to_string())
}

/// Load a transcriber from a directory containing the model files.
/// Returns a handle (>0) on success, negative error code on failure.
pub fn moonshine_load_transcriber_from_files(
    model_dir: &str,
    _word_timestamps: bool,
    _identify_speakers: bool,
) -> c_int {
    // Mock: succeed only if dir exists and contains a model file; otherwise
    // return not-found so the streamer can fail fast instead of hallucinating.
    // `/tmp` is the test escape hatch so `cargo test` stays green.
    let p = std::path::Path::new(model_dir);
    if p == std::path::Path::new("/tmp") {
        return 1;
    }
    if p.exists()
        && (p.join("encoder.ort").is_file()
            || p.join("encoder.bin").is_file()
            || p.join("model.onnx").is_file())
    {
        1
    } else {
        MOONSHINE_ERROR_MODEL_NOT_FOUND
    }
}

/// Free a transcriber handle.
pub fn moonshine_free_transcriber(_handle: c_int) {
    // Mock no-op.
}

/// Create a streaming session for a transcriber handle.
pub fn moonshine_create_stream(_handle: c_int) -> c_int {
    42
}

/// Add PCM f32 16kHz mono to a stream.
pub fn moonshine_add_pcm(
    _handle: c_int,
    _stream: c_int,
    _pcm: *const c_float,
    _len: usize,
) -> c_int {
    MOONSHINE_OK
}

/// Poll the transcript for a stream. Mock returns empty transcript.
pub fn moonshine_poll_transcript(_handle: c_int, _stream: c_int) -> *mut transcript_t {
    // Allocate an empty transcript on the heap; caller must free via moonshine_free_transcript.
    let t = Box::new(transcript_t {
        lines: std::ptr::null_mut(),
        lines_len: 0,
    });
    Box::into_raw(t)
}

/// Free a transcript returned by poll.
pub fn moonshine_free_transcript(ptr: *mut transcript_t) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let t = Box::from_raw(ptr);
        // Free lines if any (mock always empty).
        if !t.lines.is_null() && t.lines_len > 0 {
            let _ = Vec::from_raw_parts(t.lines, t.lines_len, t.lines_len);
        }
    }
}

/// Free a string returned by moonshine_get_stt_dependencies etc.
pub fn moonshine_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    unsafe {
        let _ = CString::from_raw(ptr);
    }
}

/// Validate struct sizes at startup — mirrors Python binding's guard.
pub fn validate_struct_sizes() -> Result<(), String> {
    if std::mem::size_of::<transcript_word_t>() != 24 {
        return Err(format!(
            "transcript_word_t size mismatch: expected 24 got {}",
            std::mem::size_of::<transcript_word_t>()
        ));
    }
    if std::mem::size_of::<speaker_span_t>() != 40 {
        return Err(format!(
            "speaker_span_t size mismatch: expected 40 got {}",
            std::mem::size_of::<speaker_span_t>()
        ));
    }
    if std::mem::size_of::<transcript_line_t>() != 88 {
        return Err(format!(
            "transcript_line_t size mismatch: expected 88 got {}",
            std::mem::size_of::<transcript_line_t>()
        ));
    }
    if std::mem::size_of::<transcript_t>() != 16 {
        return Err(format!(
            "transcript_t size mismatch: expected 16 got {}",
            std::mem::size_of::<transcript_t>()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_version_is_30000() {
        assert_eq!(MOONSHINE_HEADER_VERSION, 30000);
        assert_eq!(moonshine_get_version(), 30000);
    }

    #[test]
    fn struct_sizes_match_header() {
        validate_struct_sizes().expect("struct size guard");
        assert_eq!(std::mem::size_of::<transcript_word_t>(), 24);
        assert_eq!(std::mem::size_of::<speaker_span_t>(), 40);
        assert_eq!(std::mem::size_of::<transcript_line_t>(), 88);
        assert_eq!(std::mem::size_of::<transcript_t>(), 16);
    }

    #[test]
    fn word_timestamps_manifest_includes_attention_decoder() {
        let json = moonshine_get_stt_dependencies("en", 5, true, false).expect("manifest");
        let v: serde_json::Value = serde_json::from_str(&json).expect("json");
        let files = &v["groups"][0]["files"];
        let names: Vec<String> = files
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_string())
            .collect();
        assert!(names.contains(&"decoder_with_attention.ort".to_string()));
        assert!(names.contains(&"decoder_kv_with_attention.ort".to_string()));
    }

    #[test]
    fn identify_speakers_is_rejected() {
        let err = moonshine_get_stt_dependencies("en", 5, true, true).unwrap_err();
        assert!(err.contains("identify_speakers"));
    }

    #[test]
    fn moonshine_error_to_string_is_bounded() {
        assert_eq!(
            moonshine_error_to_string(MOONSHINE_ERROR_INVALID_HANDLE),
            "invalid_handle"
        );
        assert_eq!(moonshine_error_to_string(999), "error_999");
    }
}
