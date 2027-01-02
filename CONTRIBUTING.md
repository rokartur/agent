# Contributing

Thank you for your help. Bug reports, fixes and small features are welcome.

## Before you start

- For a bug, open an issue with the steps that show it, the `agent --version` output and your OS.
- For a feature or a large change, open an issue first. The project keeps the agent small, so not every feature goes in.
- For a security problem, do not open an issue. Read [SECURITY.md](SECURITY.md).

## Build and test

You need a stable Rust toolchain. The tests also run `rg` (ripgrep) and `fd`, so these must be on your `PATH`:

- macOS: `brew install ripgrep fd`
- Debian or Ubuntu: `sudo apt-get install ripgrep fd-find`, then `sudo ln -s "$(command -v fdfind)" /usr/local/bin/fd`
- Windows: `choco install ripgrep fd`

```sh
cd cli
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

CI runs these three checks on each pull request, the tests on Linux, macOS and Windows.

The desktop app is the Tauri 3 crate in `ade`, with its background work in `ade/host` and `ade/core` and its interface in `ade/web`. It needs CMake and Zig 0.17.1, on macOS Xcode for the icon, and on Linux the packages `.github/workflows/ade.yml` installs. Its checks:

```sh
cd ade
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

`ade/web` is the React interface of the window, and the page phones and browsers get from the app. It needs [Bun](https://bun.sh). Its design system, `@rokartur/ui`, is private on GitHub Packages: `bun install` needs `//npm.pkg.github.com/:_authToken=<token>` in `~/.npmrc`, a classic token with `read:packages` from an account the package lists. Its checks:

```sh
cd ade/web
bun install --frozen-lockfile
bun run lint
bun run fmt
bun run typecheck
bun run test
bun run build
```

A debug build of the app loads the interface from Vite's dev server, so keep `bun run dev` running in `ade/web` and start `cargo run --bin ade` in `ade` (`-p ade` compiles a second set of dependencies).

To package the app, run `cargo fetch --locked` in `ade`, so that the page can list the licenses of the Rust crates, build the page as above, then:

```sh
cd ade
CARGO_INCREMENTAL=0 cargo build --release --locked --features custom-protocol -p ade -p ade-agent -p ade-host --bins
scripts/package.sh
```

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
