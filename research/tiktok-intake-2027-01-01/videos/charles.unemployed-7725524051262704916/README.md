# Ten UI/UX words to use with Claude

[Original TikTok](https://www.tiktok.com/@charles.unemployed/video/7725524051262704916) · Charles Liu (@charles.unemployed) · posted December 31, 2026 (UTC) · 68 seconds plus a TikTok end card · 576 × 1024

Post caption:

> "make it pop" has never once worked 😭 Claude knows what all ten of these are, so just use the actual word IB: Marina Budarina, Zsolt Kacso, Konrad Reczko, Janum Trivedi, Lauren Tan, xQc, Sean Galt and Emil Kowalski #uiuxdesign #claudedesigntips #promptingtips #designvocabulary #appdesign

Public counts when fetched on January 1, 2027: about 47.5K views, 4,495 likes, 12 comments, 687 shares, 5,244 saves. More saves than likes.

Media, not in git: `Data/Public/tiktoks/charles.unemployed-7725524051262704916/charles-unemployed-10-uiux-words-for-claude-7725524051262704916.mp4`

SHA-256 `3ddc55daad13f2045c09e32f749ad41ad9615c0167ccb64addf762dca84b1b64`

- [Plain transcript](transcript.txt) and [timestamped SRT](transcript.srt). Local Whisper large-v3-turbo, with names corrected against the burned-in captions.

**Verdict: useful, implemented.** The table is part 2 of the [`design-check`](../../../../skills/design-check/SKILL.md) skill, and five of the ten are checked by its script.

| # | Word | What the clip says | On the card | Checked |
| --- | --- | --- | --- | --- |
| 1 | [Open Graph](screenshots/11-open-graph.jpg) | The picture and title shown when you text a link | `og:image`, `og:title`. "iMessage, Slack, WhatsApp and X all use it" | Right |
| 2 | [Gaze cueing](screenshots/17-gaze-cueing.jpg) | People look where the person in the photo looks, so aim it at your headline | "A face in a photo works like an arrow" | Sound rule of thumb |
| 3 | [HiDPI images](screenshots/23-hidpi.jpg) | iPhones have about twice the pixel density of a computer, so normal images look blurry | MacBook Air 224 and iPhone 460 pixels per inch; "2x and 3x sizes" | Incomplete. The ratio is right for those two, but a MacBook Air is itself a 2x screen, so 1x images look soft there too |
| 4 | [Microcopy](screenshots/27-microcopy.jpg) | The tiny text under a button, like "You won't be charged yet" | Airbnb's Reserve button | Right, if the text is true |
| 5 | [Optical center](screenshots/33-optical-center.jpg) | Centered in code is not always centered to the eye | "Move a play icon right by 1/6 of its width" | Right for a triangle: its centroid is 1/6 of the width from the middle of its box |
| 6 | [Affordance](screenshots/39-affordance.jpg) | How something shows you what it does | "Color and shape tell you it's a button" | Right |
| 7 | [Front-loading](screenshots/43-front-loading.jpg) | Start a notification with the important word, because the phone cuts off the rest | "Delivered: spicy miso ramen..." | Right |
| 8 | [BlurHash](screenshots/50-blurhash.jpg) | The blurry preview stored in about 30 characters | "This code loads first, so the blur is instant" | Right. It also needs a decoder, which the clip skips |
| 9 | [Layout shift](screenshots/56-layout-shift.jpg) | The page jumps when something loads late | "Reserve space for things that load late" | Right |
| 10 | [Semantic tokens](screenshots/67-semantic-tokens-full-list.jpg) | Define colors by job, not by hex | `primary` and `secondary` swap the whole theme | Right |

## Format notes

One numbered list stays on screen and fills in as he talks, beside a running timer. Each word gets one before-and-after card in the same place. The finished list at the end is the thing to save.
