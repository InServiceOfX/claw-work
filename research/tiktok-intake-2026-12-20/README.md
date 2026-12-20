# TikTok intake — 2026-12-20

Two public TikToks parsed on December 20, 2026. Notes, transcripts, screenshots, claims, and product links are in this folder. The mp4 and wav stay in workspace `Data/Public/tiktoks/` and are not committed. Raw video is the same rule as [docs/shortform/tiktok](../../docs/shortform/tiktok/README.md).

Speech is local Whisper large-v3-turbo, then corrected against burned-in captions where a name was wrong. Counts below are what TikTok returned that morning. They move.

| Video | Folder | What it is |
| --- | --- | --- |
| [@themarketinginternss 7721169493212400910](https://www.tiktok.com/@themarketinginternss/video/7721169493212400910) | [Stef prompting tips](videos/themarketinginternss-7721169493212400910/README.md) | First name Stef only. ELI5, "mega swarms," a model list, a Willow rank card |
| [@itstundealao 7717702037370047766](https://www.tiktok.com/@itstundealao/video/7717702037370047766) | [Treg doomscroll](videos/itstundealao-7717702037370047766/README.md) | Fact or Hype on `/doomscroll` |

The Tunde clip uses the format in [tiktok-itstundealao-2026-11-06/themes/03-fact-or-hype-format.md](../tiktok-itstundealao-2026-11-06/themes/03-fact-or-hype-format.md). That November catalog is unchanged. This video is later.

## Products parsed out

| Name | Seen as | Link checked | Claim in the clip | What holds up |
| --- | --- | --- | --- | --- |
| Stef (surname not established) | Interviewer says Stef. No surname on the card or in the audio. | Clip transcript and frames. Instagram [@themarketinginterns](https://www.instagram.com/themarketinginterns/) says it is interning at [@joinfoundable](https://www.instagram.com/joinfoundable/). | "Top three prompter in the world," Willow rank 3rd last week. | The account is attached to Foundable. Foundable's co-founder Stefan Stoll is a different public name, and no personal profile ties this face to that surname. The earlier identification is withdrawn. |
| Treg `/doomscroll` | Install line `npx skills add superdesigndev/treg --skill doomscroll`. Header "Treg (OpenRouter for Tools)." | [github.com/superdesigndev/treg](https://github.com/superdesigndev/treg), [treg.to/doomscroll](https://treg.to/doomscroll), [skills.sh skill page](https://www.skills.sh/superdesigndev/treg/doomscroll) | Agent reads recent posts and returns the ones worth watching. Demo: 272 GTA 6 posts for $0.02. This run: 89 TikToks, 14 searches, $0.02 on Treg, $3.96 Claude session. Verdict spoken as "100% fact." | Repo exists. GitHub license field was `NOASSERTION` on 2026-12-20. About 11.2K stars then. The $0.02 and $3.96 are both on screen. "Fact" means he would make videos from the picks, not that the money claims in those TikToks are true. The on-screen log includes a failed merge-script step. |
| Willow | Card: "Rank (Last Week) 3rd," captioned "top three prompter." | [willowvoice.com](https://willowvoice.com/), [leaderboard client](https://app.willowvoice.com/assets/leaderboard-CkW2cEen.js) | 3rd last week is proof he is a top-three prompter. | The board ranks words dictated. Logged out, third place is a hardcoded placeholder (initials EM), not Stef. His card is a signed-in share and was not checked against a public ranking. |
| Claude Code, Codex, Antigravity | Spoken and captioned as harnesses to switch between. | Not re-fetched. Names are the captions. | Don't fixate on one. | Preference, not a bake-off. |
| Neon, Opus, Fable, Astra | Caption keep-list, in that order. | Not re-fetched. Opus 5.5 is also the footer model in the Tunde Claude panel. | "Stick to" these. "These are the greatest models to work with." | His list on this day. |
| Kimi, Qwen | Caption skip-list. | Not re-fetched. | "none of that." | His list on this day. |
| Professor Glitch TikTok | Played as one of six doomscroll hits. On-screen "$20,000 for it" and "an agency site? $20,000." | No separate product page. It is a video the agent ranked. | Tunde calls it a crazy claim he could cover. | The dollar figure is the other creator's overlay. |

npm on the install frame asks to add `skills@1.10.1`. That is the skills installer, not Treg.

## Claims not to carry forward as facts

- 10 hours of work becomes 1 hour if you say "mega swarms."
- Willow rank 3rd means top-three prompter.
- "$3,000 with Claude in 30 days," "129 videos edited with Claude in a month," and "$20,000 for an agency site" are outcomes. They are claims inside videos the skill found.
- Treg's two-cent figure and the $3.96 Claude session are different bills. Quote the one you mean.
