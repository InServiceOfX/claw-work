# AGENTS.md — Tools/sheet-music

Read [HANDOFF.md](HANDOFF.md) and [README.md](README.md).

Author piano and other staff notation as LilyPond text. Compile via the Rust
launcher and a local LilyPond build. Prefer a build from tag `v2.26.0` with the
Rust spacing patch, or use a locally extracted 2.26.0 reference build while
source-build prerequisites are pending. Keep the upstream clone separate.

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
