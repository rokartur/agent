---
name: release
description: Cut a release of the agent CLI from main.
disable-model-invocation: true
---

# Release

Straight on `main`, from a clean tree with `main` up to date with `origin/main`. The release commit holds the version bump only.

1. Pick the version: the next patch after `git describe --tags --abbrev=0`, unless the user names one. A semver pre-release (`0.2.0-beta.1`) stays off the latest channel.
2. Set `version` in `cli/Cargo.toml` and under `[workspace.package]` in `ade/Cargo.toml`, then run `cargo update -p agent --offline` in `cli/` and `cargo update -p agent -p ade -p ade-agent -p ade-core -p ade-host --offline` in `ade/`: the app's own agent is made of `cli/`, so its lock file names that version too. The app and the CLI ship in one release, and the app's update check compares its own version with the tag. When `--offline` fails on a crate missing from the local index (`cpal`), set the `version` lines under `name = "agent"`, `name = "ade"`, `name = "ade-agent"`, `name = "ade-core"` and `name = "ade-host"` in `ade/Cargo.lock` by hand. Done when `git diff --stat` shows only those two `Cargo.toml` and two `Cargo.lock`: one line each, five in `ade/Cargo.lock`.
3. Commit `chore(release): X.Y.Z` and tag `vX.Y.Z`. For the CLI alone, leave the app's versions as they are, still update `agent` in `ade/Cargo.lock`, and end the message with the trailer `CLI-only: true`.
4. Push `main`, then the tag. `release.yml` fails when the tag differs from the crate version.
5. Follow the run with `gh run watch --exit-status`. Done when the run is green, `gh release view vX.Y.Z` lists the assets, and `curl -sSI https://agent.rokartur.com/releases/latest`, where updates come from, names the version. The site keeps an answer for 5 minutes. A pre-release shows in `/releases.atom` instead.
