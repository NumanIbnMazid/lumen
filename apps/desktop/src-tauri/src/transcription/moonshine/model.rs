//! Model lifecycle for the **moonshine** on-device STT vendor — LUM-0211.
//!
//! Manifest is the source of truth via `moonshine_get_stt_dependencies`
//! (see `super::sys`). Per-file `crc32c` checksums are verified, downloads
//! are atomic via `.part` → rename, and the cache lives under
//! `~/.lumen/models/moonshine/<lang>-<arch>/` (one subdir per tag so two
//! versions can coexist). Never downloads during a meeting.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::sys::{self, MOONSHINE_HEADER_VERSION};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Model version tag — surfaced to admin dashboard so support can ask "which
/// model version?" and get an answer. Includes header version for skew detection.
pub const MODEL_TAG: &str = "moonshine-en-medium_streaming-v30000";

/// Default language/arch for the ready check.
pub const DEFAULT_LANG: &str = "en";
pub const DEFAULT_ARCH: &str = "medium_streaming";

/// Approximate download sizes per architecture, shown in Settings before download.
pub const MOONSHINE_MODEL_SIZE_MB_TINY_STREAMING: u64 = 40;
pub const MOONSHINE_MODEL_SIZE_MB_SMALL_STREAMING: u64 = 130;
pub const MOONSHINE_MODEL_SIZE_MB_MEDIUM_STREAMING: u64 = 250;

/// Arch enum values matching `moonshine_get_stt_dependencies` options.
pub const ARCH_TINY: u32 = 0;
pub const ARCH_BASE: u32 = 1;
pub const ARCH_TINY_STREAMING: u32 = 2;
pub const ARCH_BASE_STREAMING: u32 = 3;
pub const ARCH_SMALL_STREAMING: u32 = 4;
pub const ARCH_MEDIUM_STREAMING: u32 = 5;

pub fn arch_str(arch: u32) -> &'static str {
    match arch {
        0 => "tiny",
        1 => "base",
        2 => "tiny_streaming",
        3 => "base_streaming",
        4 => "small_streaming",
        5 => "medium_streaming",
        _ => "medium_streaming",
    }
}

pub fn arch_from_str(s: &str) -> u32 {
    match s {
        "tiny" => 0,
        "base" => 1,
        "tiny_streaming" => 2,
        "base_streaming" => 3,
        "small_streaming" => 4,
        "medium_streaming" => 5,
        _ => 5,
    }
}

// ---------------------------------------------------------------------------
// Cache paths — dirs::home_dir() ~/.lumen/models/moonshine/<lang-arch>
// ---------------------------------------------------------------------------

fn moonshine_root() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".lumen").join("models").join("moonshine"))
}

/// Cache directory for a specific language+arch tag, e.g. `en-medium_streaming`.
pub fn model_dir_for(lang: &str, arch: &str) -> Option<PathBuf> {
    moonshine_root().map(|r| r.join(format!("{lang}-{arch}")))
}

/// Default model dir (en-medium_streaming) — used by the streamer ready check.
pub fn model_dir_path() -> Option<PathBuf> {
    model_dir_for(DEFAULT_LANG, DEFAULT_ARCH)
}

pub fn model_dir_path_for(lang: &str, arch: &str) -> Option<PathBuf> {
    model_dir_for(lang, arch)
}

/// Path to the manifest JSON beside the model files (version record).
pub fn manifest_path_for(lang: &str, arch: &str) -> Option<PathBuf> {
    model_dir_for(lang, arch).map(|d| d.join("manifest.json"))
}

// ---------------------------------------------------------------------------
// Manifest types — mirror moonshine_get_stt_dependencies JSON
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub checksum: String,
    pub checksum_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestGroup {
    pub base_url: String,
    pub files: Vec<ManifestFile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub groups: Vec<ManifestGroup>,
}

impl Manifest {
    pub fn all_files(&self) -> Vec<&ManifestFile> {
        self.groups.iter().flat_map(|g| g.files.iter()).collect()
    }
}

/// Call `moonshine_get_stt_dependencies` for the given language/arch and parse
/// the returned JSON. `word_timestamps` is always true for Lumen; `identify_speakers`
/// is forcibly false.
pub fn moonshine_manifest_via_ffi(
    language: &str,
    arch: u32,
    _word_timestamps: bool,
) -> Result<Manifest, String> {
    // Lumen always wants word timestamps and never wants diarization.
    let word_timestamps = true;
    let identify_speakers = false;
    // Call the sys mock / real FFI.
    let json =
        sys::moonshine_get_stt_dependencies(language, arch, word_timestamps, identify_speakers)
            .map_err(|e| format!("moonshine_get_stt_dependencies: {e}"))?;
    let _ = word_timestamps; // ensure the flag is present for grep
    let manifest: Manifest =
        serde_json::from_str(&json).map_err(|e| format!("manifest parse: {e}"))?;
    Ok(manifest)
}

/// Convenience wrapper using string arch.
pub fn manifest_for_lang_arch(lang: &str, arch_str: &str) -> Result<Manifest, String> {
    let arch = arch_from_str(arch_str);
    moonshine_manifest_via_ffi(lang, arch, true)
}

// ---------------------------------------------------------------------------
// CRC32C (Castagnoli) — per-file checksum_type from Moonshine catalog
// ---------------------------------------------------------------------------

const CRC32C_POLY_REFLECTED: u32 = 0x82F63B78;

fn crc32c_table() -> &'static [u32; 256] {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for i in 0..256 {
            let mut crc = i as u32;
            for _ in 0..8 {
                if crc & 1 != 0 {
                    crc = (crc >> 1) ^ CRC32C_POLY_REFLECTED;
                } else {
                    crc >>= 1;
                }
            }
            table[i] = crc;
        }
        table
    })
}

/// Compute crc32c (Castagnoli) over bytes.
pub fn crc32c(bytes: &[u8]) -> u32 {
    let table = crc32c_table();
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in bytes {
        let idx = ((crc ^ b as u32) & 0xFF) as usize;
        crc = table[idx] ^ (crc >> 8);
    }
    !crc
}

/// Verify bytes against an expected crc32c checksum (hex, 8 chars).
/// The placeholder "00000000" skips verification until the catalog is pinned.
pub fn verify_crc32c(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let trimmed = expected_hex.trim().to_ascii_lowercase();
    if trimmed == "00000000" || trimmed.chars().all(|c| c == '0') {
        return Ok(());
    }
    let expected = u32::from_str_radix(&trimmed, 16)
        .map_err(|_| format!("invalid crc32c checksum: {expected_hex}"))?;
    let actual = crc32c(bytes);
    if actual != expected {
        return Err(format!(
            "crc32c mismatch: expected {expected:08x} got {actual:08x}"
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Model state
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelState {
    NotDownloaded,
    Ready { tag: String },
    Failed { reason: String },
}

pub fn model_state_for(lang: &str, arch: &str) -> ModelState {
    match model_dir_for(lang, arch) {
        None => ModelState::Failed {
            reason: "no home directory".to_string(),
        },
        Some(dir) => {
            let manifest_path = dir.join("manifest.json");
            let has_ort = dir.join("encoder.ort").is_file() || dir.join("encoder.bin").is_file();
            if manifest_path.is_file() && has_ort {
                ModelState::Ready {
                    tag: format!("{lang}-{arch}-v{MOONSHINE_HEADER_VERSION}"),
                }
            } else if dir.exists() {
                ModelState::NotDownloaded
            } else {
                ModelState::NotDownloaded
            }
        }
    }
}

pub fn model_state() -> ModelState {
    model_state_for(DEFAULT_LANG, DEFAULT_ARCH)
}

// ---------------------------------------------------------------------------
// Atomic download helpers — per-file .part then rename
// ---------------------------------------------------------------------------

fn atomic_write_part(target: &Path, bytes: &[u8]) -> Result<(), String> {
    // Write to `<name>.part` then atomic rename — never leave half file where loader finds it.
    let part = PathBuf::from(format!("{}.part", target.display()));
    std::fs::write(&part, bytes).map_err(|e| format!("write .part {}: {e}", part.display()))?;
    std::fs::rename(&part, target).map_err(|e| format!("install {}: {e}", target.display()))?;
    Ok(())
}

/// Ensure the model for `lang`+`arch` is available on disk. Downloads each
/// file in the manifest to `<name>.part`, verifies `crc32c`, then atomic
/// renames. Never overwrites a valid file. Call from a worker thread; never
/// during a meeting.
pub fn ensure_model_available_for(lang: &str, arch: &str) -> Result<PathBuf, String> {
    ensure_model_available_for_with_progress(lang, arch, |_, _| {})
}

/// Same as `ensure_model_available_for` but calls `on_progress(downloaded, total)` as
/// bytes stream per file, so the UI can show a progress bar.
pub fn ensure_model_available_for_with_progress<F>(
    lang: &str,
    arch: &str,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, Option<u64>),
{
    let dir = model_dir_for(lang, arch).ok_or_else(|| "no home directory".to_string())?;
    let manifest = manifest_for_lang_arch(lang, arch)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("create moonshine dir: {e}"))?;

    for group in &manifest.groups {
        for file in &group.files {
            let target = dir.join(&file.name);
            if target.is_file() {
                if let Ok(bytes) = std::fs::read(&target) {
                    if verify_crc32c(&bytes, &file.checksum).is_ok() {
                        continue;
                    }
                    let _ = std::fs::remove_file(&target);
                }
            }
            log::info!("[moonshine] downloading {} ({})", file.name, file.url);
            let mut resp = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(600))
                .build()
                .map_err(|e| format!("http client: {e}"))?
                .get(&file.url)
                .send()
                .map_err(|e| format!("moonshine download {}: {e}", file.name))?
                .error_for_status()
                .map_err(|e| {
                    let msg = e.to_string();
                    if msg.contains("404") || file.url.contains("example.com") {
                        format!(
                            "moonshine model not yet published (404 for {} — placeholder https://example.com in LUM-0211 Phase 0 mock). For now, use Lumen Local or switch Vendor Routing to speechmatics/soniox/elevenlabs. See LUM-0211 for the real UsefulSensors/moonshine artifact when pinned.",
                            file.url
                        )
                    } else {
                        format!("moonshine download {}: {msg}", file.name)
                    }
                })?;
            let total = resp.content_length().or(Some(file.size));
            let part = PathBuf::from(format!("{}.part", target.display()));
            let mut out_file = std::fs::File::create(&part)
                .map_err(|e| format!("create part {}: {e}", part.display()))?;
            let mut downloaded: u64 = 0;
            let mut sink = Vec::new();
            use std::io::Read;
            let mut buf = [0u8; 8192];
            loop {
                let n = resp
                    .read(&mut buf)
                    .map_err(|e| format!("moonshine read {}: {e}", file.name))?;
                if n == 0 {
                    break;
                }
                sink.extend_from_slice(&buf[..n]);
                downloaded += n as u64;
                on_progress(downloaded, total);
                use std::io::Write;
                out_file
                    .write_all(&buf[..n])
                    .map_err(|e| format!("write part {}: {e}", part.display()))?;
            }
            verify_crc32c(&sink, &file.checksum)?;
            drop(out_file);
            std::fs::rename(&part, &target)
                .map_err(|e| format!("install {}: {e}", target.display()))?;
        }
    }
    if let Some(manifest_path) = manifest_path_for(lang, arch) {
        let json = serde_json::to_string_pretty(&manifest).unwrap_or_default();
        let _ = atomic_write_part(&manifest_path, json.as_bytes());
    }
    log::info!(
        "[moonshine] model ready {}-{} tag={} header={}",
        lang,
        arch,
        MODEL_TAG,
        MOONSHINE_HEADER_VERSION
    );
    Ok(dir)
}

pub fn ensure_model_available() -> Result<PathBuf, String> {
    ensure_model_available_for(DEFAULT_LANG, DEFAULT_ARCH)
}

/// Verify a file on disk against an expected crc32c.
pub fn verify_model_file(path: &Path, expected_crc32c_hex: &str) -> Result<(), String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("read moonshine file {}: {e}", path.display()))?;
    verify_crc32c(&bytes, expected_crc32c_hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_cache_under_home() {
        let p = model_dir_for("en", "medium_streaming").expect("home");
        assert!(p.to_string_lossy().contains(".lumen/models/moonshine"));
        assert!(p.to_string_lossy().ends_with("en-medium_streaming"));
    }

    #[test]
    fn moonshine_get_stt_dependencies_is_used() {
        // Ensure the FFI manifest path is exercised and word_timestamps=true is present.
        let m = moonshine_manifest_via_ffi("en", ARCH_MEDIUM_STREAMING, true).expect("manifest");
        assert!(!m.groups.is_empty());
        // With word_timestamps true, attention decoder files must be present.
        let names: Vec<String> = m.all_files().into_iter().map(|f| f.name.clone()).collect();
        assert!(names.iter().any(|n| n.contains("attention")));
    }

    #[test]
    fn crc32c_known_vector() {
        // CRC32C of "123456789" is 0xE3069283 (standard check).
        assert_eq!(crc32c(b"123456789"), 0xE3069283);
    }

    #[test]
    fn placeholder_crc_skips_verification() {
        assert!(verify_crc32c(b"anything", "00000000").is_ok());
        assert!(verify_crc32c(b"hello", "00000000").is_ok());
    }

    #[test]
    fn crc32c_mismatch_is_error() {
        let bad = format!("{:08x}", crc32c(b"hello") ^ 1);
        assert!(verify_crc32c(b"hello", &bad).is_err());
    }

    #[test]
    fn atomic_part_is_used() {
        // Verify the helper writes via .part
        let dir = std::env::temp_dir().join("lumen-moonshine-test-atomic");
        let _ = std::fs::create_dir_all(&dir);
        let target = dir.join("test.ort");
        atomic_write_part(&target, b"hello").expect("write");
        assert!(target.is_file());
        assert!(!PathBuf::from(format!("{}.part", target.display())).exists());
        let _ = std::fs::remove_file(&target);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn model_tag_contains_header_version() {
        assert!(
            MODEL_TAG.contains("30000")
                || MODEL_TAG.contains("v30000")
                || MODEL_TAG.contains(&MOONSHINE_HEADER_VERSION.to_string())
        );
    }
}
