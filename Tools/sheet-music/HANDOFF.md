# Sheet music handoff

Continue this work from the local branch `feat/sheet-music-pdf`. Read this file,
then [`AGENTS.md`](AGENTS.md) and [`README.md`](README.md).

## Goal

Make it possible for an AI agent to author piano sheet music and produce a
printable PDF. The first target look is ordinary piano method pages: grand
staff, fingerings, tempo, dynamics, titles, and short instructional text.

A scanned public-domain piano method PDF was used only as a visual reference
for that look. The scan itself is outside this repository. Do not copy its
pages, exercises, or layout files into Git.

## Decision

Use **GNU LilyPond** as the engraver.

- Source of truth: a `.ly` text file
- Output: PDF, optionally MIDI and page PNGs
- Why: plain text, Git-friendly, headless, publication-quality piano engraving

Other tools are optional:

| Tool | Use only if needed |
|---|---|
| MuseScore Studio 4 | GUI editing, or MusicXML to PDF |
| music21 | Python generation of LilyPond or MusicXML |
| Abjad | Python composition API over LilyPond |
| Verovio | Fast MusicXML/MEI preview as SVG |
| Audiveris | Scan or photo to MusicXML. Separate from authoring. |

Do not draw staves with a graphics library. Do not treat a scanned PDF as
editable notation.

## What is already done

On branch `feat/sheet-music-pdf`:

- [`README.md`](README.md): install notes and the engrave loop
- [`AGENTS.md`](AGENTS.md): agent runbook
- [`examples/five-finger-study.ly`](examples/five-finger-study.ly): original
  four-bar piano study with grand staff, fingerings, tempo, and `mf`
- [`scripts/engrave.sh`](scripts/engrave.sh): compile helper
- [`.gitignore`](.gitignore): keeps generated PDF/MIDI/PNG out of Git

Verified on 2026-12-26 with the official LilyPond **2.26.0** Linux tarball,
extracted temporarily and not installed on `PATH`:

```sh
LILYPOND=/path/to/lilypond-2.26.0/bin/lilypond \
  scripts/engrave.sh examples/five-finger-study.ly --out /tmp/sheet-music --png
```

That produced a one-page A4 PDF. LilyPond reported success. A later visual
check of the page PNG showed treble and bass staves, finger numbers, barlines,
tempo mark, and the `mf` dynamic.

## What is not done

- LilyPond is **not** installed on `PATH` on the current machine.
- Ubuntu 22.04 `apt` still offers LilyPond **2.22.1**. Prefer the official
  2.26.0 tarball from the README.
- MuseScore, music21, Abjad, Verovio, and Audiveris are not installed.
- No real requested piano piece has been written yet. The example is synthetic.
- The scan-to-notation path has not been started.
- This branch has not been pushed.

## Next steps

1. Install LilyPond 2.26.0 and confirm `lilypond --version`.
2. Re-engrave `examples/five-finger-study.ly` and inspect the PDF or PNG.
3. If asked to write a piece, add a new `.ly` file under `examples/` or a
   working directory outside Git, then engrave and visually check it.
4. Keep generated PDFs, MIDI, scans, and page renders out of Git.
5. Commit on this feature branch. Do not push unless asked. Do not commit to
   `master`.

## Constraints

This repository is public. Follow the root [`PRIVACY.md`](../../PRIVACY.md):

- no personal filesystem paths
- no scanned books or copied scores
- no generated PDFs unless they go through the reviewed-binary process

Authoring and optical music recognition are separate jobs. If the request is
"write this piano music", stay on the LilyPond path. If the request is
"digitize this scan", that is Audiveris or another OMR tool, then a notation
editor.

## Suggested prompt for the next agent

```text
Continue the sheet-music work in claw-work on branch feat/sheet-music-pdf.
Read Tools/sheet-music/HANDOFF.md, AGENTS.md, and README.md first.
Install LilyPond 2.26.0 if it is missing, re-engrave the example, then wait
for the next piano-score request. Do not commit PDFs or personal paths.
Do not push unless asked.
```
