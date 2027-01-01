# xQc is shown a visual way to work with an agent

[Original TikTok](https://www.tiktok.com/@scout_willis/video/7719636233646918926) · Scout (@scout_willis), a clip account · posted December 15, 2026 (UTC) · 58 seconds · 576 × 1024

Post caption:

> XQC MEETS THE RANK 1 AI PROMPTER #fyp #xqc #xqclips #ai #roblox

Public counts when fetched on January 1, 2027: about 359.8K views, 23.1K likes, 249 comments, 2,343 shares, 8,937 saves.

Media, not in git: `Data/Public/tiktoks/scout_willis-7719636233646918926/scout-willis-xqc-visual-canvas-prompting-7719636233646918926.mp4`

SHA-256 `2444d4bc02404eb9bd8a03c3ab0b1188019cf080944077e3be8906ad2dfbb865`

- [Plain transcript](transcript.txt) and [timestamped SRT](transcript.srt). Local Whisper large-v3-turbo, with names corrected against the burned-in captions.

**Verdict: the best prompting advice in this batch, implemented** as the options loop, part 3 of [`design-check`](../../../../skills/design-check/SKILL.md), and in [docs/prompting](../../../../docs/prompting/README.md).

A guest shows xQc a shared canvas used to design a game character. "Rank 1 AI prompter" is the clip account's headline. An X post by Thariq (@trq212) about iterating on a jump animation with Claude is on screen early on. The clip does not name the speaker, so neither do we.

## The method on screen

1. Start with references: sketches, photos of jars and chains, clouds, each with a note on what to take from it.
2. The model draws several options and labels them, with a short text on how each move plays.
3. The person answers on the canvas in plain words: ["hmm I like A and move, but not sure about B, how can we iterate there?"](screenshots/20-comment-on-option.jpg)
4. The model says how it read the comment, draws two new takes, and asks [three numbered questions](screenshots/41-questions-and-picks.jpg), such as "Cracks or spikes?"
5. [Rejected options stay, crossed out](screenshots/38-rejected-option.jpg). The model closes the thread: "Done: smash A and the spikes are in the atlas; the cracks and smash B are out."

The reason given: "When I ask it to build something, I'm pretty certain that it's going to make the thing that I want. It gives me options, I select, and it's all very visual."

xQc's own answer matters too. He says references are probably his biggest weakness.

## Also on screen

[xQc's coding session](screenshots/05-swarm-log.jpg), in a "Work with Codex" window, asks what feels wrong in the truck handling and how the wobble should feel, then runs three sub-agents and reports that it cannot add a fourth. One of his messages is "SWARM IT HARDER." The specific questions did more there than the slogan.

The audio is two people talking over each other, so some lines in the transcript are uncertain.
