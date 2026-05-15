//! Optional off-row storage for very large blobs (future).
//!
//! Today, transcript and recap payloads live in SQLite `TEXT` columns with optional in-row
//! `LZ1:` compression ([`super::long_text_codec`]). If we later move multi-megabyte artifacts
//! to **Supabase Storage**, **S3**, or another object store, wire the active backend here and
//! keep SQLite columns for stable ids + metadata only.

/// Which object-store integration (if any) should handle oversized payloads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlobStorageBackend {
    /// All payload bytes stay in SQLite (possibly `LZ1:`-compressed text).
    #[default]
    None,
}

impl BlobStorageBackend {
    #[must_use]
    pub const fn as_api_str(self) -> &'static str {
        match self {
            BlobStorageBackend::None => "none",
        }
    }
}

/// Resolved backend for future upload/download hooks. Always `None` until an integration lands.
#[must_use]
pub fn active_blob_backend() -> BlobStorageBackend {
    BlobStorageBackend::None
}

#[cfg(test)]
mod tests {
    use super::{active_blob_backend, BlobStorageBackend};

    #[test]
    fn default_backend_is_none() {
        assert_eq!(active_blob_backend(), BlobStorageBackend::None);
    }
}
