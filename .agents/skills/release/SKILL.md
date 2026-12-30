---
name: release
description: Cut a release of the agent CLI from main.
disable-model-invocation: true
---

# Release

Straight on `main`, from a clean tree with `main` up to date with `origin/main`. The release commit holds the version bump only.

1. Pick the version, unless the user names one. The latest channel gets a stable release: the next patch after `git tag --sort=-v:refname | rg -v -- - | head -1`, also while a newer beta is out. Only the pre-release channel gets a beta or a release candidate: `X.Y.Z-beta.N`, then `X.Y.Z-rc.N`, with the next N of that `X.Y.Z`. `release.yml` refuses another suffix. The stable release that ends the line drops the suffix, and both channels get it.
2. Set `version` in `cli/Cargo.toml` and under `[workspace.package]` in `ade/Cargo.toml`, then run `cargo update -p agent --offline` in `cli/` and `cargo update -p agent -p ade -p ade-agent -p ade-core -p ade-host --offline` in `ade/`: the app's own agent is made of `cli/`, so its lock file names that version too. The app and the CLI ship in one release, and the app's update check compares its own version with the tag. When `--offline` fails on a crate missing from the local index (`cpal`), set the `version` lines under `name = "agent"`, `name = "ade"`, `name = "ade-agent"`, `name = "ade-core"` and `name = "ade-host"` in `ade/Cargo.lock` by hand. Done when `git diff --stat` shows only those two `Cargo.toml` and two `Cargo.lock`: one line each, five in `ade/Cargo.lock`.
3. Commit `chore(release): X.Y.Z` and tag `vX.Y.Z`. For the CLI alone, leave the app's versions as they are, still update `agent` in `ade/Cargo.lock`, and end the message with the trailer `CLI-only: true`.
4. Push `main`, then the tag. `release.yml` fails when the tag differs from the crate version.
5. A release with the app waits for the user twice: the environments `macos-signing` and `windows-signing` hold the certificates, and each needs an approval on the run's page. Say so with the link.
6. Follow the run with `gh run watch --exit-status`. Done when the run is green, `gh release view vX.Y.Z` lists the assets, and `curl -sSI https://agent.rokartur.com/releases/latest`, where updates come from, names the version. The site keeps an answer for 5 minutes. A pre-release shows in `/releases/tags.json`, for the CLI, and in `/releases/download/releases.json`, for the app, instead.
