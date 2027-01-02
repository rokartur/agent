# agent

The Rust crate lives in `cli/`; run cargo there.

Before a commit, run the three checks in `CONTRIBUTING.md`, the same ones CI runs. Plain `cargo clippy` passes what CI fails: CI adds `--all-targets --locked -- -D warnings` and `cargo fmt --check`.

ade draws its own icons, one path each in `ade/web/icons.ts`, in the style of Iconly Light: a new one starts from the shapes at the top of that file. Never copy an Iconly SVG into this public repo, its license forbids it. Brand logos come from Tabler Icons.

ade is a Tauri 3 app on the system web view (ADR 0013): the interface is React in `ade/web`, the logic is in `ade/host` and `ade/core`, the windows are in `ade/src`. A debug build loads `bun run dev` of `ade/web`; a release needs `bun run build` there first, then cargo with `--features custom-protocol`. The page runs in WebKit too, so use nothing that only Chromium has.

Try the TUI on a throwaway home: `cargo build && tui run t "env HOME=/tmp/agent-home $PWD/target/debug/agent"`. Its settings land in `/tmp/agent-home/.agents/settings.json`.

Scratch scripts, logs and homes on the Studio carry the worktree or milestone in their name (`/tmp/ade-m2-shot.command`), never a bare `/tmp/ade-shot.command`: parallel sessions share its `/tmp` and overwrite each other's files.

Release: `/skill:release`, steps in `.agents/skills/release/SKILL.md`.

## Agent skills

### Issue tracker

GitHub Issues in `rokartur/agent`, through `gh`. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
