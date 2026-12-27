# Set up LilyPond locally

Use stock LilyPond **2.26.0** for regular engraving. Start with an existing
local binary if you have one. For a source build, use your local checkout
and the steps below. The Rust launcher and spacing experiment are optional.

## Build prerequisites

On Ubuntu or Debian, install the build packages if they are missing. The
project's source still comes from the local checkout.

```sh
sudo apt-get update
sudo apt-get install git build-essential autoconf bison flex libfl-dev gettext \
  pkg-config python3 perl fontforge t1utils texinfo texlive-metapost \
  guile-3.0-dev libgc-dev libcairo2-dev libfontconfig1-dev libfreetype-dev \
  libglib2.0-dev libpango1.0-dev libpng-dev zlib1g-dev ghostscript fonts-urw-base35
```

On macOS with Homebrew, install the Xcode Command Line Tools with
`xcode-select --install` if `xcode-select -p` fails. Then install the source
build dependencies. Use the Homebrew environment for your machine's
architecture.

```sh
brew install autoconf
brew install --only-dependencies --build-from-source lilypond
export PATH="$(brew --prefix bison)/bin:$(brew --prefix gettext)/bin:$(brew --prefix texinfo)/bin:$PATH"
```

On other Linux distributions, use the corresponding development packages
from the [LilyPond 2.26 contributor guide](https://lilypond.org/doc/v2.26/Documentation/contributor/requirements).
The macOS dependency command follows the
[Homebrew LilyPond formula](https://formulae.brew.sh/formula/lilypond)
and [install options](https://docs.brew.sh/Manpage#install-options-formulacask-).

If you already have the dependencies, check the libraries before building.
Use GNU make 4.2 or newer (`make --version` on Linux, `gmake --version` on
macOS). Guile and Boehm GC need development metadata that `pkg-config` can
find.

```sh
pkg-config --modversion guile-3.0 bdw-gc cairo pangoft2 fontconfig freetype2
```

## Build from your existing checkout

Run these commands in Bash. Replace `lilypond_checkout` with the path to your
checkout. Use source and build directories outside `claw-work`, with paths
free of spaces for the upstream makefiles. For a new checkout, clone
`https://gitlab.com/lilypond/lilypond.git`. If an existing checkout is missing
the release tag, fetch it from upstream with
`git -C "$lilypond_checkout" fetch https://gitlab.com/lilypond/lilypond.git tag v2.26.0`.

```bash
lilypond_checkout=/path/to/local/lilypond-checkout
lilypond_build_parent="$HOME/.local/src"
lilypond_prefix="$HOME/.local/opt/lilypond-2.26.0"
lilypond_make=make          # Use gmake here on macOS.
mkdir -p "$lilypond_build_parent"
lilypond_source="$(mktemp -d "$lilypond_build_parent/lilypond-2.26.0.XXXXXXXX")"

(
  set -euo pipefail
  test "$(git -C "$lilypond_checkout" rev-parse 'v2.26.0^{commit}')" = \
    3596756be0fac1f81066a99d2054329212172b2d
  git -C "$lilypond_checkout" archive v2.26.0 | tar -x -C "$lilypond_source"
  mkdir "$lilypond_source/build"
  cd "$lilypond_source/build"
  ../autogen.sh --disable-documentation --prefix="$lilypond_prefix"
  "$lilypond_make" -j4 all
  ./out/bin/lilypond --version
)
```

The build can run directly from `build/out/bin/lilypond`. Keep its
surrounding build and source trees because the executable uses their data.
This source export preserves the branch and uncommitted work in your clone.
If configuration fails, check the output for the missing package and retry
from the same build directory after installing it. The default engraving
workflow uses the program and its data. Building the manuals is optional.

## Select the build or install it into your account

To use the build as-is:

```sh
export LILYPOND="$lilypond_source/build/out/bin/lilypond"
"$LILYPOND" --version
```

For a permanent copy under your account, run the install target from the
configured build directory. Choose a new `lilypond_prefix` at configure time
if you already use that directory for another copy.

```sh
"$lilypond_make" -C "$lilypond_source/build" install
export LILYPOND="$lilypond_prefix/bin/lilypond"
"$LILYPOND" --version
```

You can also extract the official 2.26.0 package into a directory you own
and point `LILYPOND` at its `bin/lilypond`. Choose the package for your OS
and architecture on the [LilyPond download page](https://lilypond.org/download.html).

## Verify the installation

From `Tools/sheet-music` in `claw-work`, with `LILYPOND` set to the chosen
executable:

```sh
test_output="$(mktemp -d /tmp/claw-sheet-smoke.XXXXXXXX)"
"$LILYPOND" -dbackend=cairo --pdf --png \
  -o "$test_output/five-finger-study" examples/five-finger-study.ly
test -s "$test_output/five-finger-study.pdf" &&
  test -s "$test_output/five-finger-study.png" &&
  printf 'Open the PDF and PNG in %s\n' "$test_output"
```

Expect a one-page PDF and PNG with a piano grand staff, fingerings, a tempo
mark, and a dynamic. For daily use, you can keep calling LilyPond directly
or use the optional Cargo-based launcher described in [README.md](README.md).

The smoke test passed on Linux with the official extracted release. Linux
source configuration reached the dependency checks and stopped at missing
Guile and Boehm GC development files. Full source compilation and macOS
setup still need end-to-end verification.
