# 21 AI slop indicators in under 30 seconds

[Original TikTok](https://www.tiktok.com/@charles.unemployed/video/7724747865041554694) · Charles Liu (@charles.unemployed) · posted December 29, 2026 (UTC) · 28 seconds plus a TikTok end card · 576 × 1024

Post caption:

> Frosted glass, em dashes and bento grids were all suggestions from your comments on my last two slop videos 🫡 Yes a lot of these existed before AI, the problem is AI throws all of them onto one page IB: Ayush Soni and Alex Aperios #vibecoded #aitells #startupwebsite #generativedesign #antislop

Public counts when fetched on January 1, 2027: about 264.6K views, 25.3K likes, 137 comments, 1,166 shares, 9,040 saves.

Media, not in git: `Data/Public/tiktoks/charles.unemployed-7724747865041554694/charles-unemployed-21-ai-slop-indicators-7724747865041554694.mp4`

SHA-256 `07aa8d7e3b47c6caa754ce88bc5f857dd52cebde1f3f85a4de3299a31f5b9995`

- [Plain transcript](transcript.txt) and [timestamped SRT](transcript.srt). Local Whisper large-v3-turbo, with names corrected against the burned-in captions.

**Verdict: useful, implemented.** The list is now a runnable check in [`design-check`](../../../../skills/design-check/SKILL.md).

[The full list on screen](screenshots/27-full-list-of-21.jpg):

1. Cream backgrounds
2. Emojis as icons
3. Em dashes everywhere
4. Three icon cards in a row
5. The word quiet
6. Pulsing green dots
7. ["No clutter and no noise"](screenshots/07-no-clutter.jpg)
8. Purple gradients
9. Made-up stats
10. Endless bento box grids
11. Two-word sentences
12. Frosted glass on everything
13. [Reviews with no last name](screenshots/16-no-surname.jpg)
14. Numbered sections
15. [One italic word in the headline](screenshots/19-italic-word.jpg)
16. Sparkle icons
17. Fake dashboards up top
18. [Logos of fake companies](screenshots/22-fake-logos.jpg) (Acme Co, Globex, Umbrella, Initech)
19. Dreamy AI photos
20. Diagrams with glowing lines
21. Anything procedurally generated

## How we read it

The caption has the real rule: each item is normal alone, and the pile-up is the tell. So the script counts different tells and fails a page above a limit, and it does not ban any single one.

Items 9, 13, 17 and 18 are a different kind of problem. They are invented content, which is wrong at any count.

Design skills already in use recommend several of these, including cream palettes, glass and an italic headline word. That is why a check after the build adds something the style skills do not.

## Format notes

Commenters supplied some of the items, and the caption credits them. Asking "what did I miss?" gives the next video.
