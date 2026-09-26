# Speaker and transcript flow redesign

Status: In Progress under LUM-0287 / #419. This is the replacement product contract and implementation order, not completed acceptance.

## Reader experience
Speech appears immediately in a quiet streaming tail. Completed words settle into readable sentences inside a speaker turn. Each turn has one identity heading and an unobtrusive start time. Provider chunks and internal attribution fragments do not become repeated name chips. A short interjection by a different speaker remains a separate turn even when it is not a full sentence. Unknown speech stays visibly unassigned until its own evidence supports an identity.

Clicking a speaker opens correction choices with explicit scope: this spoken span or this speaker throughout the meeting. Playback, text selection, keyboard focus and correction remain anchored to source intervals as the view settles. Mixed-speaker text shows whose words are whose; it never uses a majority speaker as the heading for everybody. Saved and live views use the same read model.

## Data contract
Keep three independent concepts: immutable audio/text source receipts, acoustic speaker evidence, and readable display turns. A vendor label is a session hint, not a permanent person. A display name is not an identity key. Paragraph merging may change only presentation; it cannot train profiles, rewrite words or make an uncertain attribution certain. Manual corrections carry explicit source scope and survive later recognition.

A source fragment retains exact text, timestamps, provider provenance and correction handle. A display turn references those fragments and a qualified speaker identity. Uniform known fragments may read as one sentence. Mixed, unknown or conflicting fragments cannot silently inherit the surrounding name. Late evidence updates only supported source ranges. Identity constraints and refusal evidence must survive clustering, naming, saving and reload.

## Ordered work units
1. **Readable known speech:** replace blanket ownership-metadata barriers in transcriptParagraphs/reflow with qualified homogeneous ownership. Remove redundant per-fragment chips when the heading already identifies the entire source. Preserve exact correction controls for genuine mixed or unresolved spans. Add modern-source integration regressions through the renderer.
2. **Mixed speech and correction:** project consecutive owner spans into stable reader turns without changing source containers. Establish selection/focus/scroll anchors and precise multi-source correction semantics before moving controls. Replace tiny fragment-chip lists with accessible speaker-turn controls. Handle overlap explicitly.
3. **Identity evidence lifecycle:** reproduce distinct-voice collapse in the real core. Separate provisional voices from permanent profiles; require independent evidence for reuse, preserve simultaneous-speaker exclusions and correction negatives, and never train from uncertain mixed/short windows. Review constrained first-sighting recovery plan and prove the actual corroborating source receipt. No threshold relaxation to satisfy scores.
4. **Unified live/saved surface:** one speaker heading/start time per turn, a stable streaming tail, readable body type, clear listening/reconnecting/saving/failure states, and scroll following that yields to the reader. Verify dark/light, keyboard, reduced motion and long sessions.
5. **Acceptance and shipping:** score public clean/adverse/short/overlap recordings with enrollment disjoint from testing. Measure wrong-name and merged-speaker duration, unknown duration, first-text and identity-settle latency, lost/duplicated text, correction durability and layout movement separately. Exercise real native local/vendor routes, Stop/reopen and profile continuity. Integrate reviewed PR418 before PR423 with full exact clean-commit parity.

## Initial acceptance cases
- Three same-speaker provider chunks forming one sentence produce one speaker heading and one continuous sentence, with no repeated attribution chips or lost words.
- Different speaker IDs with equal display names remain separate. Unknown and overlapping speech never joins a surrounding identity for cosmetic neatness.
- Correcting one source range does not change concurrent or unrelated speech. Mixed and anonymous corrections remain reachable.
- Partial text appears without waiting for sentence punctuation or identity confirmation. Sealed text is conserved across later ownership updates and reload.
- Native quality remains a separate gate from component/headless tests. No universal accuracy claim or Done status until measured acceptance and landed state agree.

## Current limits
Only the first unit is being implemented at this boundary. The known eleven frozen quality failures, native cleanup coordination and unmerged PR418/423 remain open. Account headroom is limited; durable checkpoints preserve unfinished units. No data deletion, profile reset or new dependency is required for the first unit.
