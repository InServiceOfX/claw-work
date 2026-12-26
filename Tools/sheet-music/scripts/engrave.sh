#!/usr/bin/env bash
# Engrave a LilyPond file to PDF. Optional PNG pages if pdftoppm is present.
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/engrave.sh FILE.ly [--out DIR] [--png]

Engrave FILE.ly with LilyPond. Default output directory is the current
directory. --png also writes page images when pdftoppm is installed.

Environment:
  LILYPOND   lilypond binary (default: lilypond on PATH)
EOF
}

if [[ $# -lt 1 ]]; then
  usage >&2
  exit 2
fi

src=""
out="."
png=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --out)
      if [[ $# -lt 2 ]]; then
        echo "engrave.sh: --out needs a directory" >&2
        exit 2
      fi
      out="$2"
      shift 2
      ;;
    --png)
      png=1
      shift
      ;;
    --)
      shift
      break
      ;;
    -*)
      echo "engrave.sh: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      if [[ -n "$src" ]]; then
        echo "engrave.sh: extra argument: $1" >&2
        exit 2
      fi
      src="$1"
      shift
      ;;
  esac
done

if [[ -z "$src" ]]; then
  echo "engrave.sh: missing FILE.ly" >&2
  usage >&2
  exit 2
fi

if [[ ! -f "$src" ]]; then
  echo "engrave.sh: not a file: $src" >&2
  exit 1
fi

lilypond_bin="${LILYPOND:-lilypond}"
if ! command -v "$lilypond_bin" >/dev/null 2>&1 && [[ ! -x "$lilypond_bin" ]]; then
  echo "engrave.sh: lilypond not found. Install LilyPond 2.26.0 or set LILYPOND." >&2
  exit 1
fi

mkdir -p "$out"
src="$(realpath "$src")"
out="$(realpath "$out")"
base="$(basename "$src")"
stem="${base%.ly}"
stem="${stem%.LY}"

"$lilypond_bin" -o "$out/$stem" "$src"

pdf="$out/$stem.pdf"
if [[ ! -f "$pdf" ]]; then
  echo "engrave.sh: expected PDF missing: $pdf" >&2
  exit 1
fi

echo "wrote $pdf"

if [[ "$png" -eq 1 ]]; then
  if command -v pdftoppm >/dev/null 2>&1; then
    pdftoppm -png -r 150 "$pdf" "$out/$stem"
    echo "wrote PNG pages under $out"
  else
    echo "engrave.sh: pdftoppm not found; skipped PNG" >&2
  fi
fi
