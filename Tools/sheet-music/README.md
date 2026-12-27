# Sheet music PDF engraving

Author piano and other staff notation as text, then engrave a printable PDF.
This is for writing scores, not for photographing or scanning existing pages.

Continue from [`HANDOFF.md`](HANDOFF.md). Agents should also read
[`AGENTS.md`](AGENTS.md).

The engraver is [GNU LilyPond](https://lilypond.org/). An agent writes a `.ly`
source file; LilyPond produces the PDF. The source stays in Git. Generated PDFs,
MIDI, and page images stay outside the repository.

## What to install

Minimum for piano PDF output:

| Tool | Why | Notes |
|---|---|---|
| **LilyPond 2.26.0** | Engraves `.ly` to PDF | Current stable, 21 April 2026. Prefer the [official generic Linux tarball](https://lilypond.org/download.html). Ubuntu 22.04 `apt` still ships 2.22.1. |
| `pdftoppm` (Poppler) | Optional page PNG for visual check | Useful so an agent can look at the engraved page. |

Not required for the first piano scores:

| Tool | Role |
|---|---|
| [MuseScore Studio 4](https://musescore.org/) | GUI editor and MusicXML/PDF converter (`mscore -o score.pdf score.musicxml`). Ubuntu 22.04 `apt` only has MuseScore 2 and 3. |
| [music21](https://github.com/cuthbertLab/music21) | Python toolkit that can emit LilyPond or MusicXML. Current 10.5.x needs Python 3.11+. |
| [Abjad](https://github.com/Abjad/abjad) | Python API over LilyPond. Current Abjad wants Python 3.14+ and LilyPond 2.26+. |
| [Verovio](https://github.com/rism-digital/verovio) | Fast MusicXML/MEI to SVG. Print-quality piano PDFs are LilyPond's job. |
| [Audiveris](https://github.com/Audiveris/audiveris) | Optical music recognition: scan to MusicXML. Separate from authoring. |

LilyPond is the piece that has to be present. A coding agent can write LilyPond
directly; Python helpers are optional.

## Install LilyPond 2.26.0 (Linux x86_64)

```sh
curl -fLO https://gitlab.com/lilypond/lilypond/-/releases/v2.26.0/downloads/lilypond-2.26.0-linux-x86_64.tar.gz
tar -xzf lilypond-2.26.0-linux-x86_64.tar.gz
# Put lilypond-2.26.0/bin on PATH, or set LILYPOND to that lilypond binary.
./lilypond-2.26.0/bin/lilypond --version
```

A system package is fine when it is already 2.24 or newer. After install,
`lilypond --version` should print the version the `.ly` files declare.

## Engrave

From this directory, with `lilypond` on `PATH`:

```sh
scripts/engrave.sh examples/five-finger-study.ly
```

That writes `five-finger-study.pdf` next to the source by default. To keep
generated files out of Git:

```sh
scripts/engrave.sh examples/five-finger-study.ly --out /tmp/sheet-music
```

`--png` also writes page images when `pdftoppm` is installed.

Direct LilyPond:

```sh
lilypond -o /tmp/sheet-music/five-finger-study examples/five-finger-study.ly
```

## Agent loop

1. Write or edit a `.ly` file. Piano music uses `\new PianoStaff` with an upper
   and a lower staff. See [`examples/five-finger-study.ly`](examples/five-finger-study.ly)
   and the [LilyPond piano template](https://lilypond.org/doc/v2.26/Documentation/learning/solo-piano).
2. Run `scripts/engrave.sh`. Fix any LilyPond error; the log names the line.
3. Open the PDF, or a PNG of each page, and check clefs, bars, fingerings,
   accidentals, and collisions.
4. Commit the `.ly` source. Do not commit the PDF.

[`AGENTS.md`](AGENTS.md) is the short runbook for agents.

## Related projects

- LilyPond: https://github.com/lilypond/lilypond
- MuseScore: https://github.com/musescore/MuseScore
- music21: https://github.com/cuthbertLab/music21
- Abjad: https://github.com/Abjad/abjad
- Verovio: https://github.com/rism-digital/verovio
- Audiveris (scan to MusicXML): https://github.com/Audiveris/audiveris
- Optional MCP wrapper around a WebAssembly LilyPond: https://github.com/wspringer/lilypond-mcp

A native `lilypond` binary is enough for this repository's workflow.
