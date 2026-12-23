# Triage Labels

The skills speak in terms of five canonical triage roles. This file maps those roles to the actual label strings used in this repo's issue tracker.

| Label in mattpocock/skills | Label in our tracker | Meaning                                  |
| -------------------------- | -------------------- | ---------------------------------------- |
| `needs-triage`             | `needs-triage`       | Maintainer needs to evaluate this issue  |
| `needs-info`               | `needs-info`         | Waiting on reporter for more information |
| `ready-for-agent`          | `ready-for-agent`    | Fully specified, ready for an AFK agent  |
| `ready-for-human`          | `ready-for-human`    | Requires human implementation            |
| `wontfix`                  | `wontfix`            | Will not be actioned                     |

When a skill mentions a role (e.g. "apply the AFK-ready triage label"), use the corresponding label string from this table.

Edit the "Label in our tracker" column to match whatever vocabulary you actually use.

## Labels for finding ADE issues

Every open issue about ADE has one `area:*` label. The others say where an issue stands; keep them current when its state changes.

| Label | Meaning |
| --- | --- |
| `t3-parity` | ADE 1:1 with T3 Code. The criteria live in `plans/ade-t3-parity.md` |
| `area:window` | Main window, sidebar, navigation, notifications |
| `area:chat` | Composer, sessions, transcript, shortcuts, voice |
| `area:agents` | Agents, providers, accounts, tools, MCP, usage, automations |
| `area:code` | Projects, Git, diff, files, terminal, browser, pull requests |
| `area:remote` | Other computers: LAN, Tailscale, SSH, WSL, listener service |
| `area:setup` | Install, settings, policy, updates, diagnostics |
| `status:in-progress` | Someone is working on it; the body lists what is left |
| `status:ready-to-close` | Every criterion is confirmed; close after a last check |
| `needs:windows-ci` | Still needs a green run on `windows-latest` |
