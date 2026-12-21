#!/usr/bin/env python3
"""Signs and checks the update manifest of Agent's Windows and Linux packages (docs/adr/0007).

A Windows or Linux package is a folder, ADE, zipped or tarred. Agent takes it as an update only when ADE holds
`update-manifest`, its version, its target and every other file with its SHA-256 and size, and `update-manifest.sig`,
the manifest's Ed25519 signature by the release key, whose public half Agent holds as RELEASE_KEY in
tauri/src/updates/manifest.rs. This script is the release side of that contract:

    sign-tauri-update.py sign FOLDER --version VERSION --target TARGET < key.pem
    sign-tauri-update.py sign-file FILE < key.pem
    sign-tauri-update.py verify PACKAGE [--version VERSION] [--target TARGET] [--detached SIGNATURE]
    sign-tauri-update.py release-key

`sign` writes FOLDER/update-manifest and FOLDER/update-manifest.sig; `sign-file` writes FILE.sig, the detached
signature of FILE. `verify` checks a folder, .zip or .tar.gz as Agent checks a download: the signature by RELEASE_KEY,
the target and version, every listed file and nothing else, no link. It is the release job's gate. `release-key`
prints the key Agent trusts.

The private key is an Ed25519 key in PKCS#8 PEM (`openssl genpkey -algorithm ed25519`), read from standard input
only: it never sits in a file, an argument or another program's environment. The script signs only with the key
whose public half is RELEASE_KEY in the Rust source beside it, so a wrong secret fails the release instead of shipping
updates every installed Agent refuses. Ed25519 is RFC 8032's, in Python's standard library; it is deterministic, so
the signatures are byte for byte OpenSSL's. sign-tauri-update_test.py checks them against the RFC's vectors and
OpenSSL, and manifest.rs's tests check them with ring, as Agent does.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import os
import re
import stat
import sys
import tarfile
import unicodedata
import zipfile
import zlib
from dataclasses import dataclass
from pathlib import Path

RUST_SOURCE = Path(__file__).resolve().parent.parent / "tauri" / "src" / "updates" / "manifest.rs"
MANIFEST = "update-manifest"
SIGNATURE = "update-manifest.sig"
HEADER = "agent-update-manifest 1"
# The folder a package unpacks to, and the targets whose builds trust a manifest (feed.rs `platform`).
FOLDER = "ADE"
TARGETS = ("windows-x86_64", "linux-x86_64")
# Agent's bound on the files a manifest may list (manifest.rs `MAX_FILES`).
MAX_FILES = 10_000
MAX_KEY = 64 * 1024
MAX_MANIFEST = 16 * 1024 * 1024
CHUNK = 1 << 20

_KEY_LINE = re.compile(r'^pub const RELEASE_KEY: &str = "([A-Za-z0-9+/]{43}=)";$', re.MULTILINE)
# A version Agent orders (version.rs): MAJOR.MINOR.PATCH, optional pre-release and build parts.
_VERSION = re.compile(
    r"(0|[1-9][0-9]{0,18})\.(0|[1-9][0-9]{0,18})\.(0|[1-9][0-9]{0,18})"
    r"(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?"
)


class Refusal(Exception):
    """A key, folder or package this script refuses; the message says what and why, never a byte of the key."""


# Ed25519, RFC 8032 section 5.1. Points are extended coordinates (X, Y, Z, T): x = X/Z, y = Y/Z, xy = T/Z.
_P = 2**255 - 19
_L = 2**252 + 27742317777372353535851937790883648493
_D = -121665 * pow(121666, _P - 2, _P) % _P
_SQRT_M1 = pow(2, (_P - 1) // 4, _P)


def _recover_x(y: int, sign: int) -> int | None:
    """RFC 8032 5.1.3: the x of the point with this y and sign of x, or None when no point has them."""
    if y >= _P:
        return None
    x2 = (y * y - 1) * pow(_D * y * y + 1, _P - 2, _P) % _P
    if x2 == 0:
        return None if sign else 0
    x = pow(x2, (_P + 3) // 8, _P)
    if (x * x - x2) % _P:
        x = x * _SQRT_M1 % _P
    if (x * x - x2) % _P:
        return None
    return _P - x if (x & 1) != sign else x


def _add(p: tuple, q: tuple) -> tuple:
    """RFC 8032 5.1.4: the sum of two points; the formulas also double a point."""
    a = (p[1] - p[0]) * (q[1] - q[0]) % _P
    b = (p[1] + p[0]) * (q[1] + q[0]) % _P
    c = 2 * p[3] * q[3] * _D % _P
    d = 2 * p[2] * q[2] % _P
    e, f, g, h = b - a, d - c, d + c, b + a
    return (e * f % _P, g * h % _P, f * g % _P, e * h % _P)


def _mul(scalar: int, point: tuple) -> tuple:
    result = (0, 1, 1, 0)
    while scalar:
        if scalar & 1:
            result = _add(result, point)
        point = _add(point, point)
        scalar >>= 1
    return result


def _encode(point: tuple) -> bytes:
    """RFC 8032 5.1.2: y in 255 bits, the low bit of x in the top bit."""
    z = pow(point[2], _P - 2, _P)
    x, y = point[0] * z % _P, point[1] * z % _P
    return (y | ((x & 1) << 255)).to_bytes(32, "little")


def _decode(data: bytes) -> tuple | None:
    if len(data) != 32:
        return None
    number = int.from_bytes(data, "little")
    y = number & ((1 << 255) - 1)
    x = _recover_x(y, number >> 255)
    return None if x is None else (x, y, 1, x * y % _P)


_B_Y = 4 * pow(5, _P - 2, _P) % _P
_B_X = _recover_x(_B_Y, 0)
_B = (_B_X, _B_Y, 1, _B_X * _B_Y % _P)


def _sha512(*parts: bytes | Path) -> int:
    """SHA-512 of the parts in order, as a little-endian number; a Path part is the file's bytes, read in chunks."""
    digest = hashlib.sha512()
    for part in parts:
        if isinstance(part, Path):
            with open(part, "rb") as file:
                for chunk in iter(lambda: file.read(CHUNK), b""):
                    digest.update(chunk)
        else:
            digest.update(part)
    return int.from_bytes(digest.digest(), "little")


def _expand(seed: bytes) -> tuple[int, bytes]:
    """RFC 8032 5.1.5: the clamped secret scalar and the prefix that derives each signature's nonce."""
    digest = hashlib.sha512(seed).digest()
    return int.from_bytes(digest[:32], "little") & ((1 << 254) - 8) | (1 << 254), digest[32:]


def public_key(seed: bytes) -> bytes:
    return _encode(_mul(_expand(seed)[0], _B))


def sign(seed: bytes, message: bytes | Path) -> bytes:
    """RFC 8032 5.1.6: the 64-byte signature of `message` (bytes, or a file read twice) by the key `seed`."""
    scalar, prefix = _expand(seed)
    public = _encode(_mul(scalar, _B))
    nonce = _sha512(prefix, message) % _L
    r = _encode(_mul(nonce, _B))
    k = _sha512(r, public, message) % _L
    return r + ((nonce + k * scalar) % _L).to_bytes(32, "little")


def verify(public: bytes, message: bytes | Path, signature: bytes) -> bool:
    """RFC 8032 5.1.7 as ring checks it: S below L, and [S]B - [k]A encodes to R."""
    if len(public) != 32 or len(signature) != 64:
        return False
    point = _decode(public)
    s = int.from_bytes(signature[32:], "little")
    if point is None or s >= _L:
        return False
    k = _sha512(signature[:32], public, message) % _L
    negated = (_P - point[0], point[1], point[2], _P - point[3])
    return _encode(_add(_mul(s, _B), _mul(k, negated))) == signature[:32]


def _b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def release_key(source: Path = RUST_SOURCE) -> bytes:
    """RELEASE_KEY as Agent holds it: the one line `pub const RELEASE_KEY: &str = "<base64>";` in `source`."""
    try:
        text = source.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as error:
        raise Refusal(f"cannot read the key Agent trusts from {source}: {error}") from None
    found = _KEY_LINE.findall(text)
    if len(found) != 1:
        raise Refusal(f'{source} must hold one line `pub const RELEASE_KEY: &str = "<base64>";`, the key Agent trusts')
    key = base64.b64decode(found[0])
    if _decode(key) is None:
        raise Refusal(f"RELEASE_KEY in {source} is no Ed25519 public key")
    return key


# PKCS#8 (RFC 5958, RFC 8410) holds an Ed25519 key as SEQUENCE { version, SEQUENCE { OID 1.3.101.112 }, OCTET STRING
# { OCTET STRING seed }, [0] attributes OPTIONAL, [1] public key OPTIONAL }. OpenSSL writes version 0 without the
# public key; ring writes version 1 with it.
_ED25519_OID = bytes.fromhex("06032b6570")
_NOT_A_KEY = "the input is no Ed25519 private key in PKCS#8 PEM (`openssl genpkey -algorithm ed25519`)"


def _element(data: bytes, at: int) -> tuple[int, bytes, int]:
    """The DER element at `at`: its tag, its content and where it ends."""
    if at + 2 > len(data):
        raise ValueError("truncated")
    tag, length, at = data[at], data[at + 1], at + 2
    if length & 0x80:
        count = length & 0x7F
        if not 1 <= count <= 2 or at + count > len(data):
            raise ValueError("length")
        length, at = int.from_bytes(data[at : at + count], "big"), at + count
    if at + length > len(data):
        raise ValueError("truncated")
    return tag, data[at : at + length], at + length


def _seed(der: bytes) -> bytes:
    tag, body, end = _element(der, 0)
    if tag != 0x30 or end != len(der):
        raise ValueError("not a sequence")
    tag, version, at = _element(body, 0)
    if tag != 0x02 or version not in (b"\x00", b"\x01"):
        raise ValueError("version")
    tag, algorithm, at = _element(body, at)
    if tag != 0x30 or algorithm != _ED25519_OID:
        raise ValueError("algorithm")
    tag, wrapped, at = _element(body, at)
    if tag != 0x04:
        raise ValueError("private key")
    tag, seed, end = _element(wrapped, 0)
    if tag != 0x04 or len(seed) != 32 or end != len(wrapped):
        raise ValueError("private key")
    public = None
    while at < len(body):
        tag, content, at = _element(body, at)
        if tag == 0xA0:
            continue
        if tag == 0x81 and version == b"\x01":
            public = content
        elif tag == 0xA1 and version == b"\x01":
            tag, public, end = _element(content, 0)
            if tag != 0x03 or end != len(content):
                raise ValueError("public key")
        else:
            raise ValueError("field")
    if public is not None and (len(public) != 33 or public[0] != 0):
        raise ValueError("public key")
    if public is not None and public[1:] != public_key(seed):
        raise Refusal("the key's own public half does not belong to its private half")
    return seed


def read_key(data: bytes) -> bytes:
    """The 32-byte seed of the PEM `data`; a refusal names what is wrong, never what the input holds."""
    try:
        lines = [line.strip() for line in data.decode("ascii").strip().splitlines()]
    except UnicodeDecodeError:
        raise Refusal(_NOT_A_KEY) from None
    if lines in ([], [""]):
        raise Refusal("there is no key on standard input")
    if lines[0] == "-----BEGIN ENCRYPTED PRIVATE KEY-----":
        raise Refusal("the key is encrypted; give the PEM without a passphrase")
    if len(lines) < 3 or lines[0] != "-----BEGIN PRIVATE KEY-----" or lines[-1] != "-----END PRIVATE KEY-----":
        raise Refusal(_NOT_A_KEY)
    try:
        return _seed(base64.b64decode("".join(lines[1:-1]), validate=True))
    except ValueError:
        raise Refusal(_NOT_A_KEY) from None


def key_from_stdin() -> bytes:
    if sys.stdin is None or sys.stdin.isatty():
        raise Refusal("give the private key on standard input, for example < key.pem")
    data = sys.stdin.buffer.read(MAX_KEY + 1)
    if len(data) > MAX_KEY:
        raise Refusal("the input on standard input is too long for an Ed25519 key")
    return read_key(data)


def _check_signer(seed: bytes, trusted: bytes) -> None:
    own = public_key(seed)
    if own != trusted:
        raise Refusal(
            f"the key has the public half {_b64(own)}, but Agent trusts {_b64(trusted)} (RELEASE_KEY in {RUST_SOURCE}); "
            "nothing was signed"
        )


@dataclass(frozen=True)
class Entry:
    path: str
    sha256: str
    size: int


@dataclass(frozen=True)
class Manifest:
    version: str
    target: str
    files: dict


def safe_path(path: str) -> bool:
    """manifest.rs `safe_path`: plain parts joined by /, no root, drive, `..`, `.`, backslash, control character or
    empty part."""
    return (
        bool(path)
        and "\\" not in path
        and ":" not in path
        and not any(unicodedata.category(char) == "Cc" for char in path)
        and all(part not in ("", ".", "..") for part in path.split("/"))
    )


def _check_path(path: str, where: str) -> None:
    try:
        path.encode("utf-8")
    except UnicodeEncodeError:
        raise Refusal(f"{path!r} in {where} has a name that is not UTF-8, which Agent refuses") from None
    if not safe_path(path):
        raise Refusal(
            f"{path!r} in {where} is a path Agent refuses: an empty, . or .. part, a backslash, a colon or a control "
            "character"
        )


def _digest(stream) -> tuple[str, int]:
    digest, size = hashlib.sha256(), 0
    for chunk in iter(lambda: stream.read(CHUNK), b""):
        digest.update(chunk)
        size += len(chunk)
    return digest.hexdigest(), size


def _is_link(entry: os.DirEntry) -> bool:
    # A Windows junction is no symlink to os.DirEntry before Python 3.12, but a reparse point all the same.
    attributes = getattr(entry.stat(follow_symlinks=False), "st_file_attributes", 0)
    return entry.is_symlink() or bool(attributes & 0x400)


def describe(folder: Path) -> list[Entry]:
    """Every file under `folder` but the manifest and its signature, sorted by path as Agent's manifests are. A link,
    a special file or a name Agent refuses fails here, at signing, rather than at every user's update."""
    files: list[Entry] = []

    def walk(directory: str, prefix: str) -> None:
        with os.scandir(directory) as entries:
            for entry in sorted(entries, key=lambda entry: entry.name):
                path = f"{prefix}/{entry.name}" if prefix else entry.name
                _check_path(path, str(folder))
                plain = entry.is_file(follow_symlinks=False) and not _is_link(entry)
                if not prefix and entry.name in (MANIFEST, SIGNATURE):
                    if not plain:
                        raise Refusal(f"{entry.name} in {folder} is not a plain file")
                elif _is_link(entry):
                    raise Refusal(f"{path!r} in {folder} is a link: Agent refuses a package with links")
                elif entry.is_dir(follow_symlinks=False):
                    walk(entry.path, path)
                elif plain:
                    with open(entry.path, "rb") as file:
                        files.append(Entry(path, *_digest(file)))
                    if len(files) > MAX_FILES:
                        raise Refusal(f"{folder} holds more than {MAX_FILES} files, more than Agent checks")
                else:
                    raise Refusal(f"{path!r} in {folder} is a special file: Agent takes plain files and folders only")

    walk(str(folder), "")
    return sorted(files, key=lambda entry: entry.path.encode("utf-8"))


def render(version: str, target: str, files: list[Entry]) -> bytes:
    lines = [HEADER, f"version {version}", f"target {target}"]
    lines += [f"file {entry.sha256} {entry.size} {entry.path}" for entry in files]
    return ("\n".join(lines) + "\n").encode("utf-8")


def parse(data: bytes) -> Manifest:
    """The manifest as Agent reads it (manifest.rs `parse`), refused for the same reasons."""

    def bad(why: str) -> Refusal:
        return Refusal(f"its manifest {why}")

    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise bad("is not UTF-8") from None
    if not text.endswith("\n"):
        raise bad("does not end with a line break")
    lines = text[:-1].split("\n")
    if lines[0] != HEADER:
        raise bad("is not an Agent update manifest")
    if len(lines) < 2 or not lines[1].startswith("version "):
        raise bad("names no version")
    if len(lines) < 3 or not lines[2].startswith("target "):
        raise bad("names no target")
    files: dict[str, Entry] = {}
    for line in lines[3:]:
        if not line.startswith("file "):
            raise bad("has a line that is not a file")
        parts = line[len("file ") :].split(" ", 2)
        if len(parts) != 3:
            raise bad("has an incomplete file line")
        sha256, size, path = parts
        if not (size.isascii() and size.isdigit() and len(size) <= 20 and int(size) < 2**64):
            raise bad("has a file size that is not a number")
        if len(sha256) != 64 or any(char not in "0123456789abcdef" for char in sha256):
            raise bad("has a digest that is not SHA-256 hex")
        if not safe_path(path) or path in (MANIFEST, SIGNATURE):
            raise bad("names a path outside its folder")
        if path in files:
            raise bad("lists a file twice")
        files[path] = Entry(path, sha256, int(size))
        if len(files) > MAX_FILES:
            raise bad("lists too many files")
    return Manifest(lines[1][len("version ") :], lines[2][len("target ") :], files)


def _replace(path: Path, data: bytes) -> None:
    if os.path.lexists(path):
        if not stat.S_ISREG(os.lstat(path).st_mode):
            raise Refusal(f"{path} is not a plain file, so it is not replaced")
        os.unlink(path)
    with open(path, "xb") as file:
        file.write(data)


def sign_folder(folder: Path, version: str, target: str, seed: bytes) -> str:
    trusted = release_key()
    _check_signer(seed, trusted)
    if not _VERSION.fullmatch(version):
        raise Refusal(f"{version!r} is no version Agent orders (MAJOR.MINOR.PATCH[-pre][+build])")
    if target not in TARGETS:
        raise Refusal(f"{target!r} is no target Agent checks a manifest for ({', '.join(TARGETS)})")
    if folder.is_symlink() or not folder.is_dir():
        raise Refusal(f"{folder} is not a folder")
    files = describe(folder)
    text = render(version, target, files)
    parse(text)
    signature = sign(seed, text)
    if not verify(trusted, text, signature):
        raise Refusal("the signature does not verify with RELEASE_KEY; nothing was written")
    _replace(folder / MANIFEST, text)
    _replace(folder / SIGNATURE, signature)
    return f"signed {folder / MANIFEST}: Agent {version} for {target}, {len(files)} files, by {_b64(trusted)}"


def sign_file(path: Path, seed: bytes) -> str:
    trusted = release_key()
    _check_signer(seed, trusted)
    if path.is_symlink() or not path.is_file():
        raise Refusal(f"{path} is not a file")
    signature = sign(seed, path)
    if not verify(trusted, path, signature):
        raise Refusal(f"the signature of {path} does not verify with RELEASE_KEY; it changed while it was signed")
    detached = path.with_name(path.name + ".sig")
    _replace(detached, signature)
    return f"signed {detached} by {_b64(trusted)}"


def _read_bounded(stream, limit: int, what: str) -> bytes:
    data = stream.read(limit + 1)
    if len(data) > limit:
        raise Refusal(f"{what} is too large")
    return data


def _read_folder(folder: Path) -> tuple[dict, bytes | None, bytes | None]:
    found = {entry.path: entry for entry in describe(folder)}

    def small(name: str, limit: int) -> bytes | None:
        if not os.path.lexists(folder / name):
            return None
        with open(folder / name, "rb") as file:
            return _read_bounded(file, limit, f"{name} in {folder}")

    return found, small(MANIFEST, MAX_MANIFEST), small(SIGNATURE, 1024)


def _inside(name: str, where: Path) -> str:
    """The path of archive entry `name` inside ADE, "" for ADE itself; an entry beside or outside ADE is refused."""
    parts = name.split("/")
    if parts[0] != FOLDER:
        raise Refusal(f"{where} holds {name!r} beside {FOLDER}/, and Agent takes an archive that holds just {FOLDER}")
    inner = "/".join(parts[1:])
    if inner:
        _check_path(inner, str(where))
    return inner


class _Collector:
    """The files of an archive's ADE folder, with the manifest and its signature apart."""

    def __init__(self, where: Path) -> None:
        self.where, self.found, self.seen, self.manifest, self.signature = where, {}, set(), None, None

    def add(self, inner: str, stream) -> None:
        if not inner:
            raise Refusal(f"{FOLDER} in {self.where} is not a folder")
        if inner in self.seen:
            raise Refusal(f"{self.where} holds {inner!r} twice")
        self.seen.add(inner)
        if inner == MANIFEST:
            self.manifest = _read_bounded(stream, MAX_MANIFEST, f"{MANIFEST} in {self.where}")
        elif inner == SIGNATURE:
            self.signature = _read_bounded(stream, 1024, f"{SIGNATURE} in {self.where}")
        else:
            self.found[inner] = Entry(inner, *_digest(stream))
            if len(self.found) > MAX_FILES:
                raise Refusal(f"{self.where} holds more than {MAX_FILES} files, more than Agent checks")


def _read_zip(path: Path) -> _Collector:
    collected = _Collector(path)
    with zipfile.ZipFile(path) as archive:
        for info in archive.infolist():
            # Windows' tar, which unpacks the zip on the user's machine, takes a backslash as a separator, and reads a
            # name without the UTF-8 flag in the machine's code page.
            name = info.filename.replace("\\", "/")
            if not info.flag_bits & 0x800 and not name.isascii():
                raise Refusal(f"{name!r} in {path} is not ASCII and lacks the zip's UTF-8 flag")
            inner = _inside(name.rstrip("/") if info.is_dir() else name, path)
            # The Unix file type, when the zip carries one.
            kind = stat.S_IFMT(info.external_attr >> 16)
            if kind == stat.S_IFLNK:
                raise Refusal(f"{name!r} in {path} is a link: Agent refuses a package with links")
            if info.is_dir():
                continue
            if kind not in (0, stat.S_IFREG):
                raise Refusal(f"{name!r} in {path} is a special file: Agent takes plain files and folders only")
            if info.flag_bits & 0x1:
                raise Refusal(f"{name!r} in {path} is encrypted")
            with archive.open(info) as member:
                collected.add(inner, member)
    return collected


def _read_tar(path: Path) -> _Collector:
    collected = _Collector(path)
    with tarfile.open(path, "r|gz") as archive:
        for member in archive:
            inner = _inside(member.name.rstrip("/"), path)
            if member.issym() or member.islnk():
                raise Refusal(f"{member.name!r} in {path} is a link: Agent refuses a package with links")
            if member.isdir():
                continue
            if not member.isreg():
                raise Refusal(f"{member.name!r} in {path} is a special file: Agent takes plain files and folders only")
            collected.add(inner, archive.extractfile(member))
    return collected


def verify_package(package: Path, version: str | None, target: str | None, detached: Path | None) -> str:
    """Checks `package` as Agent checks an update, against RELEASE_KEY; returns what it holds."""
    trusted = release_key()
    try:
        if package.is_dir() and not package.is_symlink():
            found, manifest, signature = _read_folder(package)
        elif package.name.endswith(".zip"):
            collected = _read_zip(package)
            found, manifest, signature = collected.found, collected.manifest, collected.signature
        elif package.name.endswith((".tar.gz", ".tgz")):
            collected = _read_tar(package)
            found, manifest, signature = collected.found, collected.manifest, collected.signature
        else:
            raise Refusal(f"{package} is not a folder, a .zip or a .tar.gz")
    except (OSError, EOFError, zlib.error, zipfile.BadZipFile, tarfile.TarError) as error:
        raise Refusal(f"cannot read {package}: {error}") from None
    if manifest is None:
        raise Refusal(
            f"{package} holds no {MANIFEST}: a Windows or Linux package without it never updates itself, and no "
            "installed Agent takes it as an update (ADR 0007)"
        )
    if signature is None:
        raise Refusal(f"{package} holds no {SIGNATURE}")
    if not verify(trusted, manifest, signature):
        raise Refusal(f"the manifest in {package} is not signed by the key Agent trusts, {_b64(trusted)}")
    parsed = parse(manifest)
    if target is not None and parsed.target != target:
        raise Refusal(f"{package} is built for {parsed.target}, not {target}")
    if version is not None and parsed.version != version:
        raise Refusal(f"{package} carries version {parsed.version}, not {version}")
    if not _VERSION.fullmatch(parsed.version) or parsed.target not in TARGETS:
        raise Refusal(f"{package} names a version or target Agent does not take: {parsed.version} {parsed.target}")
    for path, entry in sorted(found.items()):
        listed = parsed.files.get(path)
        if listed is None:
            raise Refusal(f"{path!r} in {package} is not in its signed manifest")
        if (listed.sha256, listed.size) != (entry.sha256, entry.size):
            raise Refusal(f"{path!r} in {package} changed after signing")
    missing = sorted(set(parsed.files) - set(found))
    if missing:
        raise Refusal(f"{missing[0]!r} from the signed manifest is missing in {package}")
    line = f"ok   {package}: Agent {parsed.version} for {parsed.target}, {len(found)} files, signed by {_b64(trusted)}"
    if detached is not None:
        if package.is_symlink() or not package.is_file():
            raise Refusal(f"{package} is not a file, so {detached} cannot sign it")
        try:
            with open(detached, "rb") as file:
                detached_signature = _read_bounded(file, 1024, str(detached))
        except OSError as error:
            raise Refusal(f"cannot read {detached}: {error}") from None
        if not verify(trusted, package, detached_signature):
            raise Refusal(f"{detached} is not the signature of {package} by the key Agent trusts")
        line += f"; {detached.name} verifies"
    return line


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="sign-tauri-update.py", description=__doc__.split("\n\n")[0])
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("sign", help="write FOLDER/update-manifest and its signature; the key on stdin")
    command.add_argument("folder", type=Path)
    command.add_argument("--version", required=True)
    command.add_argument("--target", required=True, choices=TARGETS)
    command = commands.add_parser("sign-file", help="write FILE.sig, the signature of FILE; the key on stdin")
    command.add_argument("file", type=Path)
    command = commands.add_parser("verify", help="check a folder, .zip or .tar.gz as Agent checks an update")
    command.add_argument("package", type=Path)
    command.add_argument("--version")
    command.add_argument("--target", choices=TARGETS)
    command.add_argument("--detached", type=Path, help="also check this signature of the whole package file")
    commands.add_parser("release-key", help="print RELEASE_KEY, the public key Agent trusts")
    args = parser.parse_args(argv)
    try:
        if args.command == "sign":
            print(sign_folder(args.folder, args.version, args.target, key_from_stdin()))
        elif args.command == "sign-file":
            print(sign_file(args.file, key_from_stdin()))
        elif args.command == "verify":
            print(verify_package(args.package, args.version, args.target, args.detached))
        else:
            print(_b64(release_key()))
    except Refusal as refusal:
        print(f"sign-tauri-update.py: {refusal}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
