---
name: design-check
description: Check a web page or UI for generated-looking patterns ("AI slop") and missed craft before calling it done, with a runnable source checker, a vocabulary for precise design requests, and an A/B options loop for visual decisions. Use after building or restyling any page, landing site, dashboard or artifact, when the user says a design looks AI-made, generic, vibe-coded or "make it pop", or when they ask for design options to pick from. Complements the design-direction skills, which choose a look; this one checks the result.
---

# design-check

Three parts: name what you want, offer options, check the result. Nothing here picks a style.

## 1. Check the result

```bash
python3 <this skill's folder>/scripts/design_check.py path/to/page-or-folder
```

Standard library only, read-only, no network. Pass one page or site at a time, because the
verdict counts *different* tells. Exit 0 is within the limit, 1 is over it, 2 is bad input.

- **Density is the signal.** Each pattern is legitimate alone, and most existed before AI.
  A page that has many of them together looks generated. The default limit is 3 different
  tells. That number is our judgment, not a measured threshold; change it with `--max-tells`.
- **The brief wins.** If the brand is cream or purple, pass `--allow cream-background`.
  Say which rules you allowed and why.
- **Fix the cause.** Do not swap one tell for the next default. Replace an invented stat with
  a real one or delete it. Replace "No clutter, no noise" with what the product does.
- **Invented content is a defect at any count**: made-up stats, fake customers, fake logos,
  fake product screens. Remove it even when the check passes.
- It reads source, so it misses what only shows on screen. Render the page, look at it at
  phone and desktop widths, and answer each "Look at the rendered page for" line.

Other installed design skills recommend some of these patterns (cream palettes, eyebrow pills,
glass, one italic word in a headline). Follow the chosen skill, then use this check to stop
them from piling up on one page.

The 21 tells and where each is checked: [references/tells.md](references/tells.md).

## 2. Use the exact word

"Make it pop" gives a model nothing to act on. Translate a vague request into one of these,
and put the term in the instruction.

| If the complaint is | Say | Do |
| --- | --- | --- |
| A shared link looks bare | Open Graph | Set `og:title`, `og:image` (1200 x 630), `og:description`; use an absolute image URL |
| The photo pulls attention away | Gaze cueing | Have the person look toward the headline or button; move the text or pick another photo |
| Images look soft on phones | HiDPI images | Export 2x and 3x; use `srcset` and `sizes`; prefer SVG for marks |
| People hesitate at the button | Microcopy | Answer the worry beside it: "You won't be charged yet". It must be true |
| The icon looks off though it measures right | Optical center | Shift a play triangle about 1/6 of its width toward its point, then judge by eye |
| Nobody knows it is clickable | Affordance | Use a real `button` or `a`, with fill, shape, hover and focus states |
| The text gets cut off | Front-loading | Put the word that matters first: "Delivered: ramen", not "Good news, we wanted to..." |
| Photos pop in from nothing | BlurHash | Store a short string and paint a blur first. It needs a decoder; a dominant color is enough for a small static page |
| The page jumps while loading | Layout shift | Reserve space: `width` and `height`, or `aspect-ratio`; no late banners above content |
| A color change touches 40 files | Semantic tokens | Name colors by job (`--primary`, `--surface`), not by value (`--pink`) |

## 3. Offer options, then build

For a visual decision the user has not settled, do not build the whole thing on a guess.

1. Collect 3 to 6 references and say what you take from each. Weak references are the usual
   reason a result is generic.
2. Show two or three cheap variants of **one** decision side by side on a single page,
   labeled A, B, C, each with one line on the tradeoff. Use real content.
3. Ask at most three short questions that the pictures raise.
4. Take the answer in the user's words ("I like A, not sure about B"). Restate how you read
   it before you draw again.
5. Keep rejected options on the page, crossed out, so nobody proposes them again.
6. Build only after the pick, then run the check in part 1.

Skip this for a small fix, or when the user has already chosen.

## Sources

Parts 1 and 2 come from two @charles.unemployed videos and part 3 from a @scout_willis clip,
in claw-work `research/tiktok-intake-2027-01-01/`. Tests:
`python3 -m unittest discover -s skills/design-check/tests`.
