# Issue Tracker: GitHub

Issues and specs for Slat live in GitHub Issues for `xchrisbailey/slat`. Use the `gh` CLI for all operations.

## Conventions

- **Read an issue**: `gh issue view <n>` (or `gh issue view <n> --json number,title,body,labels,comments`).
- **List issues**: `gh issue list --state open --limit 50`.
- **Count open blockers**: `gh api repos/xchrisbailey/slat/issues/<n> --jq .issue_dependencies_summary.blocked_by` (`0` means unblocked).
- **Comment**: `gh issue comment <n> --body "..."`.
- **Close**: post a concise summary comment with `gh issue comment <n> --body "..."`, then run `gh issue close <n>`.
- **Labels**: `gh issue edit <n> --add-label "..."` / `--remove-label "..."`.

A ticket is unblocked only when `blocked_by == 0` and all `Blocked by` dependencies are closed.
