//! Shared IPC input validation (meeting / speaker / profile ids).

use uuid::Uuid;

const MAX_ID_LEN: usize = 128;

/// Accept UUID v4 shape (what `Uuid::new_v4()` produces) and legacy hyphenated ids.
pub fn validate_meeting_id(id: &str) -> Result<&str, String> {
    validate_uuid_like_id(id, "meeting_id")
}

pub fn validate_speaker_id(id: &str) -> Result<&str, String> {
    validate_uuid_like_id(id, "speaker_id")
}

pub fn validate_voice_profile_id(id: &str) -> Result<&str, String> {
    validate_uuid_like_id(id, "voice_profile_id")
}

fn validate_uuid_like_id<'a>(id: &'a str, field: &str) -> Result<&'a str, String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if trimmed.len() > MAX_ID_LEN {
        return Err(format!("{field} is too long"));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.contains("..") {
        return Err(format!("{field} contains invalid characters"));
    }
    Uuid::parse_str(trimmed).map_err(|_| format!("{field} must be a valid UUID"))?;
    Ok(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_uuid() {
        let id = "550e8400-e29b-41d4-a716-446655440000";
        assert_eq!(validate_meeting_id(id).unwrap(), id);
    }

    #[test]
    fn rejects_injection() {
        assert!(validate_meeting_id("abc&evil=1").is_err());
    }
}
