---
name: release
description: Cut a release of the agent CLI or of ADE, the desktop app, from main.
disable-model-invocation: true
---

# Release

The CLI and ADE have versions and releases of their own. Release the one the user names; ask when they name neither.

| | CLI | ADE |
| --- | --- | --- |
| Tag | `vX.Y.Z` | `ade-vX.Y.Z` |
| Version | `cli/Cargo.toml` | `[workspace.package]` in `ade/Cargo.toml` |
| Commit | `chore(release): X.Y.Z` | `chore(ade): release X.Y.Z` |
| Workflow | `release.yml` | `release-ade.yml` |

Straight on `main`, from a clean tree with `main` up to date with `origin/main`. The release commit holds the version bump only.

1. Pick the version, unless the user names one. The latest channel gets a stable release: the next patch after the newest stable tag of the same product, `git tag -l 'v*' --sort=-v:refname | rg -v -- '-(beta|rc)' | head -1` (`'ade-v*'` for ADE), also while a newer beta is out. Only the pre-release channel gets a beta or a release candidate: `X.Y.Z-beta.N`, then `X.Y.Z-rc.N`, with the next N of that `X.Y.Z`. The workflow refuses another suffix. The stable release that ends the line drops the suffix, and both channels get it. ADE's own versions start at 0.1.0-beta.3, below 0.1.166-beta.2, the last one the two shared: that one and older read no `ade-v` tag and are replaced by hand.
2. Set the version, then the lock files. Done when `git diff --stat` shows only the files named here.
   - CLI: `cargo update -p agent --offline` in `cli/` and in `ade/`, whose own agent is made of `cli/`. One line each in `cli/Cargo.toml`, `cli/Cargo.lock` and `ade/Cargo.lock`.
   - ADE: `cargo update -p ade -p ade-agent -p ade-core -p ade-host --offline` in `ade/`. One line in `ade/Cargo.toml`, four in `ade/Cargo.lock`.
   - When `--offline` fails in `ade/` on a crate missing from the local index (`cpal`), set the `version` lines under those names in `ade/Cargo.lock` by hand.
3. Commit and tag. ADE's commit is not a `chore(release):`: `cli.yml` skips such a commit on `main` because the CLI's tag checks it.
4. Push `main`, then the tag. The workflow fails when the tag differs from the crate version.
5. Follow the run with `gh run watch --exit-status`. Done when the run is green, `gh release view <tag>` lists the assets, and the site, which updates come from and which keeps an answer for 5 minutes, names the version:
   - CLI: `curl -sSI https://agent.rokartur.com/releases/latest`, or `/releases/tags.json` for a pre-release.
   - ADE: `/releases/download/releases.json`. `/releases/latest` still names the CLI.
