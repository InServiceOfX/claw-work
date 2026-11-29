# OCR comparison / book review progress

## 2026-09-21 — remaining-book exhaustive review begun

Added `bookreview/scripts/publish_source_review.py` as an opt-in stage after
notation publication. Hash-bound, directly inspected page fixtures propagate to
the combined book and equation/figure catalogues. Table rechecks require agreement
between selected CSV cells, catalogue JSON and the page grid. Missing reviews,
changed evidence and inconsistent views fail before reading products change.
Prior core snapshots and model decisions remain available; partial coverage is
reported explicitly. Current scope supports unchanged selected-table cells;
future cell corrections need a tested table-override integration. Caption/problem
association corrections now replay into both table catalogues from a separate
preserved baseline; raw decisions and selected cells stay intact (24 regression tests).

Hill–Peterson's independent staging review has reached PDF page 76, including all
front matter/Chapters 1–2, 32 visual objects and eight rechecked grids. Findings include
missing contents entries, incorrect figure-arrow/topology descriptions, inline
subscript errors and raw tables left in the reading text. Printed defects remain
literal with source notes. Huzel–Huang remains complete; the other books and
delivery packages have not been changed by this partial review.

## 2026-09-20 — final publication integrity

The merged runbook (`0e838af`) exposed the same ordering defect previously repaired
in the task-local Williams pipeline: assembly hashes pages before the final
notation rewrite. Hill–Peterson had 50 stale entries despite unchanged, completed
reading products.

`bookreview/scripts/publish_notation.py` now records exact changed spans/records and
before/after hashes, preserves that evidence on no-op reruns, and hashes all final
reading views after normalization. Books without glyph rules still get final
hashes; unknown rules and incomplete publication fail before changes. The finisher
also runs this step after publishing. The existing Hill–Peterson glyph rules and
reading text are preserved. The runbook documents the integrity gate and keeps
Sutton's page publisher and Huzel–Huang's dual-scan pipeline distinct.

Validation: four stdlib regression tests pass (`python3 -B -m unittest discover -s
bookreview/tests -v`, from this directory). An isolated CPU replay reproduced all
767 historical pre-notation hashes and 1,059 existing Hill–Peterson products
byte-for-byte. The repaired ledger covers 1,052 final products; a second run
changes no publication/history bytes. The live corpus received only provenance,
configuration and integrity repairs, with backups and replay reports retained
outside Git. No OCR/model rerun or new transcription was needed.

Six-book audit: Sutton, Humble, Hill–Peterson, Williams and Turns meet their
recorded core review scopes, with explicit prose/figure and source-page gaps.
Huzel–Huang remains provisional; the subsequent source review below supersedes
the original 99-equation / 12-table review counts. Transfer archives and corpora
remain outside Git.


## 2026-09-20 — Huzel–Huang source verification

The corpus-local dual-scan review now records 711 saved equation transcriptions
(up from 99), all 56/56 catalogued tables source-read (up from 12), and 42 separate
candidate-identity dispositions. All remaining numbered candidates and the 250
remaining downloaded-Marker unnumbered groups were examined. Exact page overlays
handle mixed inline/display formulas and remove duplicated OCR continuations;
candidate dispositions are excluded from executable formula selections.

Four source-typography issues remain image-only, including the stress calculation
on printed p.96. There are still 831 unreviewed alternate OCR groups (368 downloaded
Nougat, 373 personal Nougat, 90 personal Marker). Do not treat these as 831 distinct
missing printed equations, or assume they are all duplicates. General prose,
inline math outside the recorded scope and figure semantics remain provisional;
six folios remain unobserved. The original PDFs and raw OCR are unchanged.

Use corpus `curated/source-review-2026-09-20/README.md`, `review-summary.json`,
and `remaining-alternate-ocr-groups.json` for evidence and continuation. Corpus
scripts retain the separate rebuild workflow; these changes do not migrate it to
the generalized single-PDF pipeline. Reading-copy validation found zero failed
saved replacements, zero broken links, and no structural LaTeX flags in rendered
catalogue formulas or the 729 reading displays. This does not certify mathematics.


## 2026-09-21 — Huzel–Huang full supplied-source review

The subsequent pass supersedes the partial-review scope above: all 433 observed
book pages, 426 figures and 56 numbered tables were directly compared to source
imagery, including prose, inline notation, reading order, captions, front matter,
lists and index. All 831 queued alternate groups are settled, giving 873 total
candidate dispositions alongside 711 equation transcriptions and four retained
source-expression issues. Sixteen unmapped empty regions have documented
counterparts; the blurred personal glyphs are not independently certified.

Corrected figure crops, multipart associations and source-read embedded data are
linked from the catalogue. Printed errors remain literal. The six unobserved
folios were rechecked at the original full-capture boundaries and remain gaps,
not certified blank pages. Five publisher catalogue observations and four extra
blurred observations are preserved with explicit scope limits. Thirty-six
duplicate downloaded renders remain byte-identical. Original PDFs and raw OCR
are retained unchanged. The corpus-local full-review ledger and scripts define
replay; this does not migrate the dual-scan corpus to the generic pipeline.

Final replay and delivery verification are recorded in the corpus and transfer
package reports outside Git. Only Huzel–Huang Parsed is revised; other archives
retain their verified bytes and historical embedded overview snapshots.
