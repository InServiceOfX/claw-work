# Fact or Hype? — Treg `/doomscroll`

[Original TikTok](https://www.tiktok.com/@itstundealao/video/7717702037370047766) · Tunde Alao (@itstundealao) · Thursday, December 10, 2026 · 104.98 seconds · 576 × 1024

Post caption: "Fact or Hype?"

Public counts when fetched the morning of December 20, 2026: 138.2K views, 8,299 likes, 64 comments, 1,408 reposts.

Media, not in git: `Data/Public/tiktoks/itstundealao-7717702037370047766/itstundealao-treg-doomscroll-fact-or-hype-7717702037370047766.mp4`

SHA-256 `2cd548d80c9ccc0a10d63acd12467c0981a08f4a95680cf9a5036ce6a48f2ac9`

- [Plain transcript](transcript.txt) and [timestamped SRT](transcript.srt). Local Whisper large-v3-turbo. "doomscroll" and "Treg" were aligned to the on-screen spelling.

Format notes from the November pass: [03-fact-or-hype-format.md](../../../tiktok-itstundealao-2026-11-06/themes/03-fact-or-hype-format.md). This clip has the claim, the source on screen, a live install, a cost, and a spoken verdict. The FACT and HYPE boxes stay empty the whole time. The verdict is the last spoken line, "100% fact."

| Time | What is on screen |
| --- | --- |
| [00:01](screenshots/01-treg-hook.jpg) | "This GitHub repo lets Claude doomscroll for you." Header: "Treg (OpenRouter for Tools)." |
| [00:09](screenshots/09-jason-zhou.jpg) | Jason Zhou (@jasonzhou1993) on X: "Introducing @treg_ai /doomscroll skill." "My agent watched 272 GTA-6 tips & easter eggs for $0.02." Link: `treg.to/doomscroll`. |
| [00:27](screenshots/27-install.jpg) | `npx skills add superdesigndev/treg --skill doomscroll`. The pointer covers the middle of `doomscroll`. npm asks to install `skills@1.10.1`. |
| [00:53](screenshots/53-session-cost.jpg) | Claude usage for the session: "Cost $3.96." Footer model: Opus 5.5. The panel attributes the session limit to the doomscroll skill. |
| [01:02](screenshots/62-search-tally.jpg) | Agent writeup: "Wild AI-tool claims on TikTok, last 7 days · 89 videos from TikTok only, 14 searches · $0.02, 0 API keys." |
| [01:27](screenshots/87-professor-glitch.jpg) | Professor Glitch TikTok. On-screen text: "$20,000 for it" and "an agency site? $20,000." |

## What the clip shows

Treg's page calls itself "OpenRouter for Tools." The published skill is [superdesigndev/treg](https://github.com/superdesigndev/treg), skill `doomscroll`, also listed at [skills.sh](https://www.skills.sh/superdesigndev/treg/doomscroll). The skill page's install line is `npx skills add https://github.com/superdesigndev/treg --skill doomscroll`. The repo's GitHub license field was unset when checked on December 20, 2026 (`NOASSERTION`). Star count then was about 11.2K. Product page: [treg.to/doomscroll](https://treg.to/doomscroll).

He signs up, sees a **$1.00** balance, and says two cents per few hundred posts makes that enough to test. The getting-started page also shows a team API key. The key is not copied here, and that frame is not in `screenshots/`.

His test prompt is the job he says he already does by hand for this series: find trending TikToks from the last week where someone makes a wild claim about an AI skill or tool. The agent widens a one-day window to seven days because a day only returned 15 videos. The on-screen tally is 14 searches, 89 TikToks, **$0.02** on Treg. He says it picked six. The same session's Claude usage panel reads **$3.96**.

The run is not clean. The transcript on screen includes a failed step ("Save merge script, self-test, count results per window") and a note that zsh would not word-split variables, then the agent continues. He still calls the result fact.

He watches the six. He calls out three claims without treating them as verified:

- "$3,000 with Claude in 30 days"
- editing 129 videos with Claude in a month
- a website someone says they can charge $20,000 for, which is the Professor Glitch clip

The agent's own note, readable at 1:02, says each item is the creator's claim, checked from captions and comments, not from watching the video. Tunde then says four of the six were okay, two were good enough that he would make a video, and the simple prompt did well enough for "100% fact."

## What that verdict means

Fact, in this clip, means the skill returned TikToks he would cover. It does not mean the $3,000, the 129 videos, or the $20,000 site are real. The product's own pitch covers X, TikTok, YouTube, Reddit, Hacker News, and Product Hunt. This run searched TikTok only.

The cost split is the part worth keeping. The data calls were about two cents. The model session that planned the searches, read the rows, and wrote the ranking was $3.96. A "two cents to read 272 posts" demo and a "find me videos I can react to" session are different bills.

The format match to the earlier Fact-or-Hype notes is the hook, the source on screen, the install, the cost card, and a binary verdict. This one adds a useful limit: say which bill you are quoting, and say that "fact" here is "it found candidates," not "the candidates are true."
