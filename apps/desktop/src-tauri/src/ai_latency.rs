//! Ask-latency instrumentation (LUM-0059 Gap 2 groundwork).
//!
//! Every AI ask emits ONE stable, machine-parseable log line so the LUM-0094
//! headless harness (and support log greps) can compute p50/p90 with no new
//! plumbing. The live release gate itself — p90 ≤ 6 s ask→answer on the
//! managed proxy — runs in the isolated desktop QA harness via LUM-0094 and consumes
//! these lines; this module only guarantees they exist and never change shape.
//!
//! Line shape (space-separated `key=value`, prefix first, total always last):
//! `ai-latency kind=<chat_session|chat_cross> retrieval_ms=<n> provider_ms=<n> total_ms=<n>`

/// Stable grep/parse prefix — never change without updating LUM-0094.
pub const AI_LATENCY_LOG_PREFIX: &str = "ai-latency";

/// One ask's measured phases. `retrieval_ms` is 0 for per-session chat (no
/// retrieval phase); `provider_ms` covers prompt build + provider round-trip +
/// guard — the user-perceived "thinking" time after retrieval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AskLatency {
    pub kind: &'static str,
    pub retrieval_ms: u64,
    pub provider_ms: u64,
}

impl AskLatency {
    pub fn total_ms(&self) -> u64 {
        self.retrieval_ms.saturating_add(self.provider_ms)
    }

    /// The stable log line. Pure — unit-tested so the shape cannot drift
    /// silently under a refactor.
    pub fn format_line(&self) -> String {
        format!(
            "{AI_LATENCY_LOG_PREFIX} kind={} retrieval_ms={} provider_ms={} total_ms={}",
            self.kind,
            self.retrieval_ms,
            self.provider_ms,
            self.total_ms()
        )
    }
}

/// Emit the measurement at info level (the desktop log rotates and ships with
/// diagnostics, so support and the harness read the same source of truth).
pub fn log_ask_latency(latency: AskLatency) {
    log::info!("{}", latency.format_line());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_shape_is_stable_and_total_is_the_sum() {
        let line = AskLatency {
            kind: "chat_cross",
            retrieval_ms: 12,
            provider_ms: 843,
        }
        .format_line();
        assert_eq!(
            line,
            "ai-latency kind=chat_cross retrieval_ms=12 provider_ms=843 total_ms=855"
        );
    }

    #[test]
    fn per_session_asks_report_zero_retrieval() {
        let latency = AskLatency {
            kind: "chat_session",
            retrieval_ms: 0,
            provider_ms: 1_204,
        };
        assert_eq!(latency.total_ms(), 1_204);
        assert!(latency
            .format_line()
            .starts_with("ai-latency kind=chat_session retrieval_ms=0 "));
    }

    #[test]
    fn total_saturates_instead_of_overflowing() {
        let latency = AskLatency {
            kind: "chat_cross",
            retrieval_ms: u64::MAX,
            provider_ms: 10,
        };
        assert_eq!(latency.total_ms(), u64::MAX);
    }
}
