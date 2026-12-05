# Intent: Save and reopen Firefox tabs with per-tab history

<!-- pdd-intent-id: save-and-reopen-firefox-tabs-with-per-tab-histor-37073988 -->
<!-- pdd-intent-sha256: 370739889363c429745bbc5d2ebca84666e9c5a17f5038f71ebc7fa7d4e17732 -->

## Record

- Intent ID: `save-and-reopen-firefox-tabs-with-per-tab-histor-37073988`
- Kind: `add`
- Supersedes: none
- Approval ID: `save-and-reopen-firefox-tabs-with-per-tab-histor-37073988`
- Source kind: `inline`
- Source reference: `not applicable`
- Request SHA-256: `370739889363c429745bbc5d2ebca84666e9c5a17f5038f71ebc7fa7d4e17732`
- Project scope: `subproject` (`Rust/firefox-tabs`)
- Adoption scenario: `new_subproject_design`
- Technology: Rust (stated in the request; C++ and then Python only where Rust is impossible)
- Received and approved: 2026-12-05 America/Los_Angeles

The request below is the human's message with one change required by
`PRIVACY.md`: the absolute path of the local checkout was replaced by
`repos/claw-work`. The planner ID and SHA-256 above were computed from this
recorded text.

## Original Request

> Ok how about in our claw-work repo, repos/claw-work as a user, I want an application such that upon call it manually, most likely either command line tool, or from an AI agent, such as claude code, codex, grok build, pi, I as a user want to be able to, if I'm on Ubuntu Linux or similar Linux distribtuion, for Firefox, to save the URLs for all my tabs that I have open. And as a user, from a command line tool or from AI agent, AI harness, as mentioned above, to be able to say hey open up my Firefox with these tabs. If it's possible also for each of those tabs open, to also have the "history" (such that that history is the all those URLs or websites I visited and would be visiting if s a user I pressed the back button, all the way until the "Beginning", BUT as a first cut, as a user, I'd expect just the ability, on command, to save all my Firefox tabs (just Firefox browser for now) URLs and the corresponding "history" of URLS visited in each of those tabs. And I would prefer to be written in Rust when possible, then C++, then Python.

## Reviewed meaning (approved)

The agent presented a review card (commands `save`, `list`, `show`, `open`
with `--json`; rules R1 to R6 now in `docs/PRODUCT_INTENT.md`). The human
answered:

> 1. That sounds good. 2. second step after save and open work, 3. swith to this tool, no need to do weekly Sunday snapshot anymore.  so just remove the previous work please

Consequences:

1. The first iteration is approved as reviewed.
2. Reopening tabs *with* their back/forward history (which requires Firefox to
   be closed while the saved windows are added to its session file) is the
   second step, after save and open work. It is not part of the first iteration.
3. No scheduled snapshot is part of this product; saving happens on command.

## Must Stay Unchanged

- Not applicable (new subproject).

## Application record

`pdd intent plan` was run read-only for this scope in the
`feat/firefox-tabs` worktree and returned the ID above. Following the
precedent of `Rust/personal-files`, the agent wrote the Product Intent,
prompts, stories and implementation directly from the approved meaning. No
provider-backed `pdd intent apply` or architecture generation was run; this
record does not assert a successful automated apply.
