---
name: book-ocr
description: Parse a math, physics or engineering book (PDF or DjVu) into reconciled Markdown + LaTeX on a local NVIDIA GPU with Marker and Nougat, then resolve the equation conflicts by looking at the page. Use when the user says "parse this book", "OCR this book", "run nougat on", "get the LaTeX out of this PDF", gives a textbook PDF/DjVu path, or asks to continue or resolve an earlier book run.
---

# book-ocr: Marker + Nougat → reconcile → resolve

The tools are in a claw-work checkout (`InServiceOfX/claw-work`) at `Tools/ocr-compare/`.
`Tools/ocr-compare/AGENTS.md` is the reference for the path below, and
`Tools/ocr-compare/bookreview/README.md` covers the heavy path. Read only the parts a step
needs. Set these once per session:

```bash
OC=<claw-work checkout>/Tools/ocr-compare      # the installed copy names the checkout at the end
. "$OC/scripts/_paths.sh"                      # loads ~/.config/ocr-compare/env.sh
VR="$OCR_VENV_DIR/venv-resolve/bin/python"
ocr_print_config                               # storage, GPU, config file loaded?
```

The machine facts are in `~/.config/ocr-compare/env.sh`, outside Git: storage disk, the
`CUDA_VISIBLE_DEVICES` GPU, `OCR_REQUIRE_MOUNT`, the Docker GPU index and the VLM weights.
If the file is missing, copy `$OC/scripts/env.sh.example` and ask the user for what you
cannot detect. On multi-GPU machines, CUDA order and `nvidia-smi` order can differ, so
trust the config. If the venvs are missing, run `$OC/scripts/setup_envs.sh` (about 15 GB
of downloads; confirm with the user first). Run one GPU job at a time.

## 1. Pick the path (1 minute, no GPU)

```bash
pdfinfo BOOK.pdf | grep Pages; pdffonts -l 30 BOOK.pdf | head -20; pdftotext -f 30 -l 31 BOOK.pdf - | head -40
```

- **Light path (this skill)**: equations carry globally unique printed tags such as `(1.24)`,
  `2.1.2` or `(4.7a)`. Best on LaTeX-typeset books (CM/AMS fonts in `pdffonts`), where Nougat
  is strong. Scans also work: Marker becomes the only text source and Nougat the cross-check.
- **Tags reset per section** (e.g. `(1), (2)` in every section), or the math is mostly inline:
  reconcile finds nothing. Run the light path anyway, ship the Marker backbone, and say so in
  STATUS.md.
- **Heavy path** (`$OC/bookreview/README.md`): scanned or engineering-typeset books where every
  table and display must be verified against the page and recorded with image hashes. It needs
  a local VLM container and a per-book work dir. Use it only if the user asks for that level.
- **DjVu**: `start_book.sh` converts it with `ddjvu`. If `ddjvu` is missing, ask the user to
  install it (`sudo apt install djvulibre-bin`).
- **Encrypted (AES) PDF**: Nougat dies with `cryptography>=3.1 is required`. Fix with
  `source $OCR_VENV_DIR/venv-nougat/bin/activate && uv pip install cryptography`.

Before starting, check whether `<slug>/` already exists next to the PDF. If so, read its
STATUS.md and continue from there, and never rerun finished GPU passes.

## 2. Start the OCR run (background, GPU)

```bash
bash "$OC/scripts/start_book.sh" "/full/path/to/Book.pdf" Author-ShortTitle-Year
```

The script refuses when `OCR_REQUIRE_MOUNT` is not mounted (stop and tell the user) or when
another Marker/Nougat job is running. It writes `<dir of PDF>/<slug>/run_ocr.sh`, which finds the
PDF by sha256 so filenames with brackets or U+2019 never need quoting, plus a STATUS.md stub.
Then it starts Marker (chunked) → Nougat → `combine.py` under nohup.
Re-run one engine with `bash <slug>/run_ocr.sh --only nougat`.

Watch with `tail -c 600 <slug>/ocr-compare/console.log` and `nvidia-smi`. Do not poll in a
tight loop: wait on the `run_ocr_large.sh` PID with a background waiter that the harness
reports back. On a 12 GB card, born-digital pages take about 3 min per 32-page Marker chunk,
and Nougat runs at about 30 pages/min.

The run is done when the log shows `==> Reconciling (combine.py)`, and
`ocr-compare/reconciled/{merged.md,equations.json,reconciliation_report.md}` exist.
Read `reconciliation_report.md`: agree / conflict / marker_only / nougat_only. Massive
`(N)×k` repetition with agree≈0 means the tags reset per section (see §1).

## 3. Resolve (no GPU; you are the judge)

```bash
cd <slug>/ocr-compare/reconciled
python3 "$OC/scripts/triage_conflicts.py" equations.json .         # auto_verdicts.json + vision_todo.json
"$VR" "$OC/resolve.py" --pdf "$PDF" --eqs equations.json --merged merged.md --outdir . \
    --manifest --only-tags vision_todo.json                         # pages/*.png strips + manifest.json
"$VR" "$OC/scripts/build_sheets.py" . 6                             # sheets/sheet_NNN.png + sheets_meta/
```

`$PDF` is the path `run_ocr.sh` prints on its first line (`PDF: …`).

For each `sheets/sheet_NNN.png`: view the PNG (**one sheet per image read**; multi-image reads
near 2000 px are rejected) and its `sheets_meta/sheet_NNN.json` (tag, page, nougat, marker).
Compare both candidates with the printed equation, then write `batches/sheet_NNN.json` **from
Python with `json.dump`**, not a heredoc, because `\,` is an invalid JSON escape:

```json
[{"tag": "1.24", "verdict": "marker", "reasoning": "nougat drops the 1/2 exponent"},
 {"tag": "2.3", "verdict": "custom", "latex": "... \\tag{2.3}", "reasoning": "both miss the bar"}]
```

The verdict is `marker`, `nougat`, `both_correct` or `custom` (give `latex`). Record it with
`python3 "$OC/scripts/record_verdicts.py" . batches/sheet_NNN.json`. A judge that cannot view
images cannot do this step. For a big book, offer to judge only the chapters the user needs.
Leftover conflicts stay as inline `⚠ CONFLICT`. Report that as partial; do not call it done.

Apply the union. Later files win per tag, and the union is written to `combined_verdicts.json`:

```bash
"$VR" "$OC/resolve.py" --eqs equations.json --merged merged.md --outdir . --apply auto_verdicts.json verdicts.json
grep -c "⚠ CONFLICT" resolved.md     # must be 0 for a complete pass: check the artifact, not file counts
```

What to look for, from earlier books:
- Marker drops Feynman slashes, overdots, trailing lines of multi-line displays and ± sum
  bounds; reads I→l, Q→O, ρ→0.
- Nougat truncates multi-line displays to one row, garbles ε exponents, reads ν↔v and l↔I↔1 on
  non-LaTeX fonts, and shows repetition loops.
- Both misread χ→γ and roman subscripts.
- When Marker keeps only the last line of a labeled group, Nougat usually has every part.

## 4. Finish

- Fill in `<slug>/STATUS.md`: reconciliation counts, the verdict tally from `resolutions.md`,
  systematic engine failures in this book, usable artifacts, and the caveat that prose is not
  hand-proofread.
- The deliverable is `ocr-compare/reconciled/resolved.md`. The machine-readable record is
  `equations_resolved.json`; every conflict tag carries its `resolution`.
- Keep book PDFs, renders and OCR output out of every Git repository: claw-work is public.
