//! Typed, source-bound meeting outcome candidates for recap generation.
//!
//! This module deliberately does not claim that a timestamp or verbatim quote proves semantic
//! entailment. It establishes the deterministic boundary around a later semantic audit:
//! candidates have explicit states, type-compatible speech-act bases, exact source quotes, valid
//! time ranges, and chronological resolution. Only audited candidates may eventually drive recap
//! decision/action rendering.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::ipc::recap_summary::TranscriptLineJson;

const MAX_CANDIDATES: usize = 128;
const MAX_EVIDENCE_SPANS: usize = 8;
const MAX_ID_CHARS: usize = 64;
const MAX_TOPIC_CHARS: usize = 160;
const MAX_STATEMENT_CHARS: usize = 1_000;
const MAX_QUOTE_CHARS: usize = 500;
const MAX_OWNER_CHARS: usize = 160;
const MAX_TASK_CHARS: usize = 1_000;
const MAX_CONDITION_CHARS: usize = 500;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecapOutcomeKind {
    DecisionFinal,
    DecisionUnresolved,
    RequirementOrContext,
    Assignment,
    Commitment,
    Discussion,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecapOutcomeBasis {
    ExplicitDecision,
    ExplicitAgreement,
    ExplicitApproval,
    ExplicitRejection,
    LaterResolution,
    ExplicitQuestion,
    OptionsWithoutResolution,
    ExplicitlyDeferred,
    Requirement,
    Target,
    Background,
    Status,
    ExplicitAssignment,
    FirstPersonCommitment,
    CollectiveCommitment,
    AcceptedCommitment,
    NeutralDiscussion,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecapEvidenceSpan {
    pub start_s: u64,
    pub end_s: u64,
    pub quote: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecapOutcomeCandidate {
    pub id: String,
    pub topic: String,
    pub kind: RecapOutcomeKind,
    pub basis: RecapOutcomeBasis,
    pub statement: String,
    #[serde(default)]
    pub owner: Option<String>,
    #[serde(default)]
    pub task: Option<String>,
    #[serde(default)]
    pub condition: Option<String>,
    pub evidence: Vec<RecapEvidenceSpan>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecapOutcomeLedger {
    #[serde(default)]
    pub candidates: Vec<RecapOutcomeCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedRecapOutcomeLedger {
    pub candidates: Vec<RecapOutcomeCandidate>,
    pub final_decisions: Vec<RecapOutcomeCandidate>,
    pub unresolved_decisions: Vec<RecapOutcomeCandidate>,
    pub actions: Vec<RecapOutcomeCandidate>,
}

fn normalized_topic(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalized_quote(value: &str) -> String {
    value
        .chars()
        .flat_map(char::to_lowercase)
        .map(|character| {
            if character.is_alphanumeric() {
                character
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn required_text<'a>(
    candidate_id: &str,
    field: &str,
    value: &'a str,
    max_chars: usize,
) -> Result<&'a str, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!(
            "recap outcome candidate {candidate_id:?} has empty {field}"
        ));
    }
    if trimmed.chars().count() > max_chars {
        return Err(format!(
            "recap outcome candidate {candidate_id:?} {field} exceeds {max_chars} characters"
        ));
    }
    Ok(trimmed)
}

fn optional_text<'a>(
    candidate_id: &str,
    field: &str,
    value: &'a Option<String>,
    max_chars: usize,
) -> Result<Option<&'a str>, String> {
    let Some(value) = value.as_deref() else {
        return Ok(None);
    };
    Ok(Some(required_text(candidate_id, field, value, max_chars)?))
}

fn basis_allowed(kind: RecapOutcomeKind, basis: RecapOutcomeBasis) -> bool {
    use RecapOutcomeBasis::{
        AcceptedCommitment, Background, CollectiveCommitment, ExplicitAgreement, ExplicitApproval,
        ExplicitAssignment, ExplicitDecision, ExplicitQuestion, ExplicitRejection,
        ExplicitlyDeferred, FirstPersonCommitment, LaterResolution, NeutralDiscussion,
        OptionsWithoutResolution, Requirement, Status, Target,
    };
    use RecapOutcomeKind::{
        Assignment, Commitment, DecisionFinal, DecisionUnresolved, Discussion, RequirementOrContext,
    };

    match kind {
        DecisionFinal => matches!(
            basis,
            ExplicitDecision
                | ExplicitAgreement
                | ExplicitApproval
                | ExplicitRejection
                | LaterResolution
        ),
        DecisionUnresolved => matches!(
            basis,
            ExplicitQuestion | OptionsWithoutResolution | ExplicitlyDeferred
        ),
        RequirementOrContext => matches!(basis, Requirement | Target | Background | Status),
        Assignment => basis == ExplicitAssignment,
        Commitment => matches!(
            basis,
            FirstPersonCommitment | CollectiveCommitment | AcceptedCommitment
        ),
        Discussion => basis == NeutralDiscussion,
    }
}

fn source_text_for_span(transcript: &[TranscriptLineJson], span: &RecapEvidenceSpan) -> String {
    transcript
        .iter()
        .filter(|line| {
            let line_start = line.start_s.floor().max(0.0) as u64;
            let line_end = line.end_s.ceil().max(line.start_s).max(0.0) as u64;
            line_start <= span.end_s && span.start_s <= line_end
        })
        .map(|line| line.text.trim())
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn validate_candidate(
    candidate: &RecapOutcomeCandidate,
    transcript: &[TranscriptLineJson],
    source_max_s: Option<u64>,
) -> Result<(), String> {
    let id = required_text("<unknown>", "id", &candidate.id, MAX_ID_CHARS)?;
    if !id
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err(format!(
            "recap outcome candidate id {id:?} must use only ASCII letters, digits, '-' or '_'"
        ));
    }
    let topic = required_text(id, "topic", &candidate.topic, MAX_TOPIC_CHARS)?;
    if normalized_topic(topic).is_empty() {
        return Err(format!(
            "recap outcome candidate {id:?} has no searchable topic"
        ));
    }
    required_text(id, "statement", &candidate.statement, MAX_STATEMENT_CHARS)?;
    if !basis_allowed(candidate.kind, candidate.basis) {
        return Err(format!(
            "recap outcome candidate {id:?} basis {:?} is incompatible with kind {:?}",
            candidate.basis, candidate.kind
        ));
    }

    let owner = optional_text(id, "owner", &candidate.owner, MAX_OWNER_CHARS)?;
    let task = optional_text(id, "task", &candidate.task, MAX_TASK_CHARS)?;
    optional_text(id, "condition", &candidate.condition, MAX_CONDITION_CHARS)?;
    match candidate.kind {
        RecapOutcomeKind::Assignment | RecapOutcomeKind::Commitment => {
            if owner.is_none() || task.is_none() {
                return Err(format!(
                    "recap outcome candidate {id:?} action requires an explicit owner and task"
                ));
            }
        }
        _ if owner.is_some() || task.is_some() => {
            return Err(format!(
                "recap outcome candidate {id:?} kind {:?} must not carry action owner/task fields",
                candidate.kind
            ));
        }
        _ => {}
    }

    if candidate.evidence.is_empty() || candidate.evidence.len() > MAX_EVIDENCE_SPANS {
        return Err(format!(
            "recap outcome candidate {id:?} must contain 1-{MAX_EVIDENCE_SPANS} evidence spans"
        ));
    }
    for span in &candidate.evidence {
        if span.start_s > span.end_s {
            return Err(format!(
                "recap outcome candidate {id:?} has reversed evidence range {}-{}",
                span.start_s, span.end_s
            ));
        }
        if source_max_s.is_some_and(|max_s| span.end_s > max_s) {
            return Err(format!(
                "recap outcome candidate {id:?} evidence exceeds source duration"
            ));
        }
        let quote = required_text(id, "evidence quote", &span.quote, MAX_QUOTE_CHARS)?;
        let source = normalized_quote(&source_text_for_span(transcript, span));
        if source.is_empty() || !source.contains(&normalized_quote(quote)) {
            return Err(format!(
                "recap outcome candidate {id:?} evidence quote is not verbatim in its source span"
            ));
        }
    }
    Ok(())
}

fn terminal_decision_states(
    candidates: &[RecapOutcomeCandidate],
) -> Result<HashMap<String, RecapOutcomeCandidate>, String> {
    let mut by_topic: HashMap<String, RecapOutcomeCandidate> = HashMap::new();
    for candidate in candidates.iter().filter(|candidate| {
        matches!(
            candidate.kind,
            RecapOutcomeKind::DecisionFinal | RecapOutcomeKind::DecisionUnresolved
        )
    }) {
        let topic = normalized_topic(&candidate.topic);
        let candidate_time = candidate
            .evidence
            .iter()
            .map(|span| span.end_s)
            .max()
            .unwrap_or(0);
        if let Some(previous) = by_topic.get(&topic) {
            let previous_time = previous
                .evidence
                .iter()
                .map(|span| span.end_s)
                .max()
                .unwrap_or(0);
            if candidate_time == previous_time && candidate.kind != previous.kind {
                return Err(format!(
                    "recap outcome topic {:?} has conflicting decision states at the same terminal time",
                    candidate.topic.trim()
                ));
            }
            if candidate_time <= previous_time {
                continue;
            }
        }
        by_topic.insert(topic, candidate.clone());
    }
    Ok(by_topic)
}

pub fn validate_recap_outcome_ledger(
    ledger: RecapOutcomeLedger,
    transcript: &[TranscriptLineJson],
    source_max_s: Option<u64>,
) -> Result<ValidatedRecapOutcomeLedger, String> {
    if ledger.candidates.len() > MAX_CANDIDATES {
        return Err(format!(
            "recap outcome ledger exceeds {MAX_CANDIDATES} candidates"
        ));
    }
    let mut ids = HashSet::with_capacity(ledger.candidates.len());
    for candidate in &ledger.candidates {
        validate_candidate(candidate, transcript, source_max_s)?;
        if !ids.insert(candidate.id.trim().to_string()) {
            return Err(format!(
                "recap outcome ledger contains duplicate candidate id {:?}",
                candidate.id.trim()
            ));
        }
    }

    let terminal = terminal_decision_states(&ledger.candidates)?;
    let mut final_decisions = Vec::new();
    let mut unresolved_decisions = Vec::new();
    for candidate in terminal.into_values() {
        match candidate.kind {
            RecapOutcomeKind::DecisionFinal => final_decisions.push(candidate),
            RecapOutcomeKind::DecisionUnresolved => unresolved_decisions.push(candidate),
            _ => unreachable!("terminal_decision_states returns decision candidates only"),
        }
    }
    let actions = ledger
        .candidates
        .iter()
        .filter(|candidate| {
            matches!(
                candidate.kind,
                RecapOutcomeKind::Assignment | RecapOutcomeKind::Commitment
            )
        })
        .cloned()
        .collect();

    Ok(ValidatedRecapOutcomeLedger {
        candidates: ledger.candidates,
        final_decisions,
        unresolved_decisions,
        actions,
    })
}

pub fn parse_and_validate_recap_outcome_ledger(
    raw: &str,
    transcript: &[TranscriptLineJson],
    source_max_s: Option<u64>,
) -> Result<ValidatedRecapOutcomeLedger, String> {
    let ledger: RecapOutcomeLedger =
        serde_json::from_str(raw).map_err(|error| format!("recap outcome ledger JSON: {error}"))?;
    validate_recap_outcome_ledger(ledger, transcript, source_max_s)
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecapOutcomeSemanticVerdict {
    Entailed,
    Contradicted,
    InsufficientEvidence,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecapOutcomeAuditEntry {
    pub candidate_id: String,
    pub verdict: RecapOutcomeSemanticVerdict,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RecapOutcomeSemanticAudit {
    pub source_sweep_complete: bool,
    #[serde(default)]
    pub entries: Vec<RecapOutcomeAuditEntry>,
    #[serde(default)]
    pub missing_candidates: Vec<RecapOutcomeCandidate>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecapOutcomeAuditFailureClass {
    Coverage,
    Structural,
    Confirmation,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecapOutcomeAuditFailure {
    pub class: RecapOutcomeAuditFailureClass,
    pub message: String,
}

impl RecapOutcomeAuditFailure {
    fn new(class: RecapOutcomeAuditFailureClass, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingRecapOutcomeAudit {
    accepted_candidates: Vec<RecapOutcomeCandidate>,
    pub missing_candidates: Vec<RecapOutcomeCandidate>,
    rejected_candidate_count: usize,
}

impl PendingRecapOutcomeAudit {
    #[must_use]
    pub fn ready_to_render(&self) -> bool {
        self.missing_candidates.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CanonicalRecapOutcomeLedger {
    pub accepted: ValidatedRecapOutcomeLedger,
    pub rejected_candidate_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CanonicalRecapOutcomeSurfaces {
    pub decisions: Vec<String>,
    pub open_questions: Vec<String>,
    pub actions: Vec<String>,
}

fn project_validated_candidates(
    candidates: Vec<RecapOutcomeCandidate>,
) -> Result<ValidatedRecapOutcomeLedger, String> {
    let terminal = terminal_decision_states(&candidates)?;
    let mut final_decisions = Vec::new();
    let mut unresolved_decisions = Vec::new();
    for candidate in terminal.into_values() {
        match candidate.kind {
            RecapOutcomeKind::DecisionFinal => final_decisions.push(candidate),
            RecapOutcomeKind::DecisionUnresolved => unresolved_decisions.push(candidate),
            _ => unreachable!("terminal_decision_states returns decision candidates only"),
        }
    }
    let actions = candidates
        .iter()
        .filter(|candidate| {
            matches!(
                candidate.kind,
                RecapOutcomeKind::Assignment | RecapOutcomeKind::Commitment
            )
        })
        .cloned()
        .collect();
    Ok(ValidatedRecapOutcomeLedger {
        candidates,
        final_decisions,
        unresolved_decisions,
        actions,
    })
}

/// Applies a semantic audit that was generated independently from recap
/// presentation. Structural evidence checks have already happened on the
/// primary ledger; this boundary requires one typed verdict per primary
/// candidate and a declared full-source sweep for omissions.
///
/// An auditor-discovered candidate is never immediately renderable. It must go
/// through a separate targeted confirmation call so the same model response
/// cannot both discover and approve its own missing outcome.
pub fn validate_recap_outcome_semantic_audit(
    primary: ValidatedRecapOutcomeLedger,
    audit: RecapOutcomeSemanticAudit,
    transcript: &[TranscriptLineJson],
    source_max_s: Option<u64>,
) -> Result<PendingRecapOutcomeAudit, RecapOutcomeAuditFailure> {
    if !audit.source_sweep_complete {
        return Err(RecapOutcomeAuditFailure::new(
            RecapOutcomeAuditFailureClass::Coverage,
            "semantic audit did not attest a complete source sweep",
        ));
    }

    let primary_ids: HashSet<String> = primary
        .candidates
        .iter()
        .map(|candidate| candidate.id.trim().to_string())
        .collect();
    let mut verdicts = HashMap::with_capacity(audit.entries.len());
    for entry in audit.entries {
        let id = entry.candidate_id.trim().to_string();
        if !primary_ids.contains(&id) {
            return Err(RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Coverage,
                "semantic audit referenced an unknown primary candidate",
            ));
        }
        if verdicts.insert(id, entry.verdict).is_some() {
            return Err(RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Coverage,
                "semantic audit contained a duplicate primary verdict",
            ));
        }
    }
    if verdicts.len() != primary_ids.len() {
        return Err(RecapOutcomeAuditFailure::new(
            RecapOutcomeAuditFailureClass::Coverage,
            "semantic audit did not cover every primary candidate",
        ));
    }

    let mut accepted_candidates = Vec::new();
    let mut rejected_candidate_count = 0;
    for candidate in primary.candidates {
        match verdicts.get(candidate.id.trim()) {
            Some(RecapOutcomeSemanticVerdict::Entailed) => {
                accepted_candidates.push(candidate);
            }
            Some(
                RecapOutcomeSemanticVerdict::Contradicted
                | RecapOutcomeSemanticVerdict::InsufficientEvidence,
            ) => {
                rejected_candidate_count += 1;
            }
            None => {
                return Err(RecapOutcomeAuditFailure::new(
                    RecapOutcomeAuditFailureClass::Coverage,
                    "semantic audit did not cover every primary candidate",
                ));
            }
        }
    }

    let mut all_ids = primary_ids;
    for candidate in &audit.missing_candidates {
        validate_candidate(candidate, transcript, source_max_s).map_err(|_| {
            RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Structural,
                "semantic audit proposed a structurally invalid missing candidate",
            )
        })?;
        if !all_ids.insert(candidate.id.trim().to_string()) {
            return Err(RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Structural,
                "semantic audit proposed a duplicate candidate id",
            ));
        }
    }
    let mut pending_state = accepted_candidates.clone();
    pending_state.extend(audit.missing_candidates.iter().cloned());
    terminal_decision_states(&pending_state).map_err(|_| {
        RecapOutcomeAuditFailure::new(
            RecapOutcomeAuditFailureClass::Structural,
            "semantic audit proposed conflicting terminal decision states",
        )
    })?;

    Ok(PendingRecapOutcomeAudit {
        accepted_candidates,
        missing_candidates: audit.missing_candidates,
        rejected_candidate_count,
    })
}

/// Completes the separate confirmation stage for candidates discovered only by
/// the semantic source sweep. Until every such candidate has one verdict, no
/// canonical ledger is returned and recap outcome surfaces must not render.
pub fn confirm_missing_recap_outcomes(
    pending: PendingRecapOutcomeAudit,
    confirmations: Vec<RecapOutcomeAuditEntry>,
) -> Result<CanonicalRecapOutcomeLedger, RecapOutcomeAuditFailure> {
    let expected_ids: HashSet<String> = pending
        .missing_candidates
        .iter()
        .map(|candidate| candidate.id.trim().to_string())
        .collect();
    let mut verdicts = HashMap::with_capacity(confirmations.len());
    for confirmation in confirmations {
        let id = confirmation.candidate_id.trim().to_string();
        if !expected_ids.contains(&id) {
            return Err(RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Confirmation,
                "targeted confirmation referenced an unknown missing candidate",
            ));
        }
        if verdicts.insert(id, confirmation.verdict).is_some() {
            return Err(RecapOutcomeAuditFailure::new(
                RecapOutcomeAuditFailureClass::Confirmation,
                "targeted confirmation contained a duplicate verdict",
            ));
        }
    }
    if verdicts.len() != expected_ids.len() {
        return Err(RecapOutcomeAuditFailure::new(
            RecapOutcomeAuditFailureClass::Confirmation,
            "targeted confirmation did not cover every missing candidate",
        ));
    }

    let mut accepted = pending.accepted_candidates;
    let mut rejected_candidate_count = pending.rejected_candidate_count;
    for candidate in pending.missing_candidates {
        match verdicts.get(candidate.id.trim()) {
            Some(RecapOutcomeSemanticVerdict::Entailed) => accepted.push(candidate),
            Some(
                RecapOutcomeSemanticVerdict::Contradicted
                | RecapOutcomeSemanticVerdict::InsufficientEvidence,
            ) => rejected_candidate_count += 1,
            None => {
                return Err(RecapOutcomeAuditFailure::new(
                    RecapOutcomeAuditFailureClass::Confirmation,
                    "targeted confirmation did not cover every missing candidate",
                ));
            }
        }
    }

    let accepted = project_validated_candidates(accepted).map_err(|_| {
        RecapOutcomeAuditFailure::new(
            RecapOutcomeAuditFailureClass::Confirmation,
            "confirmed candidates produced conflicting terminal state",
        )
    })?;
    Ok(CanonicalRecapOutcomeLedger {
        accepted,
        rejected_candidate_count,
    })
}

fn format_elapsed(seconds: u64) -> String {
    format!("{:02}:{:02}", seconds / 60, seconds % 60)
}

fn candidate_citation(candidate: &RecapOutcomeCandidate) -> String {
    let start = candidate
        .evidence
        .iter()
        .map(|span| span.start_s)
        .min()
        .unwrap_or(0);
    let end = candidate
        .evidence
        .iter()
        .map(|span| span.end_s)
        .max()
        .unwrap_or(start);
    if start == end {
        format!("[{}]", format_elapsed(start))
    } else {
        format!("[{}-{}]", format_elapsed(start), format_elapsed(end))
    }
}

fn candidate_start(candidate: &RecapOutcomeCandidate) -> u64 {
    candidate
        .evidence
        .iter()
        .map(|span| span.start_s)
        .min()
        .unwrap_or(0)
}

/// Produces outcome surfaces only from the canonical accepted state. A future
/// production integration may localize presentation, but it must not ask a
/// renderer to independently reclassify decisions, open questions or actions.
pub fn canonical_outcome_surfaces(
    canonical: &CanonicalRecapOutcomeLedger,
) -> CanonicalRecapOutcomeSurfaces {
    let mut decisions = canonical.accepted.final_decisions.clone();
    decisions.sort_by_key(candidate_start);
    let mut open_questions = canonical.accepted.unresolved_decisions.clone();
    open_questions.sort_by_key(candidate_start);
    let mut actions = canonical.accepted.actions.clone();
    actions.sort_by_key(candidate_start);

    CanonicalRecapOutcomeSurfaces {
        decisions: decisions
            .iter()
            .map(|candidate| {
                format!(
                    "- {} {}",
                    candidate.statement.trim(),
                    candidate_citation(candidate)
                )
            })
            .collect(),
        open_questions: open_questions
            .iter()
            .map(|candidate| {
                format!(
                    "- {} {}",
                    candidate.statement.trim(),
                    candidate_citation(candidate)
                )
            })
            .collect(),
        actions: actions
            .iter()
            .map(|candidate| {
                format!(
                    "- {}: {} {}",
                    candidate.owner.as_deref().unwrap_or_default().trim(),
                    candidate.task.as_deref().unwrap_or_default().trim(),
                    candidate_citation(candidate)
                )
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start_s: f64, end_s: f64, text: &str) -> TranscriptLineJson {
        TranscriptLineJson {
            speaker_label: "Speaker".to_string(),
            text: text.to_string(),
            start_s,
            end_s,
        }
    }

    fn ts3004a_transcript() -> Vec<TranscriptLineJson> {
        vec![
            line(
                741.0,
                759.0,
                "It has to sell for twenty five euro and the profit target is fifty million.",
            ),
            line(
                783.0,
                791.0,
                "We were asking whether it has to be a universal remote.",
            ),
            line(
                830.0,
                843.0,
                "Yeah, we should do that. It should be universal for the TV, VCR and DVD.",
            ),
            line(
                1030.0,
                1068.0,
                "Rechargeable or normal batteries, perhaps a home station. We have not decided.",
            ),
            line(
                1247.0,
                1289.0,
                "The marketing person is going to need to do research into user requirements.",
            ),
        ]
    }

    #[test]
    fn labelled_natural_meeting_ledger_keeps_terminal_decision_action_and_context_distinct() {
        let raw = r#"{
          "candidates": [
            {
              "id": "universal-question",
              "topic": "remote compatibility",
              "kind": "decision_unresolved",
              "basis": "explicit_question",
              "statement": "Universal compatibility was initially open.",
              "evidence": [{"start_s": 783, "end_s": 791, "quote": "whether it has to be a universal remote"}]
            },
            {
              "id": "universal-final",
              "topic": "remote compatibility",
              "kind": "decision_final",
              "basis": "later_resolution",
              "statement": "The group chose a universal remote for TV, VCR and DVD.",
              "evidence": [{"start_s": 830, "end_s": 843, "quote": "It should be universal for the TV, VCR and DVD"}]
            },
            {
              "id": "selling-requirement",
              "topic": "commercial target",
              "kind": "requirement_or_context",
              "basis": "target",
              "statement": "The selling requirement was €25 and the profit target was €50M.",
              "evidence": [{"start_s": 741, "end_s": 759, "quote": "sell for twenty five euro and the profit target is fifty million"}]
            },
            {
              "id": "energy-open",
              "topic": "power source",
              "kind": "decision_unresolved",
              "basis": "options_without_resolution",
              "statement": "Rechargeable, normal-battery and home-station options remained unresolved.",
              "evidence": [{"start_s": 1030, "end_s": 1068, "quote": "Rechargeable or normal batteries, perhaps a home station"}]
            },
            {
              "id": "marketing-assignment",
              "topic": "user requirements research",
              "kind": "assignment",
              "basis": "explicit_assignment",
              "statement": "Marketing owns research into user requirements.",
              "owner": "Marketing",
              "task": "Research user requirements",
              "evidence": [{"start_s": 1247, "end_s": 1289, "quote": "marketing person is going to need to do research into user requirements"}]
            }
          ]
        }"#;

        let validated =
            parse_and_validate_recap_outcome_ledger(raw, &ts3004a_transcript(), Some(1_300))
                .expect("labelled ledger should validate");
        assert_eq!(validated.final_decisions.len(), 1);
        assert_eq!(validated.final_decisions[0].id, "universal-final");
        assert_eq!(validated.unresolved_decisions.len(), 1);
        assert_eq!(validated.unresolved_decisions[0].id, "energy-open");
        assert_eq!(validated.actions.len(), 1);
        assert_eq!(validated.actions[0].id, "marketing-assignment");
        assert_eq!(
            validated
                .candidates
                .iter()
                .find(|candidate| candidate.id == "selling-requirement")
                .map(|candidate| candidate.kind),
            Some(RecapOutcomeKind::RequirementOrContext)
        );
    }

    #[test]
    fn rejects_commercial_target_promoted_with_an_incompatible_decision_basis() {
        let raw = r#"{
          "candidates": [{
            "id": "bad-price-decision",
            "topic": "commercial target",
            "kind": "decision_final",
            "basis": "target",
            "statement": "The team decided the price is €25.",
            "evidence": [{"start_s": 741, "end_s": 759, "quote": "sell for twenty five euro"}]
          }]
        }"#;

        let error =
            parse_and_validate_recap_outcome_ledger(raw, &ts3004a_transcript(), Some(1_300))
                .expect_err("target basis must never satisfy a final decision");
        assert!(error.contains("incompatible"));
    }

    #[test]
    fn rejects_action_without_owner_and_quote_outside_bound_span() {
        let missing_owner = r#"{
          "candidates": [{
            "id": "ownerless",
            "topic": "research",
            "kind": "assignment",
            "basis": "explicit_assignment",
            "statement": "Research user requirements.",
            "task": "Research user requirements",
            "evidence": [{"start_s": 1247, "end_s": 1289, "quote": "research into user requirements"}]
          }]
        }"#;
        let error = parse_and_validate_recap_outcome_ledger(
            missing_owner,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect_err("ownerless action must fail");
        assert!(error.contains("explicit owner and task"));

        let wrong_span = r#"{
          "candidates": [{
            "id": "wrong-span",
            "topic": "remote compatibility",
            "kind": "decision_final",
            "basis": "later_resolution",
            "statement": "The group chose a universal remote.",
            "evidence": [{"start_s": 741, "end_s": 759, "quote": "It should be universal"}]
          }]
        }"#;
        let error =
            parse_and_validate_recap_outcome_ledger(wrong_span, &ts3004a_transcript(), Some(1_300))
                .expect_err("quote outside the declared span must fail");
        assert!(error.contains("not verbatim"));
    }

    #[test]
    fn rejects_same_time_conflicting_terminal_states() {
        let raw = r#"{
          "candidates": [
            {
              "id": "open",
              "topic": "power source",
              "kind": "decision_unresolved",
              "basis": "options_without_resolution",
              "statement": "Power source remained open.",
              "evidence": [{"start_s": 1030, "end_s": 1068, "quote": "Rechargeable or normal batteries"}]
            },
            {
              "id": "final",
              "topic": "power source",
              "kind": "decision_final",
              "basis": "later_resolution",
              "statement": "Rechargeable was chosen.",
              "evidence": [{"start_s": 1030, "end_s": 1068, "quote": "Rechargeable or normal batteries"}]
            }
          ]
        }"#;

        let error =
            parse_and_validate_recap_outcome_ledger(raw, &ts3004a_transcript(), Some(1_300))
                .expect_err("same-time incompatible states must fail closed");
        assert!(error.contains("conflicting decision states"));
    }

    #[test]
    fn quote_grounding_tolerates_case_and_punctuation_but_not_different_words() {
        let transcript = vec![line(
            10.0,
            14.0,
            "Yes—we AGREED: ship on Tuesday, after legal clears.",
        )];
        let punctuation_variant = r#"{
          "candidates": [{
            "id": "ship",
            "topic": "launch date",
            "kind": "decision_final",
            "basis": "explicit_agreement",
            "statement": "The team agreed to ship Tuesday after legal clearance.",
            "evidence": [{"start_s":10,"end_s":14,"quote":"we agreed ship on Tuesday after legal clears"}]
          }]
        }"#;
        parse_and_validate_recap_outcome_ledger(punctuation_variant, &transcript, Some(14))
            .expect("ordered spoken words should survive punctuation and case normalization");

        let paraphrase = punctuation_variant.replace(
            "we agreed ship on Tuesday after legal clears",
            "the launch was approved for Tuesday",
        );
        let error = parse_and_validate_recap_outcome_ledger(&paraphrase, &transcript, Some(14))
            .expect_err("different words must not pass quote grounding");
        assert!(error.contains("not verbatim"));
    }

    #[test]
    fn semantic_audit_requires_one_verdict_for_every_primary_candidate() {
        let primary = parse_and_validate_recap_outcome_ledger(
            r#"{
              "candidates": [
                {
                  "id": "universal-final",
                  "topic": "remote compatibility",
                  "kind": "decision_final",
                  "basis": "later_resolution",
                  "statement": "The group chose a universal remote.",
                  "evidence": [{"start_s":830,"end_s":843,"quote":"It should be universal"}]
                },
                {
                  "id": "marketing-assignment",
                  "topic": "user requirements research",
                  "kind": "assignment",
                  "basis": "explicit_assignment",
                  "statement": "Marketing owns user-requirements research.",
                  "owner": "Marketing",
                  "task": "Research user requirements",
                  "evidence": [{"start_s":1247,"end_s":1289,"quote":"marketing person is going to need to do research into user requirements"}]
                }
              ]
            }"#,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("primary ledger should be structurally valid");
        let audit: RecapOutcomeSemanticAudit = serde_json::from_str(
            r#"{
              "source_sweep_complete": true,
              "entries": [{"candidate_id":"universal-final","verdict":"entailed"}],
              "missing_candidates": []
            }"#,
        )
        .expect("audit JSON should parse");

        let error = validate_recap_outcome_semantic_audit(
            primary,
            audit,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect_err("partial semantic audit must fail closed");
        assert_eq!(error.class, RecapOutcomeAuditFailureClass::Coverage);
    }

    #[test]
    fn missing_critical_outcome_blocks_rendering_until_targeted_confirmation() {
        let primary = parse_and_validate_recap_outcome_ledger(
            r#"{
              "candidates": [{
                "id": "energy-open",
                "topic": "power source",
                "kind": "decision_unresolved",
                "basis": "options_without_resolution",
                "statement": "Energy options remained unresolved.",
                "evidence": [{"start_s":1030,"end_s":1068,"quote":"Rechargeable or normal batteries"}]
              }]
            }"#,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("primary ledger should validate");
        let audit: RecapOutcomeSemanticAudit = serde_json::from_str(
            r#"{
              "source_sweep_complete": true,
              "entries": [{"candidate_id":"energy-open","verdict":"entailed"}],
              "missing_candidates": [{
                "id": "universal-final",
                "topic": "remote compatibility",
                "kind": "decision_final",
                "basis": "later_resolution",
                "statement": "The group chose a universal remote.",
                "evidence": [{"start_s":830,"end_s":843,"quote":"It should be universal"}]
              }]
            }"#,
        )
        .expect("audit JSON should parse");

        let pending = validate_recap_outcome_semantic_audit(
            primary,
            audit,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("complete audit should validate");
        assert!(!pending.ready_to_render());
        assert_eq!(pending.missing_candidates.len(), 1);

        let canonical = confirm_missing_recap_outcomes(
            pending,
            vec![RecapOutcomeAuditEntry {
                candidate_id: "universal-final".to_string(),
                verdict: RecapOutcomeSemanticVerdict::Entailed,
            }],
        )
        .expect("independent targeted confirmation should unlock the candidate");
        assert_eq!(canonical.accepted.final_decisions.len(), 1);
        assert_eq!(canonical.accepted.unresolved_decisions.len(), 1);
    }

    #[test]
    fn quote_grounded_false_decision_is_withheld_by_semantic_audit() {
        let primary = parse_and_validate_recap_outcome_ledger(
            r#"{
              "candidates": [{
                "id": "bad-price-decision",
                "topic": "commercial target",
                "kind": "decision_final",
                "basis": "explicit_decision",
                "statement": "The team decided the selling price is €25.",
                "evidence": [{"start_s":741,"end_s":759,"quote":"sell for twenty five euro"}]
              }]
            }"#,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("quote grounding alone cannot detect the wrong speech act");
        let audit: RecapOutcomeSemanticAudit = serde_json::from_str(
            r#"{
              "source_sweep_complete": true,
              "entries": [{
                "candidate_id":"bad-price-decision",
                "verdict":"contradicted"
              }],
              "missing_candidates": []
            }"#,
        )
        .expect("audit JSON should parse");

        let pending = validate_recap_outcome_semantic_audit(
            primary,
            audit,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("semantic disagreement should be a typed safe outcome");
        let canonical = confirm_missing_recap_outcomes(pending, Vec::new())
            .expect("no missing candidate confirmation is needed");
        assert!(canonical.accepted.final_decisions.is_empty());
        assert_eq!(canonical.rejected_candidate_count, 1);
    }

    #[test]
    fn deterministic_surfaces_derive_from_the_canonical_outcome_state() {
        let ledger = parse_and_validate_recap_outcome_ledger(
            r#"{
              "candidates": [
                {
                  "id": "universal-final",
                  "topic": "remote compatibility",
                  "kind": "decision_final",
                  "basis": "later_resolution",
                  "statement": "The group chose a universal remote.",
                  "evidence": [{"start_s":830,"end_s":843,"quote":"It should be universal"}]
                },
                {
                  "id": "energy-open",
                  "topic": "power source",
                  "kind": "decision_unresolved",
                  "basis": "options_without_resolution",
                  "statement": "Energy options remained unresolved.",
                  "evidence": [{"start_s":1030,"end_s":1068,"quote":"Rechargeable or normal batteries"}]
                },
                {
                  "id": "marketing-assignment",
                  "topic": "user requirements research",
                  "kind": "assignment",
                  "basis": "explicit_assignment",
                  "statement": "Marketing owns user-requirements research.",
                  "owner": "Marketing",
                  "task": "Research user requirements",
                  "evidence": [{"start_s":1247,"end_s":1289,"quote":"marketing person is going to need to do research into user requirements"}]
                }
              ]
            }"#,
            &ts3004a_transcript(),
            Some(1_300),
        )
        .expect("canonical fixture should validate");
        let canonical = CanonicalRecapOutcomeLedger {
            accepted: ledger,
            rejected_candidate_count: 0,
        };

        let surfaces = canonical_outcome_surfaces(&canonical);
        assert_eq!(surfaces.decisions.len(), 1);
        assert!(surfaces.decisions[0].contains("13:50-14:03"));
        assert_eq!(surfaces.open_questions.len(), 1);
        assert!(surfaces.open_questions[0].contains("17:10-17:48"));
        assert_eq!(surfaces.actions.len(), 1);
        assert!(surfaces.actions[0].contains("Marketing"));
        assert!(surfaces.actions[0].contains("20:47-21:29"));
    }
}
