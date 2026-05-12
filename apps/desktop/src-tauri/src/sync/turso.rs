//! Remote Turso / libSQL client helpers (brief 0014).

/// Returns `(database_url, auth_token)` when both env vars are non-empty after trim.
pub fn remote_credentials() -> Option<(String, String)> {
    let url = std::env::var("LUMEN_CLOUD_SYNC_URL").ok()?;
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let token = std::env::var("LUMEN_CLOUD_SYNC_AUTH_TOKEN").ok()?;
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    Some((url.to_string(), token.to_string()))
}

/// Lightweight connectivity check (Hrana over HTTPS).
pub async fn ping_remote(url: &str, token: &str) -> Result<(), String> {
    let db = libsql::Builder::new_remote(url.to_string(), token.to_string())
        .build()
        .await
        .map_err(|e| format!("libsql build: {e}"))?;
    let conn = db.connect().map_err(|e| format!("libsql connect: {e}"))?;
    conn.execute("SELECT 1", ())
        .await
        .map_err(|e| format!("libsql execute: {e}"))?;
    Ok(())
}
