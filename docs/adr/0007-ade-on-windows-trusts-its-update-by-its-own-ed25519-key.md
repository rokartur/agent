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
