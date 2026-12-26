# Contributing

Thank you for your help. Bug reports, fixes and small features are welcome.

## Before you start

- For a bug, open an issue with the steps that show it, the `agent --version` output and your OS.
- For a feature or a large change, open an issue first. The project keeps the agent small, so not every feature goes in.
- For a security problem, do not open an issue. Read [SECURITY.md](SECURITY.md).

## Build and test

You need a stable Rust toolchain. The tests also run `rg` (ripgrep), `fd` and ImageMagick, so these must be on your `PATH`:

- macOS: `brew install ripgrep fd imagemagick`
- Debian or Ubuntu: `sudo apt-get install ripgrep fd-find imagemagick`, then `sudo ln -s "$(command -v fdfind)" /usr/local/bin/fd`
- Windows: `choco install ripgrep fd imagemagick.app`

```sh
cd cli
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

CI runs these three checks on each pull request, the tests on Linux, macOS and Windows.

The ADE app on Tauri (`ade/tauri` and its web frontend `ade/web`) needs [Bun](https://bun.sh), CMake and Ninja. Its design system, `@rokartur/ui`, is private on GitHub Packages: `bun install` needs `//npm.pkg.github.com/:_authToken=<token>` in `~/.npmrc`, a classic token with `read:packages` from an account the package lists. Its checks:

```sh
cd ade/web
bun install --frozen-lockfile
bun run lint
bun run fmt
bun run typecheck
bun run test
bun run icons
bun run tauri build
cd .. && cargo clippy -p ade-tauri --all-targets --locked -- -D warnings
```

On Linux `cargo test -p ade-tauri --locked` records from a PulseAudio server of its own, so it needs `sudo apt-get install ffmpeg pulseaudio pulseaudio-utils`.

On a Mac with a logged-in desktop, BetterDisplay and macOS Accessibility permission for the test process, build and test the current checkout on a dedicated virtual display:

```sh
ade/scripts/test-studio.sh
```

To test an existing bundle, set `ADE_APP` to the absolute path of its executable inside `Contents/MacOS`.

[Bonker](https://github.com/andreaskruszakin/Bonker) runs the tests and answers for their `@playwright/test` imports. Playwright stays installed for its types and its browsers. The runner accepts Playwright filters and prints the directory containing the test report and window positions. Set `ADE_TEST_DISPLAY` to choose another virtual display name.

`bun run tauri dev` starts the app on the Vite dev server: a change to the web code reloads in the window without restarting the Rust side.

### Bundled Chromium updates

The CEF updates workflow checks the ADE lockfile against cef-rs releases, and
the CEF build in the package, `cef_build` in `ade/scripts/package-tauri.sh`,
against newer builds of its branch and the desktop Chromium stable channels
every day. Triage each desktop security release within one day and ship the
patched CEF build within seven calendar days of the Chromium release. If
upstream has no patched build, record the blocker and affected platforms in the
update issue and check upstream daily.

## Pull requests

- Keep one change in one pull request.
- Add a test for each new behavior or bug fix, next to the code it tests.
- Use [Conventional Commits](https://www.conventionalcommits.org) for commit messages, for example `fix(tui): keep queued images`.
- Do not add a dependency for something a few lines of code can do.
- Update `README.md` or `plugins/README.md` if the change is visible to users.

## License

The project uses the [GNU General Public License v3.0 or later](LICENSE). When you send a contribution, you agree to license it under the same terms.

## Code of conduct

All contributors must follow the [Code of Conduct](CODE_OF_CONDUCT.md).
