# ASD-STE100 as an AI writing instruction

[Original TikTok](https://www.tiktok.com/@softgirlnocode/video/7724854510987873544) · Softgirlnocode (@softgirlnocode) · posted December 29, 2026 (UTC) · 44.23 seconds · 576 × 1024 · original sound

Post caption:

> One thing I love about ASD-STE100 is that it actually has its own set of writing rules and dictionary. I find this especially useful when asking AI to write SOPs, create onboarding guides or explain something unfamiliar to me. Try adding this to your AI custom instructions 👇 “Follow ASD-STE100 Simplified Technical English principles when writing instructions, explanations and documentation.”

Public counts when fetched on December 30, 2026: about 74K views, 6,212 likes, 69 comments, 761 shares, 6,271 saves. Saves are slightly higher than likes.

Media, not in git: `Data/Public/tiktoks/softgirlnocode-7724854510987873544/softgirlnocode-asd-ste100-simplified-technical-english-ai-instructions-7724854510987873544.mp4`

SHA-256 `b7c71f8307c8c03a86b165180b17b4ead59de692e52519f994fe20e972f25076`

- [Plain transcript](transcript.txt) and [timestamped SRT](transcript.srt). Local Whisper large-v3-turbo, corrected against the burned-in captions. Whisper heard "menu" for "manual" and "was in English" for "was not English."

| Time | What is on screen |
| --- | --- |
| [00:00](screenshots/00-hook.jpg) | Text hook, held for about six seconds: "I could kiss whoever taught me this AI trick." |
| [00:05](screenshots/05-asd-ste100.jpg) | "ASD-STE100," typed on letter by letter. |
| [00:08](screenshots/08-simplified-technical-english.jpg) | "SIMPLIFIED TECHNICAL ENGLISH." |
| [00:11](screenshots/11-aircraft-manual.jpg) | Cutaway drawing of a jet engine, for "aircraft maintenance manual." More aircraft drawings follow until 00:20. |
| [00:24](screenshots/24-non-ste-vs-ste.jpg) | Two-row card. Non-STE: "Before acceptance of unit," STE: "Before **you accept** the unit," Source line: "Wikipedia / Dictionary excerpt." |
| [00:29](screenshots/29-one-inbox.jpg) | AI phrase 1: "One inbox, three decisions." |
| [00:31](screenshots/31-less-work.jpg) | AI phrase 2: "Less work, more control." |
| [00:32](screenshots/32-decide.jpg) | AI phrase 3: "Decide what comes to you." |
| [00:34](screenshots/34-before-full-page.jpg) | **Before**, full page, on screen for about 0.3 seconds: "What to expect from your Inbox Agent," AI Money Squad, Inbox Agent, lesson 1 of 4. |
| [00:36](screenshots/36-before-close.jpg) | **Before**, enlarged. |
| [00:41](screenshots/41-after-table.jpg) | **After**, with the new heading and table. |

## What the clip says

Ask AI to answer in ASD-STE100. The aviation industry made it so that technicians whose first language is not English could follow maintenance manuals. It prefers short, direct sentences, so it also removes phrases that sound like AI copy.

The usable part is the one-line instruction in the caption. It is not spoken in the video.

## The before and after

| | Before | After |
| --- | --- | --- |
| Text | "Start there. You'll see which messages need a decision and which replies you can review in Drafts." | "The agent also prepares replies to routine customer questions. **You review and send each reply.**" |
| Heading | "One inbox, three decisions" | "Inbox sorting examples" |
| Figure | Three cards (Set aside, Alert, Draft a reply) that lead to "One brief for you to review" | Table: Payment failed, "Flag for immediate review." Pickup hours, "Draft a reply from the approved FAQ." Refund request, "Refer to the owner." Payment receipt, "Count as routine mail." |

The heading is the clearest gain. The new one tells you what is below it. The two text blocks do not say the same thing, so this is not a sentence-by-sentence rewrite. The video does not show the prompt or the model.

## Checked against the standard

Checked against ASD-STE100 Issue 9 (January 2025). The standard is copyrighted and is not in this repo. Get it free from [asd-ste100.org](https://www.asd-ste100.org).

| Claim | Result |
| --- | --- |
| It started as a writing standard for aircraft maintenance manuals | Correct. The airlines asked for it in the late 1970s, and the first guide came out in 1986. The name ASD-STE100 dates from 2005. |
| It is for readers whose first language is not English | Correct. That is the reason the standard gives. |
| It has its own rules and dictionary | Correct. 53 rules in 9 sections, and a dictionary of approved and unapproved words. |
| "Before acceptance of unit" becomes "Before you accept the unit" | Correct. The dictionary does not approve "acceptance" and gives the verb "accept." |
| It removes typical AI writing patterns | Partly. No rule is about slogans. The rules on full sentences, active voice, and one meaning for each word make them hard to write. |
| Life "10 times better" | Opinion. |

**The "after" text is not STE.** The dictionary does not approve "routine" (use "usual") or "immediate" (use "immediately"), and it does not approve "review" as a noun. The "before" text also breaks the rules, with the contraction "You'll" and the verb "need." The caption asks for STE *principles*, and that is what the model gave: plainer text, not text that obeys the standard.

## How to use it

- For plain explanations, the caption's one line is enough to try.
- For text that must obey STE, give the model the rules and let it look words up in the dictionary. The name alone does not make it check each word.
- The limits that are easiest to check: 20 words in an instruction, 25 in a description, six sentences in a paragraph, one instruction in each sentence, no contractions, no semicolons.
- STE is for instructions and technical descriptions. It does not suit hooks or scripts. Its short sentences are not a reason to change the script rules in this repo.

## Format notes

A talking head with one idea. The text hook does not name the trick, the name arrives at about four seconds, and the example cards sit just above the captions. The prompt is only in the caption, which gives viewers a reason to open and save the post. That could explain the high save count, but the clip does not prove it.
