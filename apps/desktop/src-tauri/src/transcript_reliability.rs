use crate::live_transcript_buffer::TranscriptStreamEvidence;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TranscriptCoverage {
    #[default]
    NotKnownIncomplete,
    KnownIncomplete,
}

impl TranscriptCoverage {
    pub fn from_stream_evidence(evidence: Option<&TranscriptStreamEvidence>) -> Self {
        if evidence.is_some_and(|stream| stream.completion_state == "incomplete") {
            Self::KnownIncomplete
        } else {
            Self::NotKnownIncomplete
        }
    }

    pub fn provider_instruction(self) -> Option<&'static str> {
        match self {
            Self::NotKnownIncomplete => None,
            Self::KnownIncomplete => Some(
                "SOURCE CAPTURE RELIABILITY: This meeting transcript is known to be incomplete. \
                 Use only the available captured text, and never treat absence from this transcript \
                 as evidence that something was not discussed. Preserve uncertainty and use \
                 especially cautious wording for names, numbers, owners, deadlines, and decisions. \
                 Do not guess missing content or imply that this recap/answer covers the full meeting.",
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_objective_incomplete_stream_evidence_changes_meeting_intelligence() {
        let complete = TranscriptStreamEvidence {
            completion_state: "complete".into(),
            ..TranscriptStreamEvidence::default()
        };
        let incomplete = TranscriptStreamEvidence {
            completion_state: "incomplete".into(),
            ..TranscriptStreamEvidence::default()
        };

        assert_eq!(
            TranscriptCoverage::from_stream_evidence(None),
            TranscriptCoverage::NotKnownIncomplete
        );
        assert_eq!(
            TranscriptCoverage::from_stream_evidence(Some(&complete)),
            TranscriptCoverage::NotKnownIncomplete
        );
        assert_eq!(
            TranscriptCoverage::from_stream_evidence(Some(&incomplete)),
            TranscriptCoverage::KnownIncomplete
        );
    }

    #[test]
    fn known_incomplete_capture_adds_a_bounded_provider_instruction() {
        assert_eq!(
            TranscriptCoverage::NotKnownIncomplete.provider_instruction(),
            None
        );
        let instruction = TranscriptCoverage::KnownIncomplete
            .provider_instruction()
            .expect("known incomplete instruction");
        assert!(instruction.contains("known to be incomplete"));
        assert!(instruction.contains("absence"));
        assert!(instruction.contains("names, numbers, owners, deadlines, and decisions"));
        assert!(!instruction.contains("provider"));
    }
}
