//! PII-safe formatting for log lines and user-visible error strings.

/// Redact emails, bearer tokens, and truncate long free-form strings for logs.
pub fn redact_pii(s: &str) -> String {
    let mut out = String::with_capacity(s.len().min(256));
    let mut i = 0;
    let bytes = s.as_bytes();
    while i < bytes.len() {
        if let Some(rest) = s[i..].strip_prefix("Bearer ") {
            out.push_str("Bearer <redacted>");
            i = s.len() - rest.len();
            continue;
        }
        if let Some(at) = s[i..].find('@') {
            let _local_start = s[..i + at]
                .rfind(|c: char| c.is_whitespace() || c == '"' || c == '\'')
                .map(|p| p + 1)
                .unwrap_or(0);
            let domain_end = s[i + at..]
                .find(|c: char| c.is_whitespace() || c == ',' || c == ')' || c == ';')
                .map(|p| i + at + p)
                .unwrap_or(s.len());
            out.push_str("<email>");
            i = domain_end;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
        if out.len() > 200 {
            out.push_str("…");
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_bearer() {
        assert!(redact_pii("Bearer sk-secret-key").contains("<redacted>"));
    }
}
