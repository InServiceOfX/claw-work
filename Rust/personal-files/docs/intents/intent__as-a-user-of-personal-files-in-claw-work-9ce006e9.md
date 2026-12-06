# Intent: As a user of Personal Files in claw-work,...

<!-- pdd-intent-id: as-a-user-of-personal-files-in-claw-work-9ce006e9 -->
<!-- pdd-intent-sha256: 9ce006e91b6459d25f4891fc7ed54770b9cafe35b9bf7cd6e42b6a0122104583 -->

## Record

- Intent ID: `as-a-user-of-personal-files-in-claw-work-9ce006e9`
- Kind: `add`
- Supersedes: none
- Approval ID: `as-a-user-of-personal-files-in-claw-work-9ce006e9`
- Source kind: `inline`
- Source reference: `not applicable`
- Request SHA-256: `9ce006e91b6459d25f4891fc7ed54770b9cafe35b9bf7cd6e42b6a0122104583`
- Project scope: `subproject`
- Adoption scenario: `existing_pdd_subproject_change`

- Technology: `rust`

## Original Request

> As a user of Personal Files in claw-work, <personal-files-project> the Ubuntu Linux version I want to be able to copy and paste individual files, "groups" of files that are highlighted and selected, and directory or selected directories, copy and paste them into another folder whether in another tab, or same tab but different directory that i navigate to, etc. I want to be able to do it with the "conventioanl" key board shortcuts of ubuntu linux, a "right click" drop down menu attached to my cursor just like any other Ubuntu Linux Files application GUI.

## Must Stay Unchanged

- None stated.

## Examples

- None stated.

## Candidate Product Areas

- Local filesystem behavior and durable personal places
- Native Ubuntu GTK browser with independent tabs and real desktop acceptance
- Bounded asynchronous short shell commands
- Desktop executable entry point
- Explicit trash and permanent file removal

## Meaning review and execution

Approved in conversation on 2026-11-18. The request above redacts the local
project path; the hash identifies the privately retained original intake.
The deterministic planner's candidate list is advisory. This change is scoped
to the clipboard/copy engine and native UI; it does not change the command
runner or executable entry point. Reviewed acceptance is preserved in
`../../user_stories/story__copy_paste.md`; current requirements are in
`../PRODUCT_INTENT.md` and the UI/transfer prompts.

The apply command captured this event but its local model architecture request
failed without provider fallback. The prompt graph, story, source and tests
are maintained directly; successful automated sync is not claimed.
