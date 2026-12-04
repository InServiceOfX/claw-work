#!/usr/bin/env bash
# Start the equation-tag OCR path (Marker + Nougat + combine.py) on one book, in the
# background, with the per-book layout used for Srednicki, Goldstein and Labastida-Marino:
#
#   <dir of source>/<SLUG>/run_ocr.sh        re-runnable launcher (written here)
#   <dir of source>/<SLUG>/STATUS.md         stub; the agent fills it in
#   <dir of source>/<SLUG>/ocr-compare/      <stem>.marker.md  nougat_out/  reconciled/
#                                            run_ocr_large.log  console.log
#
# Usage: scripts/start_book.sh SOURCE.pdf|SOURCE.djvu SLUG [--foreground] [run_ocr_large.sh args...]
#
# SOURCE may contain brackets, commas, parentheses or U+2019: it is used only as a quoted
# argument and then looked up by its sha256 in run_ocr.sh, so the launcher never has to
# spell the filename. A .djvu is converted once to <SLUG>/<stem>.pdf with ddjvu
# (apt package djvulibre-bin).
#
# Refuses to start when OCR_REQUIRE_MOUNT (machine config) is set but not mounted, or when
# another Marker/Nougat job holds the GPU (one GPU job at a time; see ../AGENTS.md).
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
. "$here/_paths.sh"

[ $# -ge 2 ] || { sed -n '2,19p' "$0"; exit 2; }
SRC="$1"; SLUG="$2"; shift 2
FOREGROUND=0
if [ "${1:-}" = "--foreground" ]; then FOREGROUND=1; shift; fi
[ -f "$SRC" ] || { echo "ERROR: no such file: $SRC" >&2; exit 1; }
case "$SLUG" in */*|.*|"") echo "ERROR: SLUG must be a plain directory name" >&2; exit 1;; esac

if [ -n "${OCR_REQUIRE_MOUNT:-}" ] && ! mountpoint -q "$OCR_REQUIRE_MOUNT"; then
  echo "ERROR: $OCR_REQUIRE_MOUNT is not mounted; stop and tell the user" >&2; exit 1
fi
busy="$( { pgrep -af 'marker_chunked.py|marker_book.py|bin/nougat|nougat_pages.py' || true; } | grep -v -e pgrep -e start_book.sh || true)"
if [ -n "$busy" ]; then
  echo "ERROR: another OCR job is using the GPU:" >&2; echo "$busy" >&2; exit 1
fi

SRC="$(cd "$(dirname "$SRC")" && pwd)/$(basename "$SRC")"
BOOK_DIR="$(dirname "$SRC")/$SLUG"
mkdir -p "$BOOK_DIR/ocr-compare"

case "${SRC,,}" in
  *.djvu)
    command -v ddjvu >/dev/null || { echo "ERROR: ddjvu missing: sudo apt install djvulibre-bin" >&2; exit 1; }
    PDF="$BOOK_DIR/$(basename "${SRC%.*}").pdf"
    [ -f "$PDF" ] || { echo "==> ddjvu -> $PDF"; ddjvu -format=pdf "$SRC" "$PDF"; }
    ;;
  *.pdf) PDF="$SRC" ;;
  *) echo "ERROR: expected .pdf or .djvu" >&2; exit 1 ;;
esac
SHA="$(sha256sum "$PDF" | cut -d' ' -f1)"; SIZE="$(stat -c %s "$PDF")"

cat > "$BOOK_DIR/run_ocr.sh" <<EOF
#!/usr/bin/env bash
# Launcher for the $SLUG OCR run (Marker + Nougat + reconcile), written by start_book.sh.
# The source PDF is found by sha256 ($SHA) next to this directory or inside it,
# so its filename never has to be typed. Extra args go to run_ocr_large.sh (e.g. --only nougat).
set -euo pipefail
BOOK_DIR="\$(cd "\$(dirname "\$0")" && pwd)"
OUT_DIR="\$BOOK_DIR/ocr-compare"
SCRIPT="$here/run_ocr_large.sh"
PDF="\$(python3 -I -c "
import hashlib, os, sys
for d in (sys.argv[1], os.path.dirname(sys.argv[1])):
    for f in sorted(os.listdir(d)):
        p = os.path.join(d, f)
        if f.lower().endswith('.pdf') and os.path.isfile(p) and os.path.getsize(p) == $SIZE and hashlib.sha256(open(p, 'rb').read()).hexdigest() == '$SHA':
            print(p); sys.exit()
" "\$BOOK_DIR")"
[ -n "\$PDF" ] || { echo "ERROR: PDF with sha256 $SHA not found" >&2; exit 1; }
echo "PDF: \$PDF"; echo "OUT: \$OUT_DIR"
exec bash "\$SCRIPT" "\$PDF" --out "\$OUT_DIR" "\$@" 2>&1 | tee -a "\$OUT_DIR/run_ocr_large.log"
EOF
chmod +x "$BOOK_DIR/run_ocr.sh"

if [ ! -f "$BOOK_DIR/STATUS.md" ]; then
  cat > "$BOOK_DIR/STATUS.md" <<EOF
# $SLUG — OCR status

**Started $(date +%F).** Marker (backbone, chunked) + Nougat (cross-check) → \`combine.py\` →
\`triage_conflicts.py\` → vision judge → \`resolve.py --apply\`.

## Source
- \`$(basename "$PDF")\` (sha256 \`$SHA\`)
EOF
fi

echo "BOOK_DIR: $BOOK_DIR"
if [ "$FOREGROUND" = 1 ]; then
  exec bash "$BOOK_DIR/run_ocr.sh" "$@"
fi
nohup bash "$BOOK_DIR/run_ocr.sh" "$@" > "$BOOK_DIR/ocr-compare/console.log" 2>&1 &
echo "started PID $! — follow: tail -f '$BOOK_DIR/ocr-compare/console.log'"
