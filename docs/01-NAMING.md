# 01 — Naming

You asked for something **short, attractive, and concise**. Here are the candidates I'd seriously consider, ranked.

## Top recommendation: **Lumen**

- **Meaning:** Latin for "light." In meetings you're often *in the dark* about what was said and decided — Lumen *illuminates* the conversation.
- **Length:** 5 letters, 2 syllables (LOO-men).
- **Domain feel:** `lumen.app`, `getlumen.com`, `uselumen.com` are typical patterns.
- **Tagline ideas:**
  - *"See every meeting clearly."*
  - *"Light on every word."*
- **Watchouts:** Lumen Technologies (telco, B2B) exists but has no consumer overlap. Several small SaaS use it but none dominate consumer meeting-AI. Verify domain + trademark before committing.

## Strong alternatives

### **Recapt**
- Mash-up of *recap* + *capture* + *transcript*. Made-up so it's defensible.
- 6 letters, 2 syllables (REE-kapt).
- Verbs nicely: *"Recapt your meeting"*, *"Recapt'd it"*.
- Domain `recapt.app` or `recapt.com` — very likely available.

### **Mneme** *(NEE-mee)*
- Greek goddess of memory.
- Distinctive, memorable, conversation-starter.
- Risk: pronunciation confusion. Could be a feature in branding ("the silent M" jokes) or a bug.

### **Notari**
- Rhymes with notary, evokes notes + record-keeping authority.
- 6 letters, soft and approachable.
- Italian flavor, sophisticated.

### **Verba**
- Latin "words." Short (5 letters), clean.
- Easy worldwide pronunciation.
- Slightly generic in the AI/notes space.

### **Sonari**
- From Latin *sonus* (sound) + suffix making it feel like a name.
- "Sonari heard your meeting." Pleasant.

### **Kortex**
- Brain cortex with a K. Tech-y, distinctive.
- Risk: several existing apps use Cortex/Kortex. Check carefully.

## Rejected (and why)

| Name | Reason rejected |
|------|-----------------|
| Echo | Generic, Amazon owns the mindshare |
| Scribe | Multiple existing competitors with this exact name |
| Quill | Heavily used in writing tools |
| Memoir | Too literary, doesn't say "meetings" |
| Clarity | Too generic, taken everywhere |
| Synapse | Already a popular meditation/note app |
| Verbatim | Long, mouthful |
| MeetingAI / SmartMeet | Generic, can't trademark |

## Decision checklist before committing

1. [ ] Is `<name>.com` or `.app` available? (use `instantdomainsearch.com`)
2. [ ] Is the **trademark** clear in your target markets? Search USPTO + EUIPO + Bangladesh DPDT.
3. [ ] Does it work as a **verb**? *("Let me Lumen this call.")*
4. [ ] Does it work in **Bengali script** alongside English? Lumen → লুমেন reads cleanly.
5. [ ] Is the **GitHub org / npm / GitHub handle** available?
6. [ ] **Sleep on it** for 48 hours before locking in.

## Default for the rest of the docs

The remaining documents use **`Lumen`** as the working name. If you pick something else, do a global find/replace before starting development. The brand name appears in:

- `package.json` `name` field
- Tauri `tauri.conf.json` `productName` and `identifier`
- App window title
- About dialog
- README and marketing copy

That's the only blast radius — the codebase itself will use neutral module names (`recorder`, `transcriber`, etc.) so renaming is a 5-minute operation, not a refactor.
