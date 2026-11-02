# LUM-0348 browser design QA

Synthetic browser evidence captured on November 3, 2026. Before images use the
pre-implementation source at commit c9f0ea35. After images use the reviewed implementation
at commit 786faf7a, plus the reviewed recording-Assistant duplication fix. No native app, credentials, private library or vendor requests were used.
The baseline mock displayed managed account chrome even in personal mode; the
updated mock correctly reflects the personal build. This is a preview correction.

| Surface | Daybreak before | Daybreak after | Midnight before | Midnight after |
| --- | --- | --- | --- | --- |
| OpenAI settings | [Before](before-daybreak-ai-settings.png) | [After](after-daybreak-ai-settings.png) | [Before](before-midnight-ai-settings.png) | [After](after-midnight-ai-settings.png) |
| Help | [Before](before-daybreak-help.png) | [After](after-daybreak-help.png) | [Before](before-midnight-help.png) | [After](after-midnight-help.png) |

Standalone chat is new, so it has no before image. [Daybreak Stop recovery](daybreak-chat-stopped.png)
uses one explicitly selected synthetic recording. [Midnight general chat](midnight-chat.png)
shows no meeting context and a synthetic reply. The recording Assistant also has [Daybreak before](before-daybreak-recording-assistant.png),
[Daybreak after](after-daybreak-recording-assistant.png),
[Midnight before](before-midnight-recording-assistant.png) and
[Midnight after](after-midnight-recording-assistant.png) captures. This additional
check found duplicate connection details in the empty view; the corrected view
keeps one connection summary beside the composer, with five focused tests passing.

Accepted browser interactions: Help-to-settings navigation; immediate model/effort
changes retained across navigation; unknown model restricted to Provider default;
explicit context; visible first reply; keyboard submission; empty/disconnected,
pending/disabled, success and Stop states in Daybreak and Midnight. Chat was also
checked at 960x720. Hover and focus remained legible. Reduced-motion,
reduced-transparency and increased-contrast preferences were emulated in the
browser; viewport/media overrides were reset. Native OS accessibility settings
and WebView behavior were not tested.

Independent interaction tests cover preserving reader scroll position and Jump to
latest reply. Browser screenshots do not prove native IPC, persistent storage,
model eligibility, provider billing, recording permissions or inference quality.
Full local pnpm verify passed at commit 786faf7a; final PR checks are separate evidence.
