#!/usr/bin/env bash
# Install the book-ocr skill into local agent harnesses, replacing earlier copies of it.
# Touches only that skill name.
#
# Usage: skills/install-book-ocr-skill.sh [--dry-run] [claude] [agents] [grok] [hermes]
#   No harness names = all four. Run it from the checkout you keep: its path is
#   written into the installed copies so agents can find Tools/ocr-compare.
#   Skip grok when its config already loads ~/.agents/skills.
# Locations (override with env):
#   CLAUDE_SKILLS_DIR  (default ~/.claude/skills)
#   AGENTS_SKILLS_DIR  (default ~/.agents/skills; Codex, Pi)
#   GROK_SKILLS_DIR    (default ~/.grok/skills)
#   HERMES_SKILLS_DIR  (default ~/.hermes/skills/research)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
repo="$(cd "$here/.." && pwd)"
name=book-ocr
src="$here/$name"
[ -f "$src/SKILL.md" ] || { echo "missing $src/SKILL.md" >&2; exit 1; }

dry_run=0
targets=()
for arg in "$@"; do
  case "$arg" in
    --dry-run) dry_run=1 ;;
    claude|agents|grok|hermes) targets+=("$arg") ;;
    *) echo "unknown argument: $arg" >&2; exit 2 ;;
  esac
done
[ ${#targets[@]} -eq 0 ] && targets=(claude agents grok hermes)

dir_for() {
  case "$1" in
    claude) echo "${CLAUDE_SKILLS_DIR:-$HOME/.claude/skills}" ;;
    agents) echo "${AGENTS_SKILLS_DIR:-$HOME/.agents/skills}" ;;
    grok)   echo "${GROK_SKILLS_DIR:-$HOME/.grok/skills}" ;;
    hermes) echo "${HERMES_SKILLS_DIR:-$HOME/.hermes/skills/research}" ;;
  esac
}
run() { if [ "$dry_run" -eq 1 ]; then echo "would: $*"; else "$@"; fi; }

for target in "${targets[@]}"; do
  dest_root="$(dir_for "$target")"
  dest="$dest_root/$name"
  echo "== $target: $dest"
  run mkdir -p "$dest_root"
  [ -e "$dest" ] || [ -L "$dest" ] && run rm -rf "${dest:?}"
  run cp -R "$src" "$dest"
  if [ "$dry_run" -eq 0 ]; then
    printf '\n> Installed copy. Canonical source: claw-work `skills/%s/SKILL.md` (edit there, then re-run `skills/install-book-ocr-skill.sh`).\n' \
      "$name" >>"$dest/SKILL.md"
    printf '> Local claw-work checkout: `%s`, so `OC=%s/Tools/ocr-compare`.\n' "$repo" "$repo" >>"$dest/SKILL.md"
  fi
done
echo "Restart clients or reload skills."
