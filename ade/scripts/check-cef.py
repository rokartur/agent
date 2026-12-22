"""Print an update issue body if the locked CEF or its Chromium is behind upstream."""
import hashlib
import io
import json
import os
import re
import tarfile
import tomllib
from pathlib import Path
from urllib.request import Request, urlopen


def fetch(url):
    request = Request(url)
    # Without the job's token, GitHub counts the call against the runner address other jobs share.
    if url.startswith("https://api.github.com/") and (token := os.environ.get("GH_TOKEN")):
        request.add_header("Authorization", f"Bearer {token}")
    with urlopen(request, timeout=60) as response:
        return response.read()


def version(text):
    return tuple(map(int, text.split(".")))


def main():
    lock = Path(__file__).resolve().parents[1] / "Cargo.lock"
    packages = tomllib.loads(lock.read_text())["package"]
    pin = next(package for package in packages if package["name"] == "cef-dll-sys")
    crate = pin["version"]
    archive = fetch(f"https://static.crates.io/crates/cef-dll-sys/cef-dll-sys-{crate}.crate")
    if hashlib.sha256(archive).hexdigest() != pin["checksum"]:
        raise ValueError("the CEF crate does not match Cargo.lock")
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        bindings = tar.extractfile(f"cef-dll-sys-{crate}/src/bindings/x86_64_unknown_linux_gnu.rs").read()
    chromium = re.search(rb'const CEF_VERSION:.*?chromium-([\d.]+)', bindings)[1].decode()
    refs = json.loads(fetch("https://api.github.com/repos/tauri-apps/cef-rs/git/matching-refs/tags/cef-v"))
    tags = [ref["ref"].split("cef-v")[-1] for ref in refs]
    latest = max((tag for tag in tags if re.fullmatch(r"\d+\.\d+\.\d+\+\d+\.\d+\.\d+", tag)),
                 key=lambda tag: tuple(version(part) for part in tag.split("+")))
    notices = []
    if tuple(version(p) for p in latest.split("+")) > tuple(version(p) for p in crate.split("+")):
        notices.append(f"- cef-rs released [cef-v{latest}](https://github.com/tauri-apps/cef-rs/releases/tag/cef-v{latest}).")
    for platform in ("Linux", "Mac", "Windows"):
        url = f"https://chromiumdash.appspot.com/fetch_releases?channel=Stable&platform={platform}&num=1"
        stable = json.loads(fetch(url))[0]["version"]
        if version(stable) > version(chromium):
            notices.append(f"- {platform} stable reached [{stable}]({url}).")
    if notices:
        print(f"ADE bundles CEF from cef-dll-sys {crate}, with Chromium {chromium}.\n")
        print("\n".join(notices))
        print("\nCheck the desktop security release notes and update the locked runtime and CEF build.")


if __name__ == "__main__":
    main()
