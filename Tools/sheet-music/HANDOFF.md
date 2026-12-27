# Sheet music handoff

Branch `feat/sheet-music-pdf`. The initial workflow used a temporary LilyPond
2.26.0 release to engrave the synthetic five-finger study. The current direction
is a Linux/macOS Rust port, with the local 2.26.0 LilyPond source as reference.
[README.md](README.md) records the source build, current feature coverage, and
engraving commands.

- The Rust launcher takes editable `.ly` text and invokes a local engraver.
- [engine-spacing/](engine-spacing/) ports the spring length and blocking force
  used by LilyPond's spacing engine. The patch links that implementation into
  the upstream build. More of the engraver can migrate behind the existing score
  workflow as components are verified.
- Linux reference PDF and PNG rendering can use a locally extracted 2.26.0
  release. A complete local build of the patched source needs the upstream
  development prerequisites. Verify that build against stock rendering, then
  test on macOS.
- Use the PDF or LilyPond's PNG output for page review. The OCR pipeline's
  PDFium renderer can rasterize the PDF directly. Scan-to-score recognition is
  separate work.

Keep generated scores, page images, scans, and personal paths out of Git.
Do not push without the user's request.
