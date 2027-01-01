# Skills

Installable agent skills. On a new computer, clone claw-work and run the installer for the
skill you want. Each installer copies into the local harness folders and replaces only an earlier
copy of the same skill. Add `--dry-run` to see the paths first.

| Skill | Install | Needs |
| --- | --- | --- |
| [`design-check`](design-check/SKILL.md) | `skills/install-design-check-skill.sh claude agents grok` | `python3` |
| [`short-form-strategy`](short-form-strategy/SKILL.md), [`claw-shorts`](claw-shorts/README.md) | `skills/install-shortform-skills.sh claude agents grok` | Keep the checkout; the tools run from it |
| [`book-ocr`](book-ocr/SKILL.md) | `skills/install-book-ocr-skill.sh claude agents grok` | Keep the checkout; an NVIDIA GPU |

Targets: `claude` is Claude Code, `agents` is `~/.agents/skills` for Codex and Pi, `grok` is Grok
Build, `hermes` is Hermes. With no target, all four are installed. Skip `grok` if its config already
loads `~/.agents/skills`. Restart the client afterward. To update, pull and run the installer again.

Skills kept beside their tools: [`llama-cpp-macos`](../Deployments/llama-cpp-server-macos/README.md),
[`lean-proof` and `lean-review`](../Rust/lean-agent/docs/SETUP.md).
