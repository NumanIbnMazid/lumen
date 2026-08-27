//! Choose a recap template from the meeting's own content (LUM-0250).
//!
//! The ten templates already existed; what did not was choosing between them.
//! `summary_template` is one global setting, so a standup, a customer call and a
//! lecture all get whichever the user last picked, and the templates exist
//! precisely because those want different summaries.
//!
//! # Why this is a transparent rule set and not a model call
//!
//! A wrong template is worse than no template: a lecture rendered as a standup
//! reads as a broken summary rather than a wrong setting, and the reader has no
//! way to tell which it was. That argues for a classifier whose every decision
//! can be read, tested and explained, and which can say *"I do not know"* —
//! rather than one that is confidently wrong in ways nobody can reproduce.
//!
//! So the rule is: score each template on distinctive phrases, and only commit
//! when the winner clears both an absolute floor and a margin over the
//! runner-up. Anything else falls back to the generic recap. A meeting that is
//! genuinely two things scores two templates similarly, fails the margin, and
//! gets the generic one — which is the correct answer, not a failure.
//!
//! # What has NOT been established
//!
//! There is no labelled corpus of real meetings in this repository, so this has
//! **not** been measured for per-class accuracy on real data. That is why
//! selection is opt-in (`summary_template = "auto"`) rather than the default:
//! nobody's existing summaries change until they ask for it. Closing that gap
//! needs hand-labelled meetings, and is recorded in LUM-0250.

/// Below this many words a transcript cannot support a confident reading. A
/// twenty-second recording is not a lecture, whatever words happen to be in it.
const MIN_WORDS_FOR_A_VERDICT: usize = 120;

/// A winner must clear this score before it beats the generic recap at all.
const MIN_SCORE: f32 = 3.0;

/// ...and must beat the runner-up by this ratio, so a meeting that is genuinely
/// two things is reported as neither rather than as the wrong one.
const MIN_MARGIN_RATIO: f32 = 1.5;

/// The generic recap. Also what every uncertain answer resolves to.
pub const FALLBACK_TEMPLATE: &str = "smart_recap";

#[derive(Debug, Clone, PartialEq)]
pub struct TemplateChoice {
    pub slug: String,
    /// Why this was chosen, in words a reader can check against the transcript.
    /// Never contains meeting content — only the rule that fired.
    pub reason: String,
    /// True when the content actually decided it, false when this is the
    /// fallback. The UI needs the difference to avoid claiming a guess is a
    /// finding.
    pub from_content: bool,
}

impl TemplateChoice {
    fn fallback(reason: impl Into<String>) -> Self {
        Self {
            slug: FALLBACK_TEMPLATE.to_string(),
            reason: reason.into(),
            from_content: false,
        }
    }
}

/// Phrases that distinguish one kind of meeting from the others. Deliberately
/// phrases rather than single words: "budget" alone appears in every kind of
/// meeting, "what is your budget" does not.
struct TemplateSignals {
    slug: &'static str,
    /// Weighted so a phrase that only ever occurs in one kind of meeting counts
    /// for more than one that merely leans.
    strong: &'static [&'static str],
    weak: &'static [&'static str],
}

const SIGNALS: &[TemplateSignals] = &[
    TemplateSignals {
        slug: "team_sync",
        strong: &[
            "what i did yesterday",
            "working on today",
            "any blockers",
            "i'm blocked on",
            "im blocked on",
            "stand up",
            "standup",
            "round robin",
        ],
        weak: &["yesterday i", "today i will", "blocker", "sprint", "ticket"],
    },
    TemplateSignals {
        slug: "candidate_interview",
        strong: &[
            "tell me about yourself",
            "walk me through your",
            "why do you want to work",
            "do you have any questions for us",
            "your greatest weakness",
            "years of experience",
        ],
        weak: &[
            "resume",
            "cv",
            "your background",
            "previous role",
            "candidate",
        ],
    },
    TemplateSignals {
        slug: "training_lecture",
        strong: &[
            "today we will cover",
            "today we'll cover",
            "in this lesson",
            "the key takeaway is",
            "any questions before we move on",
            "as you can see on the slide",
        ],
        weak: &["chapter", "lesson", "syllabus", "exercise", "textbook"],
    },
    TemplateSignals {
        slug: "one_on_one",
        strong: &[
            "how are you feeling about",
            "your career",
            "career growth",
            "feedback for me",
            "how can i support you",
            "your development",
        ],
        weak: &[
            "one on one",
            "check in",
            "promotion",
            "goals for this quarter",
        ],
    },
    TemplateSignals {
        slug: "sales_discovery",
        strong: &[
            "what is your budget",
            "what's your budget",
            "decision maker",
            "send over a proposal",
            "pricing tiers",
            "contract term",
            "discount",
        ],
        weak: &["pricing", "proposal", "procurement", "renewal", "quote"],
    },
    TemplateSignals {
        slug: "client_call",
        strong: &[
            "statement of work",
            "the deliverable",
            "scope creep",
            "change request",
            "against the timeline",
            "invoice",
        ],
        weak: &["deliverable", "milestone", "scope", "sign off", "handover"],
    },
    TemplateSignals {
        slug: "design_engineering_review",
        strong: &[
            "pull request",
            "merge conflict",
            "the api returns",
            "roll back the deploy",
            "p99",
            "latency budget",
            "design doc",
        ],
        weak: &[
            "deploy",
            "refactor",
            "endpoint",
            "schema",
            "regression",
            "roadmap",
            "backlog",
        ],
    },
    TemplateSignals {
        slug: "brainstorm_workshop",
        strong: &[
            "let's brainstorm",
            "lets brainstorm",
            "no bad ideas",
            "throw out ideas",
            "what if we",
            "blue sky",
        ],
        weak: &["idea", "ideas", "workshop", "post it", "vote on"],
    },
];

/// How many of `phrases` appear at all — deliberately *distinct phrases*, not
/// total occurrences. Saying "idea" forty times is one piece of evidence said
/// loudly, not forty pieces, and scoring it as forty let a single repeated word
/// decide a verdict on its own.
fn distinct_hits(haystack: &str, phrases: &[&str]) -> usize {
    phrases
        .iter()
        .filter(|phrase| !phrase.is_empty() && haystack.contains(**phrase))
        .count()
}

/// Score every template against the transcript and return the ranking, highest
/// first. Exposed for the tests and for explaining a decision.
pub fn score_templates(transcript: &str) -> Vec<(&'static str, f32)> {
    let haystack = transcript.to_lowercase();
    let mut scored: Vec<(&'static str, f32)> = SIGNALS
        .iter()
        .map(|signals| {
            let strong = distinct_hits(&haystack, signals.strong);
            let weak = distinct_hits(&haystack, signals.weak);
            // A strong phrase is worth three weak ones. With MIN_SCORE at 3 this
            // means a verdict needs either one phrase that only ever occurs in
            // this kind of meeting, or three different weaker ones agreeing.
            let score = (strong as f32) * 3.0 + (weak as f32);
            (signals.slug, score)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    scored
}

/// Choose a template for one meeting, or decline to.
pub fn select_recap_template(transcript: &str) -> TemplateChoice {
    let word_count = transcript.split_whitespace().count();
    if word_count < MIN_WORDS_FOR_A_VERDICT {
        return TemplateChoice::fallback(format!(
            "too short to classify ({word_count} words, needs {MIN_WORDS_FOR_A_VERDICT})"
        ));
    }

    let scored = score_templates(transcript);
    let Some(&(best_slug, best_score)) = scored.first() else {
        return TemplateChoice::fallback("no templates are configured");
    };
    let runner_up = scored.get(1).map(|(_, score)| *score).unwrap_or(0.0);

    if best_score < MIN_SCORE {
        return TemplateChoice::fallback(format!(
            "no template's signals were strong enough (best {best_score:.0}, needs {MIN_SCORE:.0})"
        ));
    }
    // A zero runner-up is an unambiguous win; otherwise require real separation.
    if runner_up > 0.0 && best_score < runner_up * MIN_MARGIN_RATIO {
        return TemplateChoice::fallback(format!(
            "this meeting reads as more than one kind ({best_slug} {best_score:.0} vs \
             runner-up {runner_up:.0}), so the generic recap is the honest choice"
        ));
    }

    TemplateChoice {
        slug: best_slug.to_string(),
        reason: format!("content matched {best_slug} ({best_score:.0} vs {runner_up:.0})"),
        from_content: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Long enough to clear the word floor without carrying any template's
    /// signals — the neutral filler every fixture below is padded with.
    fn filler(words: usize) -> String {
        "the and then so we that it a of to "
            .split_whitespace()
            .cycle()
            .take(words)
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn transcript(body: &str) -> String {
        format!("{body} {}", filler(MIN_WORDS_FOR_A_VERDICT + 40))
    }

    #[test]
    fn a_standup_is_recognised_as_a_team_sync() {
        let choice = select_recap_template(&transcript(
            "Morning everyone, let's do the standup. What I did yesterday was the import job. \
             Working on today is the retry path. Any blockers? I'm blocked on the staging key.",
        ));
        assert_eq!(choice.slug, "team_sync", "{}", choice.reason);
        assert!(choice.from_content);
    }

    #[test]
    fn an_interview_is_recognised() {
        let choice = select_recap_template(&transcript(
            "Thanks for joining. Tell me about yourself and your background. \
             Walk me through your last project. Do you have any questions for us?",
        ));
        assert_eq!(choice.slug, "candidate_interview", "{}", choice.reason);
    }

    #[test]
    fn a_sales_call_is_not_mistaken_for_a_client_call() {
        let choice = select_recap_template(&transcript(
            "So what is your budget for this? Who is the decision maker on your side? \
             I can send over a proposal with the pricing tiers and a discount for annual.",
        ));
        assert_eq!(choice.slug, "sales_discovery", "{}", choice.reason);
    }

    #[test]
    fn an_engineering_review_is_recognised() {
        let choice = select_recap_template(&transcript(
            "The pull request is green but the api returns a 500 under load. \
             p99 is past the latency budget so we should roll back the deploy. \
             The design doc needs the schema change.",
        ));
        assert_eq!(
            choice.slug, "design_engineering_review",
            "{}",
            choice.reason
        );
    }

    // The three cases the ticket named, which decide whether this is safe to ship.

    #[test]
    fn a_meeting_that_is_genuinely_two_things_gets_the_generic_recap() {
        // Half standup, half sales call, on purpose.
        let choice = select_recap_template(&transcript(
            "Any blockers? What I did yesterday was the import job. Standup first. \
             Then: what is your budget, who is the decision maker, I'll send over a proposal.",
        ));
        assert_eq!(
            choice.slug, FALLBACK_TEMPLATE,
            "a two-topic meeting must not be forced into one of them: {}",
            choice.reason
        );
        assert!(!choice.from_content);
    }

    #[test]
    fn a_twenty_second_recording_is_never_classified() {
        let choice = select_recap_template(
            "Let's brainstorm. No bad ideas. What if we tried the other approach.",
        );
        assert_eq!(choice.slug, FALLBACK_TEMPLATE);
        assert!(choice.reason.contains("too short"), "{}", choice.reason);
    }

    #[test]
    fn silence_is_not_a_lecture() {
        assert_eq!(select_recap_template("").slug, FALLBACK_TEMPLATE);
        assert_eq!(select_recap_template("   \n  ").slug, FALLBACK_TEMPLATE);
    }

    #[test]
    fn an_ordinary_meeting_with_no_distinctive_signals_stays_generic() {
        let choice = select_recap_template(&transcript(
            "Right, shall we start. I think that works. Let's pick it up next week.",
        ));
        assert_eq!(choice.slug, FALLBACK_TEMPLATE, "{}", choice.reason);
        assert!(!choice.from_content);
    }

    #[test]
    fn one_word_repeated_cannot_carry_a_verdict() {
        // "idea" is a weak brainstorm signal; forty of them is still not evidence.
        let choice = select_recap_template(&transcript(&"idea ".repeat(40)));
        assert_eq!(
            choice.slug, FALLBACK_TEMPLATE,
            "weak signals are capped so repetition cannot decide: {}",
            choice.reason
        );
    }

    #[test]
    fn the_reason_never_leaks_meeting_content() {
        // Every reason string is built from slugs and numbers only — a private
        // phrase from the transcript must never reach a log or the UI.
        let secret = "acquisition of Northwind by Contoso";
        for body in [
            format!("{secret} what is your budget who is the decision maker"),
            format!("{secret} any blockers standup what i did yesterday"),
            format!("{secret} nothing distinctive at all here"),
        ] {
            let choice = select_recap_template(&transcript(&body));
            assert!(
                !choice.reason.to_lowercase().contains("northwind"),
                "reason leaked transcript content: {}",
                choice.reason
            );
        }
    }

    #[test]
    fn scoring_is_deterministic_and_ranked() {
        let text = transcript("any blockers standup what i did yesterday");
        let first = score_templates(&text);
        let second = score_templates(&text);
        assert_eq!(first, second, "the same transcript must score identically");
        assert!(
            first.windows(2).all(|w| w[0].1 >= w[1].1),
            "scores must come back ranked"
        );
    }
}
