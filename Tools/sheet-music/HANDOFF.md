# Sheet music handoff

Branch `feat/sheet-music-pdf`. Stock LilyPond 2.26.0 is the standard local
engraver. Use [SETUP.md](SETUP.md) to build from the local checkout or
select a binary already on disk. [README.md](README.md) covers the score
workflow and the optional Rust spacing experiment.

- On Linux, the official extracted 2.26.0 release produced PDF and PNG from
  the synthetic five-finger study. Run the same smoke test after setup.
  Stock source compilation and macOS setup still need end-to-end verification.
- The optional Rust launcher invokes a local engraver. The separately
  buildable spacing crate matched the original C++ in a Linux comparison.
  The full patched build was blocked by missing Guile and Boehm GC
  development packages.
- Review the PDF or LilyPond's PNG output. The OCR pipeline's PDFium renderer
  can rasterize the exact PDF. Scan-to-score recognition is separate work.

Keep generated scores, page images, scans, and personal paths out of Git.
Do not push without the user's request.
