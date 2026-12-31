---
status: accepted
---

# ADE on Windows trusts its update by an Ed25519 key of its own, not Authenticode

On macOS the update trusts the Developer ID signature of team N529W98U62 (`ade/src/update.rs`, #330). Windows has no such signature without a code signing certificate: Azure Trusted Signing or an OV/EV certificate, paid, tied to an identity check, and a secret a person sets up. ADE on Windows ships before that, so the release job signs the update itself. `scripts/package-windows.sh` puts `ade.exe`, `VERSION` and `ade.sig` in an `Agent` folder and zips it as `Agent-windows-x86_64.zip`; `ade.sig` is the Ed25519 signature of the version, a NUL and the exe, made with the private key in the `ADE_WINDOWS_SIGNING_KEY` secret. ADE holds the public half (`REQUIREMENT` in `update.rs`) and installs a download only when the signature verifies and its version is newer. The running exe is renamed to `ade.exe.old`, as Windows allows for a running exe, and the new one takes its name.

The cost: the exe carries no Authenticode signature, so SmartScreen warns on the first start of a downloaded copy, and antivirus sees an unsigned exe. The trust in the first download is the GitHub release page over HTTPS; every update after it is checked by the key. Losing the private key means a release that old builds refuse: they keep running, and the user downloads the new build by hand once.

## Considered options

- Authenticode with Azure Trusted Signing or an OV/EV certificate, checked by subject before the swap: no SmartScreen warning, but it waits for a paid certificate and a person to set it up. It can come later; the update then checks the certificate's subject, and a release signed both ways bridges the change.
- An unsigned zip checked only by the SHA256SUMS file next to it: the same release holds both, so a changed release passes.
- MSIX or an installer: a second packaging path with its own signing need, for one exe that runs from any folder.

> 2026-12-26: the package described above (`Agent-windows-x86_64.zip` with `ade.sig`, `ade/src/update.rs`, `scripts/package-windows.sh`) ended with v0.1.138 (#517). The key and the decision stay; the addendum describes the only package left.

## Addendum: the Tauri build on Windows and Linux (ADR 0008)

The Tauri build ships a folder, `ADE`, with the exe and CEF's files beside it, so one signature over one exe no longer covers an update. The folder carries `update-manifest`, text with a header line `agent-update-manifest 1`, the version, the target (`windows-x86_64` or `linux-x86_64`) and every other file with its SHA-256 and size, and `update-manifest.sig`, the Ed25519 signature of the manifest by the same release key. Agent holds the same public half as `RELEASE_KEY` in `ade/tauri/src/updates/manifest.rs` and swaps in an unpacked download only when the signature verifies, the target is its own, the version is newer, every listed file matches, nothing else is there and nothing is a link. The header keeps a manifest's signature from passing as an `ade.sig` message, or the reverse. Linux, which has no platform signature at all, takes the same trust. A folder without the two files is a developer's build and does not update itself.

The release job signs with `scripts/sign-tauri-update.py`, which `scripts/package-tauri.sh` runs when it is given the key. It is RFC 8032's Ed25519 in Python's standard library; Ed25519 is deterministic, so its signatures are OpenSSL's byte for byte. The key reaches it only through a pipe, never a file, an argument or another program's environment, and it signs with no key but the one whose public half is `RELEASE_KEY` in the Rust source beside it, so a wrong secret fails the release instead of shipping updates every installed Agent refuses. It also writes `ADE-windows-x86_64.zip.sig`, the signature of the whole zip, as the job did with OpenSSL before. Before the upload, the job checks each archive as Agent will check the download, for the tag's version (`sign-tauri-update.py verify`), and a release without the secret fails before the build. Without the key, `package-tauri.sh` packages as it did, unsigned.

The cost: a second implementation of the signature beside ring, held to the RFC's vectors and to OpenSSL in `sign-tauri-update_test.py`, and to ring by `manifest.rs`'s test, which runs the script; Python 3.9 or later on the release runners; and an update reads every file of the download once before the swap. On Linux the swapped-in folder is unpacked by the user, so `chrome-sandbox` is not setuid root after an update, as after a first manual install: Chromium then needs user namespaces.

### Considered options

- OpenSSL in the release job, as the zip signature was made: `openssl pkeyutl` reads the key from a file, LibreSSL, macOS's `openssl`, cannot sign raw Ed25519 input, and the shell recipe behind the manifest was checked only by a copy of itself in the Rust test.
- A signature per file instead of one manifest: nothing would notice a file added to the folder or one left out of it.
- Tauri's updater: a second key and signature format, and on Windows it updates from tauri's NSIS installer, whose bundler copies files CEF 154 no longer ships (tauri-apps/tauri#16702).

## Note, 2026-12-26: the gpui app does not update itself into the Tauri build

Agent 0.1.138, the last gpui build tried, looks only for `Agent.zip` and `Agent-windows-x86_64.zip`, and on Windows it swaps three named files. The Tauri build ships as `ADE-*`, on Windows a whole folder with CEF beside the exe. A bridge would publish the package under the old names too and teach a last gpui release the folder layout, for an app that is being removed. So the user installs the Tauri build by hand once, and every update after that is checked as above. The first download is trusted as any first download is: by the release page over HTTPS, and on macOS by Gatekeeper. Both apps read the same `~/.agents/app`; the trial there and back is in `plans/ade-t3-evidence/update-from-0.1.138.md`, and the steps for the user are in `docs/desktop.md`.

## Note, 2026-12-26: updates stay full downloads

An update downloads the whole package: 169 MB on Linux and 191 MB on Windows in v0.1.138. Agent's own exe is 9.7 MB of the Windows zip; almost all of the rest is CEF, which changes only when the pinned CEF does. The download runs in the background and the app stays usable, so the size costs traffic, not waiting. That traffic is real: December had about three releases a day. There are no delta updates in the beta: a binary patch needs one patch per older version, a second format to sign and a full download as the fallback.

If the traffic becomes a problem, the first step is not a binary patch. `update-manifest` already lists every file with its SHA-256, so Agent can copy the files that match from the installed folder and download only the others, about 10 MB when CEF is the same. The signature and the check of the whole folder stay as they are. macOS has no such manifest and needs one first.

## Note, 2026-12-27: the app is native again (ADR 0011)

The gpui app keeps the addendum's package and its names, so an installed Tauri build updates into it: the folder `ADE` with the executable `ade-tauri`, `update-manifest` and `update-manifest.sig`, and `Agent.app` with the same identifier. CEF's files are gone from the folder, which now holds the executable and `web`, the page phones get. The signer is `scripts/sign-update.py`, run by `scripts/package.sh`, and the public half is in `ade/host/src/updates/manifest.rs`.

## Note, 2026-12-30: the executables carry Authenticode too

A release signs `ade.exe`, `ade-agent.exe` and the installer `Agent.exe` with the Certum certificate RSCode's releases use (`ade/scripts/sign-windows.ps1`), so Windows names the publisher. An update is still trusted by the Ed25519 key alone: the manifest is made after the executables are signed.

## Note, 2026-12-31: the window is a web page again (ADR 0013)

The package, its names and its signature stay, so an installed gpui build updates into it. The folder brings no web view: an update cannot install WebView2 as the installer `Agent.exe` does, so on a Windows 10 without it the app has to say what is missing.
