# The 21 tells

List from [@charles.unemployed](https://www.tiktok.com/@charles.unemployed/video/7724747865041554694),
December 29, 2026. It is one designer's list, built partly from comments on earlier videos. The
creator's own caveat: "a lot of these existed before AI, the problem is AI throws all of them onto one page."

| # | Tell | Rule id | What the script sees |
| --- | --- | --- | --- |
| 1 | Cream backgrounds | `cream-background` | Warm near-white hex used as a background or a surface variable |
| 2 | Emojis as icons | `emoji-icon` | Emoji in visible text |
| 3 | Em dashes everywhere | `em-dash` | Em dashes in visible text |
| 4 | Three icon cards in a row | by eye | |
| 5 | The word "quiet" | `quiet` | quiet, quietly, quieter |
| 6 | Pulsing green dots | `pulsing-dot` | `animate-pulse`, `animate-ping`, pulse keyframes. Loading skeletons also match |
| 7 | "No clutter and no noise" | `no-x-no-y` | "no X, no Y" |
| 8 | Purple gradients | `purple-gradient` | Gradient with a violet or indigo stop |
| 9 | Made-up stats | `unsourced-stat` | 98%, <5s, 10x, 12,000+. The script cannot tell real from invented; you must |
| 10 | Endless bento box grids | `bento-grid` | The word "bento" in class names; otherwise by eye |
| 11 | Two-word sentences | `two-word-sentences` | "Your agent. Our plumbing." |
| 12 | Frosted glass on everything | `frosted-glass` | `backdrop-filter` blur |
| 13 | Reviews with no last name | `review-no-surname` | "Maya K." alone in an element |
| 14 | Numbered sections | `numbered-sections` | Two or more 01, 02 or i., ii. labels |
| 15 | One italic word in the headline | `italic-headline-word` | A single `em`, `i` or italic span in h1 or h2 |
| 16 | Sparkle icons | `sparkle-icon` | Sparkle glyphs or a `Sparkles` component |
| 17 | Fake dashboards up top | by eye | |
| 18 | Logos of fake companies | `placeholder-company` | Acme, Globex, Initech and similar |
| 19 | Dreamy AI photos | by eye | |
| 20 | Diagrams with glowing lines | `glowing-lines` | SVG Gaussian blur; otherwise by eye |
| 21 | Anything procedurally generated | `procedural-art` | `canvas` or SVG turbulence. Allow it for real charts, games and tools |

Craft rules, from the [vocabulary video](https://www.tiktok.com/@charles.unemployed/video/7725524051262704916):
`open-graph`, `layout-shift`, `hidpi-image`, `affordance`, `semantic-token`. They are reported but
do not affect the exit code. An image sized only in CSS can still be reported as a layout shift.
