"""Print an update issue body if the locked CEF, the CEF build in the package or its Chromium is behind upstream."""
import json
import os
import re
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
    ade = Path(__file__).resolve().parents[1]
    packages = tomllib.loads((ade / "Cargo.lock").read_text())["package"]
    crate = next(package["version"] for package in packages if package["name"] == "cef-dll-sys")
    build = re.search(r"^cef_build=(.+)$", (ade / "scripts/package-tauri.sh").read_text(), re.MULTILINE)[1]
    branch, chromium = build.split(".")[0], build.split("chromium-")[1]
    refs = json.loads(fetch("https://api.github.com/repos/tauri-apps/cef-rs/git/matching-refs/tags/cef-v"))
    tags = [ref["ref"].split("cef-v")[-1] for ref in refs]
    latest = max((tag for tag in tags if re.fullmatch(r"\d+\.\d+\.\d+\+\d+\.\d+\.\d+", tag)),
                 key=lambda tag: tuple(version(part) for part in tag.split("+")))
    notices = []
    if tuple(version(p) for p in latest.split("+")) > tuple(version(p) for p in crate.split("+")):
        notices.append(f"- cef-rs released [cef-v{latest}](https://github.com/tauri-apps/cef-rs/releases/tag/cef-v{latest}).")
    index = json.loads(fetch("https://cef-builds.spotifycdn.com/index.json"))
    published = set.intersection(*({release["cef_version"] for release in index[platform]["versions"]}
                                   for platform in ("linux64", "macosarm64", "windows64")))
    newest = max((release for release in published if release.startswith(f"{branch}.")),
                 key=lambda release: version(release.split("chromium-")[1]))
    if newest != build:
        notices.append(f"- CEF published {newest}: set it as `cef_build` in ade/scripts/package-tauri.sh, with its checksums.")
    for platform in ("Linux", "Mac", "Windows"):
        url = f"https://chromiumdash.appspot.com/fetch_releases?channel=Stable&platform={platform}&num=1"
        stable = json.loads(fetch(url))[0]["version"]
        if version(stable) > version(chromium):
            notices.append(f"- {platform} stable reached [{stable}]({url}).")
    if notices:
        print(f"ADE compiles against cef-dll-sys {crate} and ships CEF {build}.\n")
        print("\n".join(notices))
        print("\nCheck the desktop security release notes and update the locked runtime and CEF build.")


if __name__ == "__main__":
    main()
