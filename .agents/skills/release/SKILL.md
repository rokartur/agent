---
name: release
description: Cut a release of the agent CLI from main.
disable-model-invocation: true
---

# Release

Straight on `main`, from a clean tree with `main` up to date with `origin/main`. The release commit holds the version bump only.

1. Pick the version: the next patch after `git describe --tags --abbrev=0`, unless the user names one. A semver pre-release (`0.2.0-beta.1`) stays off the latest channel.
2. Set `version` in `cli/Cargo.toml`, then in `cli/` run `cargo update -p agent --offline`. Done when `git diff --stat` shows only `cli/Cargo.toml` and `cli/Cargo.lock`, one line each.
3. Commit `chore(release): X.Y.Z` and tag `vX.Y.Z`.
4. Push `main`, then the tag. `release.yml` fails when the tag differs from the crate version.
5. Follow the run with `gh run watch --exit-status`. Done when the run is green and `gh release view vX.Y.Z` lists the assets.
