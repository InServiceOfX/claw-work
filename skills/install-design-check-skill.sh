#!/usr/bin/env bash
# Install the design-check skill into local agent harnesses, replacing earlier copies of it.
# Touches only that skill name. The skill is self-contained and needs only python3.
#
# Usage: skills/install-design-check-skill.sh [--dry-run] [claude] [agents] [grok] [hermes]
#   No harness names = all four. "agents" serves Codex and Pi.
#   Skip grok when its config already loads ~/.agents/skills.
# Locations (override with env):
#   CLAUDE_SKILLS_DIR  (default ~/.claude/skills)
#   AGENTS_SKILLS_DIR  (default ~/.agents/skills; Codex, Pi)
#   GROK_SKILLS_DIR    (default ~/.grok/skills)
#   HERMES_SKILLS_DIR  (default ~/.hermes/skills/design)
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
name=design-check
src="$here/$name"
[ -f "$src/SKILL.md" ] || { echo "missing $src/SKILL.md" >&2; exit 1; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }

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
    hermes) echo "${HERMES_SKILLS_DIR:-$HOME/.hermes/skills/design}" ;;
  esac
}
run() { if [ "$dry_run" -eq 1 ]; then echo "would: $*"; else "$@"; fi; }

for target in "${targets[@]}"; do
  dest_root="$(dir_for "$target")"
  dest="$dest_root/$name"
  echo "== $target: $dest"
  run mkdir -p "$dest_root"
  if [ -e "$dest" ] || [ -L "$dest" ]; then run rm -rf "${dest:?}"; fi
  run cp -R "$src" "$dest"
  if [ "$dry_run" -eq 0 ]; then
    find "$dest" -name '__pycache__' -type d -prune -exec rm -rf {} +
    printf '\n> Installed copy. Canonical source: claw-work `skills/%s/` (edit there, then re-run `skills/install-design-check-skill.sh`).\n' \
      "$name" >>"$dest/SKILL.md"
  fi
done
echo "Restart clients or reload skills."
