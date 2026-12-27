# AGENTS.md — Tools/sheet-music

Read [SETUP.md](SETUP.md) and [README.md](README.md). See [HANDOFF.md](HANDOFF.md)
for verification history.

Author piano and other staff notation as LilyPond text. Use stock LilyPond
2.26.0, whether built locally from source or extracted from the official
package. Run it directly or use the Rust launcher. Keep the upstream clone
separate from this repo.

1. Write or edit a `.ly` file. Start from
   [examples/five-finger-study.ly](examples/five-finger-study.ly) for piano.
   Use bar checks and specify fingerings, dynamics, and articulation as needed.
2. Run `scripts/engrave.sh FILE.ly --out DIR` with the output outside Git.
   Add `--png` for direct page previews.
3. Review the PDF or preview page images for clefs, pitches, barlines,
   fingerings, accidentals, and collisions.
4. Commit source only. Keep PDFs, MIDI, scans, and page renders out of Git.

Follow the root [AGENTS.md](../../AGENTS.md), [BOTS.md](../../BOTS.md), and
[PRIVACY.md](../../PRIVACY.md). Include attribution and licensing when adapting
upstream code. Use only original, authorized user-provided, or eligible
public-domain scores.
