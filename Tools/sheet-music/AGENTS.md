# AGENTS.md — Tools/sheet-music

Read [`HANDOFF.md`](HANDOFF.md) first. It records the 2026-12-26 decision,
what was verified, and the next steps.

## Scope

Write staff notation as LilyPond `.ly` files and engrave PDF with a local
`lilypond` binary. Piano scores are the default case.

This is authoring. Transcribing a scanned score is a different job (optical
music recognition) and is out of scope here.

## If asked to write piano sheet music

1. Confirm `lilypond --version`. Prefer 2.26.0. If it is missing, stop and
   report the install steps in [`README.md`](README.md). Do not invent a PDF
   by drawing staves with a graphics library.
2. Write a `.ly` file. Start from
   [`examples/five-finger-study.ly`](examples/five-finger-study.ly):
   `\version`, `\header`, upper and lower voices, `\new PianoStaff`.
3. Engrave with `scripts/engrave.sh FILE.ly --out DIR`. Put `DIR` outside Git.
4. Read the PDF or page PNGs. Check that both staves, barlines, fingerings,
   and accidentals match the intended music. LilyPond can succeed and still
   produce a musically wrong page.
5. Commit only source, scripts, and docs. Never commit PDFs, MIDI, scans, or
   page renders. Never commit a copyrighted score or a personal filesystem path.

## Conventions

- One piece per `.ly` file unless the request is a book of short exercises.
- Keep `\version` aligned with the installed LilyPond.
- Use `|` bar checks so a duration error fails at the right bar.
- Fingerings are `-1` through `-5` after the note.
- Generated output belongs in `--out`, not beside tracked sources, unless the
  human asked for a local preview in the working tree.

## Git

Follow the repository root [`AGENTS.md`](../../AGENTS.md), [`BOTS.md`](../../BOTS.md),
and [`PRIVACY.md`](../../PRIVACY.md).
