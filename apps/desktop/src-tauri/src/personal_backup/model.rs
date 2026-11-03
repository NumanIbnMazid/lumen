use serde::{Deserialize, Serialize};

pub const SCHEMA: u32 = 1; // logical recording remains compatible with schema-1 restores
pub const MANIFEST_SCHEMA: u32 = 2;
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ContentSelection {
    pub transcript: bool,
    pub summary: bool,
    pub notes: bool,
    pub audio: bool,
}
impl ContentSelection {
    pub fn has_text(self) -> bool {
        self.transcript || self.summary || self.notes
    }
    pub fn project(self, source: &PortableRecording) -> PortableRecording {
        let mut data = source.clone();
        if !self.transcript {
            data.segments.clear();
            data.speakers.clear();
        }
        if !self.summary {
            data.summary = None;
        }
        if !self.notes {
            data.notes.clear();
        }
        data
    }
    pub fn text_files(self) -> Vec<&'static str> {
        let mut files = vec!["recording.json"];
        if self.transcript {
            files.extend(["transcript.md", "transcript.srt"]);
        }
        if self.summary {
            files.push("summary.md");
        }
        if self.notes {
            files.push("notes.md");
        }
        files
    }
}

pub const MAX_JSON: u64 = 32 * 1024 * 1024;
pub const MAX_AUDIO: u64 = 512 * 1024 * 1024;
const MAX_TIME: i64 = 7 * 24 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableRecording {
    pub schema: u32,
    pub title: String,
    pub created_at: i64,
    pub duration_ms: i64,
    pub completion_state: Option<String>,
    pub speakers: Vec<PortableSpeaker>,
    pub segments: Vec<PortableSegment>,
    pub summary: Option<PortableSummary>,
    pub notes: Vec<PortableNote>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableSpeaker {
    pub label: String,
    pub name: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub speaker: Option<usize>,
    pub language: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableSummary {
    pub title: String,
    pub fallback_notice: Option<String>,
    pub sections: Vec<PortableSection>,
    pub action_items: Vec<String>,
    pub timestamps: Vec<PortableTimestamp>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableSection {
    pub title: String,
    pub content: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableTimestamp {
    pub label: String,
    pub time_s: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortableNote {
    pub timestamp_ms: i64,
    pub text: String,
}

impl PortableRecording {
    pub fn validate(&self) -> Result<(), String> {
        let text_ok = |text: &str, max: usize| text.len() <= max && !text.contains('\0');
        if self.schema != SCHEMA {
            return Err(
                "This backup version is not supported. Update Lumen before restoring it.".into(),
            );
        }
        if !(0..253_402_300_800_000).contains(&self.created_at)
            || !(0..=MAX_TIME).contains(&self.duration_ms)
            || !text_ok(&self.title, 640)
            || self
                .completion_state
                .as_deref()
                .is_some_and(|state| !["unknown", "complete", "incomplete"].contains(&state))
            || self.speakers.len() > 256
            || self.segments.len() > 200_000
            || self.notes.len() > 10_000
        {
            return Err("The backup exceeds the supported recording limits.".into());
        }
        let mut labels = std::collections::HashSet::new();
        for speaker in &self.speakers {
            if speaker.label.is_empty()
                || !text_ok(&speaker.label, 256)
                || !labels.insert(&speaker.label)
                || speaker.name.as_ref().is_some_and(|n| !text_ok(n, 640))
            {
                return Err("The backup has invalid speaker labels.".into());
            }
        }
        for segment in &self.segments {
            if !(0..=MAX_TIME).contains(&segment.start_ms)
                || segment.end_ms < segment.start_ms
                || segment.end_ms > MAX_TIME
                || !text_ok(&segment.text, 1024 * 1024)
                || segment
                    .speaker
                    .is_some_and(|index| index >= self.speakers.len())
                || segment.language.as_ref().is_some_and(|l| !text_ok(l, 32))
            {
                return Err("The backup has invalid transcript segments.".into());
            }
        }
        if self
            .notes
            .iter()
            .any(|n| !(0..=MAX_TIME).contains(&n.timestamp_ms) || !text_ok(&n.text, 1024 * 1024))
        {
            return Err("The backup has invalid notes.".into());
        }
        if let Some(summary) = &self.summary {
            if !text_ok(&summary.title, 4096)
                || summary
                    .fallback_notice
                    .as_ref()
                    .is_some_and(|notice| !text_ok(notice, 16 * 1024))
                || summary.sections.len() > 1000
                || summary.action_items.len() > 10_000
                || summary.timestamps.len() > 10_000
                || summary
                    .sections
                    .iter()
                    .any(|s| !text_ok(&s.title, 4096) || !text_ok(&s.content, 4 * 1024 * 1024))
                || summary
                    .action_items
                    .iter()
                    .any(|s| !text_ok(s, 1024 * 1024))
                || summary.timestamps.iter().any(|s| {
                    !s.time_s.is_finite()
                        || s.time_s < 0.0
                        || s.time_s > MAX_TIME as f64 / 1000.0
                        || !text_ok(&s.label, 4096)
                })
            {
                return Err("The backup has an invalid summary.".into());
            }
        }
        Ok(())
    }

    pub fn transcript_text(&self) -> String {
        let mut out = format!("# {}\n\n", self.title);
        if self.completion_state.as_deref() == Some("incomplete") {
            out.push_str("> Capture incomplete: some meeting content may be missing.\n\n");
        }
        for segment in &self.segments {
            let speaker = segment.speaker.and_then(|index| self.speakers.get(index));
            let label = speaker
                .map(|s| s.name.as_deref().unwrap_or(&s.label))
                .unwrap_or("Unknown speaker");
            out.push_str(&format!(
                "[{}] {}: {}\n\n",
                clock(segment.start_ms),
                label,
                segment.text
            ));
        }
        out
    }
    pub fn transcript_srt(&self) -> String {
        let mut out = String::new();
        for (index, segment) in self.segments.iter().enumerate() {
            let speaker = segment.speaker.and_then(|i| self.speakers.get(i));
            let label = speaker
                .map(|s| s.name.as_deref().unwrap_or(&s.label))
                .unwrap_or("Unknown speaker");
            out.push_str(&format!(
                "{}\n{} --> {}\n{}: {}\n\n",
                index + 1,
                clock(segment.start_ms),
                clock(segment.end_ms),
                label,
                segment.text
            ));
        }
        out
    }
    pub fn summary_text(&self) -> String {
        let Some(summary) = &self.summary else {
            return "No summary was included.\n".into();
        };
        let mut out = format!("# {}\n\n", summary.title);
        if self.completion_state.as_deref() == Some("incomplete") {
            out.push_str("> Capture incomplete: some meeting content may be missing.\n\n");
        }
        if let Some(notice) = &summary.fallback_notice {
            out.push_str(&format!("> {notice}\n\n"));
        }
        for section in &summary.sections {
            out.push_str(&format!("## {}\n\n{}\n\n", section.title, section.content));
        }
        if !summary.action_items.is_empty() {
            out.push_str("## Action items\n\n");
        }
        for item in &summary.action_items {
            out.push_str(&format!("- {item}\n"));
        }
        if !summary.timestamps.is_empty() {
            out.push_str("\n## Key moments\n\n");
        }
        for item in &summary.timestamps {
            out.push_str(&format!(
                "- [{}] {}\n",
                clock((item.time_s * 1000.0) as i64),
                item.label
            ));
        }
        out
    }
    pub fn notes_text(&self) -> String {
        let mut out = String::from("# Notes\n\n");
        for note in &self.notes {
            out.push_str(&format!("[{}] {}\n\n", clock(note.timestamp_ms), note.text));
        }
        out
    }
}

fn clock(ms: i64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub fn year_month(ms: i64) -> (i64, i64) {
    // Gregorian civil date from days since the Unix epoch.
    let z = ms / 86_400_000 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = mp + if mp < 10 { 3 } else { -9 };
    if month <= 2 {
        year += 1;
    }
    (year, month)
}

pub fn readable_date(ms: i64) -> String {
    let (year, month) = year_month(ms);
    let z = ms / 86_400_000 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}{:02}{:02}",
        ms / 3_600_000 % 24,
        ms / 60_000 % 60,
        ms / 1000 % 60
    )
}
