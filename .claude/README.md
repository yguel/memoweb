# `.claude/`

Per-project settings for Claude Code.

- `CLAUDE.md` — the project's standing instructions. Claude Code reads project
  memory from either `./CLAUDE.md` or `./.claude/CLAUDE.md`; this project keeps
  it here, so the repository root stays uncluttered.

A `CLAUDE.md` may also pull in other files with `@path/to/file`, which is
useful if the instructions ever grow enough to be worth splitting. Relative
paths resolve from the file holding the import, not from the working
directory, and a path written inside backticks is *not* imported.

## Permissions

You may also add a `settings.json` here. Its `permissions.allow` list names
commands Claude Code is **allowed to run straight away, without stopping to
ask you**. Listing a command pre-approves it; it does not forbid it, and it
does not make Claude run it on its own.

```json
{
  "permissions": {
    "allow": [
      "Bash(cargo build:*)",
      "Bash(cargo test:*)",
      "Bash(cargo clippy:*)",
      "Bash(cargo fmt:*)"
    ]
  }
}
```

With that file, `cargo test --workspace` runs without interrupting you, while
anything unlisted — `rm -rf target`, `git push` — still stops and asks. So
the list changes how often you are interrupted, never what is possible.

The opposite list is `permissions.deny`, which refuses a command outright,
even if you would have approved it; it wins over `allow`. There is also
`permissions.ask`, to force a question for a command that some other rule
would have let through.

Granting permissions is a decision for you to make, so nothing of the sort is
committed here by default.
