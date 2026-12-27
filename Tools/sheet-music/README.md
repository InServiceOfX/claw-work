# Sheet music

Author a score as plain-text LilyPond `.ly`, then engrave a print-ready PDF.
The Rust CLI runs on Linux and macOS. LilyPond 2.26.0 supplies the current
engraving engine. The first native port moves the spacing spring calculations
into Rust and links them into a local build of LilyPond.

## Engrave a score

From this directory, point the CLI at a LilyPond build already on disk:

```sh
LILYPOND=/path/to/lilypond/out/bin/lilypond \
  scripts/engrave.sh examples/five-finger-study.ly --out /tmp/sheet-music --png
```

The launcher uses Cargo and also accepts a locally extracted release binary.
If `LILYPOND` is unset, it looks for `lilypond` on `PATH`. Open the PDF for
print review. `--png` asks LilyPond's Cairo backend for PDF and page PNGs in
the same run. A fresh output directory is convenient when comparing revisions
with different page counts. Generated scores and previews belong outside Git.

To inspect the exact PDF as pixels, reuse the `pypdfium2` renderer already in
the OCR pipeline's Marker environment. The renderer works without running
Marker, Nougat, a GPU job, or Poppler. Marker and Nougat cover prose and math.
Recognizing pitches, durations, voices, and other notation in a scan would
require optical music recognition and a separate verification workflow.

## Build the Rust spacing port from a local checkout

The patch targets LilyPond tag `v2.26.0` (commit
`3596756be0fac1f81066a99d2054329212172b2d`). It sends the force limit and
length calculations for a pair of engraving columns through a C ABI to the
Rust library. The library is GPL-3.0-or-later and carries the upstream notice
and license in [engine-spacing/](engine-spacing/). The command-line launcher
is MIT licensed.

Once the [upstream build prerequisites](https://lilypond.org/doc/v2.26/Documentation/contributor/compiling)
are available, build in a disposable source tree. Use GNU make (`make` below,
often `gmake` on macOS). Use build paths without spaces for the upstream
makefiles.

```sh
sheet_music_dir="$PWD"
lilypond_checkout=/path/to/local/lilypond-checkout
lilypond_source="$(mktemp -d /tmp/claw-lilypond.XXXXXXXX)"

cargo build --release --manifest-path "$sheet_music_dir/engine-spacing/Cargo.toml" \
  --target-dir "$lilypond_source/rust"
git -C "$lilypond_checkout" archive v2.26.0 | tar -x -C "$lilypond_source"
(
  cd "$lilypond_source"
  patch -p1 < "$sheet_music_dir/patches/lilypond-2.26.0-rust-spacing.patch"
  mkdir build
  cd build
  ../autogen.sh
  make -j4 RUST_SPACING_LIB="$lilypond_source/rust/release/libclaw_sheet_spacing.a"
)
LILYPOND="$lilypond_source/build/out/bin/lilypond" \
  scripts/engrave.sh examples/five-finger-study.ly --out /tmp/sheet-music
```

The original clone stays available for upstream updates and comparisons.
The built executable includes native spacing and needs its adjacent build-tree
data. Test the Rust crate independently with
`cargo test --manifest-path engine-spacing/Cargo.toml`.

## Features and port status

| Feature area | Current workflow | Engine status |
| --- | --- | --- |
| Classical engraving and automatic layout | Engrave with LilyPond defaults for musical spacing, collision handling, beams, slurs, and system/page breaks | Spring force and length are ported. The rest of layout is upstream. |
| Text, versioning, editing, accessibility | Keep the full score and overrides in editable `.ly` files. Use a preferred editor or screen reader. | The upstream parser reads LilyPond syntax. |
| Reusable styles and custom functions | Use includes, text stylesheets, and Scheme extensions in the score | Upstream Scheme and engraver callbacks |
| Programmatic use | Call the Rust CLI for PDF and optional PNG. Use upstream tools directly for other formats and score processing. | Native Rust launcher |
| Music mixed with text | Use upstream `lilypond-book` for LaTeX, HTML, or other supported document formats | Upstream companion tool |
| Local platform scope | Linux and macOS | Linux reference engraving and spacing tests verified. A full patched build and macOS runtime are pending. |

The stock 2.26.0 engine retains the features on the
[LilyPond feature page](https://lilypond.org/features.html). A standalone Rust
engine still needs a parser and extension model, event processing, glyphs and
stencils, full layout and pagination, and output backends. Use upstream
regressions and visual comparisons when moving those components. Guile
development files and Boehm GC were missing when configuring the patched
engine locally. The Rust library itself builds without external crates. On Linux, a C++ probe
linked against the Rust implementation matched the original implementation
across 5,000 spring configurations.

LilyPond score files can execute Scheme. Run local source you trust, including
any files it includes.
