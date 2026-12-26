#!/usr/bin/env python3
"""Tests for ade/scripts/sign-tauri-update.py and for package-tauri.sh, which signs with it.

    python3 ade/scripts/sign-tauri-update_test.py                  # all tests
    python3 ade/scripts/sign-tauri-update_test.py -k PackageScript # one group

Every key is made for one test and goes with its temporary directory; no real key is read. The script signs only
with RELEASE_KEY of the tree it sits in, so a test that signs runs a copy in a temporary tree whose manifest.rs trusts
the test's key. ADE_UPDATES_OPENSSL names an OpenSSL 3 or later for the byte-for-byte comparisons (by default
`openssl` on PATH, then /opt/homebrew/bin/openssl): without one those tests are skipped and say so; with
ADE_UPDATES_OPENSSL set they fail instead.

PackageScriptTest runs package-tauri.sh on a fake build with PATH holding only shims: each records its environment and
arguments, then runs the real program. No program but the signer may see the key, and a copy of package-tauri.sh that
keeps the key in its environment shows the check would catch it.
"""

from __future__ import annotations

import base64
import hashlib
import importlib.util
import io
import os
import re
import secrets
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest
import warnings
import zipfile
from pathlib import Path

sys.dont_write_bytecode = True  # no __pycache__ next to the scripts
HERE = Path(__file__).resolve().parent
SCRIPT = HERE / "sign-tauri-update.py"
RUST_SOURCE = HERE.parent / "tauri" / "src" / "updates" / "manifest.rs"


def load(path: Path, name: str):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module  # Python 3.9's dataclasses look their module up there
    spec.loader.exec_module(module)
    return module


signer = load(SCRIPT, "sign_tauri_update")

# RFC 8032 section 7.1: secret key, public key, message, signature.
VECTORS = [
    (
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a",
        "",
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    ),
    (
        "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
        "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c",
        "72",
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da"
        "085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    ),
    (
        "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
        "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025",
        "af82",
        "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac"
        "18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
    ),
    (
        "f5e5767cf153319517630f226876b86c8160cc583bc013744c6bf255f5cc0ee5",
        "278117fc144c72340f67d0f2316e8386ceffbf2b2428c9c51fef7c597f1d426e",
        "08b8b2b733424243760fe426a4b54908632110a66c2f6591eabd3345e3e4eb98fa6e264bf09efe12ee50f8f54e9f77b1"
        "e355f6c50544e23fb1433ddf73be84d879de7c0046dc4996d9e773f4bc9efe5738829adb26c81b37c93a1b270b20329d"
        "658675fc6ea534e0810a4432826bf58c941efb65d57a338bbd2e26640f89ffbc1a858efcb8550ee3a5e1998bd177e93a"
        "7363c344fe6b199ee5d02e82d522c4feba15452f80288a821a579116ec6dad2b3b310da903401aa62100ab5d1a36553e"
        "06203b33890cc9b832f79ef80560ccb9a39ce767967ed628c6ad573cb116dbefefd75499da96bd68a8a97b928a8bbc10"
        "3b6621fcde2beca1231d206be6cd9ec7aff6f6c94fcd7204ed3455c68c83f4a41da4af2b74ef5c53f1d8ac70bdcb7ed1"
        "85ce81bd84359d44254d95629e9855a94a7c1958d1f8ada5d0532ed8a5aa3fb2d17ba70eb6248e594e1a2297acbbb39d"
        "502f1a8c6eb6f1ce22b3de1a1f40cc24554119a831a9aad6079cad88425de6bde1a9187ebb6092cf67bf2b13fd65f270"
        "88d78b7e883c8759d2c4f5c65adb7553878ad575f9fad878e80a0c9ba63bcbcc2732e69485bbc9c90bfbd62481d9089b"
        "eccf80cfe2df16a2cf65bd92dd597b0707e0917af48bbb75fed413d238f5555a7a569d80c3414a8d0859dc65a46128ba"
        "b27af87a71314f318c782b23ebfe808b82b0ce26401d2e22f04d83d1255dc51addd3b75a2b1ae0784504df543af8969b"
        "e3ea7082ff7fc9888c144da2af58429ec96031dbcad3dad9af0dcbaaaf268cb8fcffead94f3c7ca495e056a9b47acdb7"
        "51fb73e666c6c655ade8297297d07ad1ba5e43f1bca32301651339e22904cc8c42f58c30c04aafdb038dda0847dd988d"
        "cda6f3bfd15c4b4c4525004aa06eeff8ca61783aacec57fb3d1f92b0fe2fd1a85f6724517b65e614ad6808d6f6ee34df"
        "f7310fdc82aebfd904b01e1dc54b2927094b2db68d6f903b68401adebf5a7e08d78ff4ef5d63653a65040cf9bfd4aca7"
        "984a74d37145986780fc0b16ac451649de6188a7dbdf191f64b5fc5e2ab47b57f7f7276cd419c17a3ca8e1b939ae49e4"
        "88acba6b965610b5480109c8b17b80e1b7b750dfc7598d5d5011fd2dcc5600a32ef5b52a1ecc820e308aa342721aac09"
        "43bf6686b64b2579376504ccc493d97e6aed3fb0f9cd71a43dd497f01f17c0e2cb3797aa2a2f256656168e6c496afc5f"
        "b93246f6b1116398a346f1a641f3b041e989f7914f90cc2c7fff357876e506b50d334ba77c225bc307ba537152f3f161"
        "0e4eafe595f6d9d90d11faa933a15ef1369546868a7f3a45a96768d40fd9d03412c091c6315cf4fde7cb68606937380d"
        "b2eaaa707b4c4185c32eddcdd306705e4dc1ffc872eeee475a64dfac86aba41c0618983f8741c5ef68d3a101e8a3b8ca"
        "c60c905c15fc910840b94c00a0b9d0",
        "0aab4c900501b3e24d7cdf4663326a3a87df5e4843b2cbdb67cbf6e460fec350"
        "aa5371b1508f9f4528ecea23c436d94b5e8fcd4f681e30a6ac00a9704a188a03",
    ),
    (
        "833fe62409237b9d62ec77587520911e9a759cec1d19755b7da901b96dca3d42",
        "ec172b93ad5e563bf4932c70e1245034c35467ef2efd4d64ebf819683467e2bf",
        hashlib.sha512(b"abc").hexdigest(),
        "dc2a4459e7369633a52b1bf277839a00201009a3efbf3ecb69bea2186c26b589"
        "09351fc9ac90b3ecfdfbc7c66431e0303dca179c138ac17ad9bef1177331a704",
    ),
]


def b64(data: bytes) -> str:
    return base64.b64encode(data).decode("ascii")


def der_v1(seed: bytes) -> bytes:
    """PKCS#8 version 0 without the public key, as `openssl genpkey -algorithm ed25519` writes it."""
    return bytes.fromhex("302e020100300506032b657004220420") + seed


def der_v2(seed: bytes, public: bytes, implicit: bool = False) -> bytes:
    """PKCS#8 version 1 with the public key: [1] around a BIT STRING as ring writes it, or [1] IMPLICIT as RFC 8410."""
    if implicit:
        return bytes.fromhex("3051020101300506032b657004220420") + seed + bytes.fromhex("812100") + public
    return bytes.fromhex("3053020101300506032b657004220420") + seed + bytes.fromhex("a123032100") + public


def pem(der: bytes, label: str = "PRIVATE KEY", newline: str = "\n") -> bytes:
    body = b64(der)
    lines = [f"-----BEGIN {label}-----", *(body[i : i + 64] for i in range(0, len(body), 64)), f"-----END {label}-----"]
    return (newline.join(lines) + newline).encode("ascii")


def secret_marks(key_pem: bytes) -> list[str]:
    """What betrays the key in any output or environment: its PEM lines and its seed."""
    lines = key_pem.decode("ascii").splitlines()
    return ["PRIVATE KEY", *(line for line in lines[1:-1] if len(line) >= 16)]


def find_openssl() -> str | None:
    named = os.environ.get("ADE_UPDATES_OPENSSL")
    for candidate in [named] if named else ["openssl", "/opt/homebrew/bin/openssl"]:
        path = shutil.which(candidate)
        if path:
            version = subprocess.run([path, "version"], capture_output=True, text=True).stdout.split()
            if len(version) > 1 and version[0] == "OpenSSL" and int(version[1].split(".")[0]) >= 3:
                return path
    if named:
        raise AssertionError(f"ADE_UPDATES_OPENSSL={named} is no OpenSSL 3 or later")
    return None


def need_openssl(test: unittest.TestCase) -> str:
    openssl = find_openssl()
    if openssl is None:
        test.skipTest("no OpenSSL 3 or later; set ADE_UPDATES_OPENSSL")
    return openssl


def run(*command, **options) -> subprocess.CompletedProcess:
    return subprocess.run([str(part) for part in command], capture_output=True, **options)


class Tree:
    """A copy of the script in a tree whose tauri/src/updates/manifest.rs trusts a key made for the test."""

    def __init__(self, base: Path, scripts: tuple[str, ...] = ()) -> None:
        self.seed = secrets.token_bytes(32)
        self.public = signer.public_key(self.seed)
        self.key = pem(der_v1(self.seed))
        self.root = base / f"tree-{self.public.hex()[:12]}"
        (self.root / "ade" / "scripts").mkdir(parents=True)
        (self.root / "ade" / "tauri" / "src" / "updates").mkdir(parents=True)
        for name in ("sign-tauri-update.py", *scripts):
            shutil.copy2(HERE / name, self.root / "ade" / "scripts" / name)
        (self.root / "ade" / "tauri" / "src" / "updates" / "manifest.rs").write_text(
            f'pub const RELEASE_KEY: &str = "{b64(self.public)}";\n'
        )
        self.script = self.root / "ade" / "scripts" / "sign-tauri-update.py"
        self.module = load(self.script, f"sign_tauri_update_{self.public.hex()[:12]}")

    def run(self, *args, key: bytes = b"") -> subprocess.CompletedProcess:
        return run(sys.executable, "-I", self.script, *args, input=key)


def make_folder(base: Path, name: str = "ADE") -> Path:
    """A folder shaped like the CEF build's: the binary, libcef, nested locales, a space and a non-ASCII name."""
    folder = base / name
    (folder / "locales").mkdir(parents=True)
    (folder / "ade-tauri").write_bytes(b"new binary")
    (folder / "libcef.so").write_bytes(bytes(range(256)) * 400)
    (folder / "locales" / "en-US.pak").write_bytes(b"strings")
    (folder / "locales" / "name with space.pak").write_bytes(b"spaced")
    (folder / "locales" / "é.pak").write_bytes(b"accent")
    (folder / "locales" / "update-manifest").write_bytes(b"a file of that name below the top is just a file")
    (folder / "empty").write_bytes(b"")
    return folder


def members(folder: Path) -> dict[str, bytes]:
    """Every file under `folder` as an archive of it names it: ADE/<path>."""
    return {f"ADE/{path.relative_to(folder).as_posix()}": path.read_bytes() for path in sorted(folder.rglob("*")) if path.is_file()}


def write_zip(path: Path, files: dict[str, bytes], extra: tuple = ()) -> Path:
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive, warnings.catch_warnings():
        warnings.simplefilter("ignore")  # a duplicate name on purpose
        archive.writestr(zipfile.ZipInfo("ADE/"), b"")
        for name, data in files.items():
            archive.writestr(name, data)
        for info, data in extra:
            archive.writestr(info, data)
    return path


def write_tar(path: Path, files: dict[str, bytes], extra: tuple = ()) -> Path:
    with tarfile.open(path, "w:gz") as archive:
        directory = tarfile.TarInfo("ADE")
        directory.type, directory.mode = tarfile.DIRTYPE, 0o755
        archive.addfile(directory)
        for name, data in files.items():
            info = tarfile.TarInfo(name)
            info.size, info.mode = len(data), 0o644
            archive.addfile(info, io.BytesIO(data))
        for info in extra:
            archive.addfile(info)
    return path


class TempTest(unittest.TestCase):
    def setUp(self) -> None:
        self.base = Path(tempfile.mkdtemp(prefix="ade-t3-6517-sign-test-")).resolve()
        self.addCleanup(shutil.rmtree, self.base, True)


class Ed25519Test(TempTest):
    def test_the_rfc_8032_vectors_sign_and_verify(self) -> None:
        for seed, public, message, signature in VECTORS:
            seed, public, message, signature = map(bytes.fromhex, (seed, public, message, signature))
            self.assertEqual(signer.public_key(seed), public)
            self.assertEqual(signer.sign(seed, message), signature, f"{len(message)}-byte message")
            self.assertTrue(signer.verify(public, message, signature))
            file = self.base / "message"
            file.write_bytes(message)
            self.assertEqual(signer.sign(seed, file), signature, "the same message read from a file")
            self.assertTrue(signer.verify(public, file, signature))

    def test_verify_refuses_any_change_a_non_canonical_s_and_a_key_off_the_curve(self) -> None:
        _, public, message, signature = map(bytes.fromhex, VECTORS[1])
        flip = lambda data, at: data[:at] + bytes([data[at] ^ 1]) + data[at + 1 :]  # noqa: E731
        self.assertFalse(signer.verify(public, message, flip(signature, 0)), "R changed")
        self.assertFalse(signer.verify(public, message, flip(signature, 40)), "S changed")
        self.assertFalse(signer.verify(public, flip(message, 0), signature), "message changed")
        self.assertFalse(signer.verify(flip(public, 3), message, signature), "another key")
        s = int.from_bytes(signature[32:], "little") + signer._L
        self.assertFalse(signer.verify(public, message, signature[:32] + s.to_bytes(32, "little")), "S + L")
        off_curve = signer._P.to_bytes(32, "little")  # y = p is no field element
        self.assertIsNone(signer._decode(off_curve))
        self.assertFalse(signer.verify(off_curve, message, signature))
        self.assertFalse(signer.verify(public, message, signature[:63]))
        self.assertFalse(signer.verify(public[:31], message, signature))

    def test_keys_and_signatures_match_openssl_byte_for_byte(self) -> None:
        openssl = need_openssl(self)
        large = self.base / "large"
        large.write_bytes(secrets.token_bytes(3 * signer.CHUNK + 5))
        for round in range(6):
            key = self.base / f"key-{round}.pem"
            run(openssl, "genpkey", "-algorithm", "ed25519", "-out", key, check=True)
            seed = signer.read_key(key.read_bytes())
            public_der = run(openssl, "pkey", "-in", key, "-pubout", "-outform", "DER", check=True).stdout
            self.assertEqual(signer.public_key(seed), public_der[-32:])
            public_pem = self.base / f"public-{round}.pem"
            run(openssl, "pkey", "-in", key, "-pubout", "-out", public_pem, check=True)
            # The empty message is RFC 8032's TEST 1, above.
            for length in (1, 64, 1000, None):
                message = large if length is None else self.base / f"message-{length}"
                if length is not None:
                    message.write_bytes(secrets.token_bytes(length))
                theirs = self.base / "theirs.sig"
                run(openssl, "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", message, "-out", theirs, check=True)
                ours = signer.sign(seed, message)
                self.assertEqual(ours, theirs.read_bytes(), f"round {round}, {message.name}")
                self.assertTrue(signer.verify(public_der[-32:], message, theirs.read_bytes()))
                mine = self.base / "ours.sig"
                mine.write_bytes(ours)
                check = run(openssl, "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", public_pem, "-in", message, "-sigfile", mine)
                self.assertEqual(check.returncode, 0, check.stdout + check.stderr)


class KeyTest(TempTest):
    def test_pkcs8_as_openssl_and_ring_write_it_gives_the_seed(self) -> None:
        seed = secrets.token_bytes(32)
        public = signer.public_key(seed)
        documents = {"v1": der_v1(seed), "ring": der_v2(seed, public), "implicit": der_v2(seed, public, implicit=True)}
        for name, der in documents.items():
            self.assertEqual(signer.read_key(pem(der)), seed, name)
            self.assertEqual(signer.read_key(pem(der, newline="\r\n")), seed, f"{name} with CRLF")
            self.assertEqual(signer.read_key(b"\n  " + pem(der) + b"\n\n"), seed, f"{name} with space around")
        openssl = find_openssl()
        if openssl:
            # OpenSSL writes v1, so it must read it; a v2 document it reads must hold the same key for it as for us.
            for name, der in documents.items():
                file = self.base / f"{name}.pem"
                file.write_bytes(pem(der))
                raw = run(openssl, "pkey", "-in", file, "-pubout", "-outform", "DER", check=name == "v1")
                if raw.returncode == 0:
                    self.assertEqual(raw.stdout[-32:], public, f"OpenSSL reads the {name} document as the same key")

    def test_anything_else_is_refused_without_echoing_it(self) -> None:
        seed = secrets.token_bytes(32)
        other = signer.public_key(secrets.token_bytes(32))
        x25519 = bytes.fromhex("302e020100300506032b656e04220420") + seed
        cases = {
            "an encrypted key": (pem(der_v1(seed), "ENCRYPTED PRIVATE KEY"), "encrypted"),
            "an X25519 key": (pem(x25519), "no Ed25519 private key"),
            "a public half of another key": (pem(der_v2(seed, other)), "does not belong"),
            "a cut document": (pem(der_v1(seed)[:-3]), "no Ed25519 private key"),
            "a public key": (pem(der_v1(seed), "PUBLIC KEY"), "no Ed25519 private key"),
            "trailing data": (pem(der_v1(seed)) + b"more\n", "no Ed25519 private key"),
            "binary": (b"\xff" + seed, "no Ed25519 private key"),
            "nothing": (b"", "there is no key"),
            "a raw seed in base64": (b64(seed).encode("ascii"), "no Ed25519 private key"),
        }
        for name, (data, reason) in cases.items():
            with self.assertRaises(signer.Refusal, msg=name) as caught:
                signer.read_key(data)
            message = str(caught.exception)
            self.assertIn(reason, message, name)
            for mark in [b64(seed)[:16], seed.hex()[:16], *secret_marks(pem(der_v1(seed)))[1:]]:
                self.assertNotIn(mark, message, name)


class ReleaseKeyTest(TempTest):
    def test_the_script_reads_the_key_agent_holds(self) -> None:
        literal = RUST_SOURCE.read_text(encoding="utf-8").split('pub const RELEASE_KEY: &str = "')[1].split('"')[0]
        self.assertEqual(signer.release_key(), base64.b64decode(literal))
        self.assertEqual(len(signer.release_key()), 32)
        printed = run(sys.executable, "-I", SCRIPT, "release-key", input=b"")
        self.assertEqual((printed.returncode, printed.stdout.decode().strip()), (0, literal))

    def test_a_source_without_one_clear_key_line_is_refused(self) -> None:
        good = 'pub const RELEASE_KEY: &str = "n2zNuSqEOQd5Gu/VoIfTiwj7MUd36P7nW1sUSpPBNEI=";\n'
        off_curve = b64(signer._P.to_bytes(32, "little"))
        cases = {
            "no line": ("pub const OTHER: &str = \"x\";\n", "must hold one line"),
            "two lines": (good + good, "must hold one line"),
            "a reformatted line": (good.replace(" = ", "="), "must hold one line"),
            "no point": (f'pub const RELEASE_KEY: &str = "{off_curve}";\n', "no Ed25519 public key"),
        }
        for name, (text, reason) in cases.items():
            source = self.base / f"{name}.rs"
            source.write_text(text)
            with self.assertRaises(signer.Refusal, msg=name) as caught:
                signer.release_key(source)
            self.assertIn(reason, str(caught.exception), name)
        crlf = self.base / "crlf.rs"
        crlf.write_bytes(good.replace("\n", "\r\n").encode())
        self.assertEqual(b64(signer.release_key(crlf)), "n2zNuSqEOQd5Gu/VoIfTiwj7MUd36P7nW1sUSpPBNEI=")


class SignTest(TempTest):
    def test_the_manifest_lists_every_file_sorted_and_its_signature_is_by_the_key(self) -> None:
        tree = Tree(self.base)
        folder = make_folder(self.base)
        (folder / "update-manifest").write_text("left by an earlier run\n")
        (folder / "update-manifest.sig").write_bytes(b"stale")
        result = tree.run("sign", folder, "--version", "0.1.150", "--target", "linux-x86_64", key=tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(b"signed", result.stdout)
        top = ("update-manifest", "update-manifest.sig")
        files = sorted(
            (
                path.relative_to(folder).as_posix()
                for path in folder.rglob("*")
                if path.is_file() and not (path.parent == folder and path.name in top)
            ),
            key=lambda path: path.encode("utf-8"),
        )
        # Sorted by UTF-8 bytes as Rust sorts strings: é (C3 A9) after every ASCII name, a nested manifest a plain file.
        self.assertEqual(
            files,
            [
                "ade-tauri",
                "empty",
                "libcef.so",
                "locales/en-US.pak",
                "locales/name with space.pak",
                "locales/update-manifest",
                "locales/é.pak",
            ],
        )
        lines = ["agent-update-manifest 1", "version 0.1.150", "target linux-x86_64"]
        for path in files:
            data = (folder / path).read_bytes()
            lines.append(f"file {hashlib.sha256(data).hexdigest()} {len(data)} {path}")
        text = (folder / "update-manifest").read_bytes()
        self.assertEqual(text, ("\n".join(lines) + "\n").encode("utf-8"))
        # The SHA-256 of nothing, written out rather than computed.
        self.assertIn(b"\nfile e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 0 empty\n", text)
        signature = (folder / "update-manifest.sig").read_bytes()
        self.assertEqual(len(signature), 64)
        self.assertTrue(signer.verify(tree.public, text, signature))
        self.assertFalse(signer.verify(signer.release_key(), text, signature))
        openssl = find_openssl()
        if openssl:
            key = self.base / "key.pem"
            key.write_bytes(tree.key)
            theirs = self.base / "theirs.sig"
            run(openssl, "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", folder / "update-manifest", "-out", theirs, check=True)
            self.assertEqual(signature, theirs.read_bytes(), "OpenSSL signs the manifest the same")
            key.unlink()
        checked = tree.run("verify", folder, "--version", "0.1.150", "--target", "linux-x86_64")
        self.assertEqual(checked.returncode, 0, checked.stderr)
        self.assertTrue(checked.stdout.startswith(b"ok   "), checked.stdout)
        for mark in secret_marks(tree.key):
            self.assertNotIn(mark.encode(), result.stdout + result.stderr + checked.stdout)

    def test_the_repository_script_signs_with_no_key_but_release_key(self) -> None:
        tree = Tree(self.base)
        folder = make_folder(self.base)
        for command in (["sign", folder, "--version", "0.1.150", "--target", "windows-x86_64"], ["sign-file", folder / "libcef.so"]):
            result = run(sys.executable, "-I", SCRIPT, *command, input=tree.key)
            self.assertEqual(result.returncode, 1, result.stderr)
            error = result.stderr.decode()
            self.assertIn(f"the key has the public half {b64(tree.public)}, but Agent trusts {b64(signer.release_key())}", error)
            self.assertIn("nothing was signed", error)
            for mark in secret_marks(tree.key):
                self.assertNotIn(mark, error)
        self.assertEqual(sorted(path.name for path in folder.iterdir()), ["ade-tauri", "empty", "libcef.so", "locales"])

    def test_a_folder_agent_would_refuse_is_not_signed(self) -> None:
        tree = Tree(self.base)

        def link(folder: Path) -> None:
            os.symlink("/etc/passwd", folder / "locales" / "link")

        def fifo(folder: Path) -> None:
            os.mkfifo(folder / "pipe")

        def manifest_folder(folder: Path) -> None:
            (folder / "update-manifest").mkdir()

        def manifest_link(folder: Path) -> None:
            os.symlink(folder / "libcef.so", folder / "update-manifest")

        cases = {
            "a link": (link, "'locales/link' in"),
            "a pipe": (fifo, "'pipe' in"),
            "a backslash": (lambda folder: (folder / "a\\b").write_text("x"), "'a\\\\b' in"),
            "a colon": (lambda folder: (folder / "c:d").write_text("x"), "'c:d' in"),
            "a line break": (lambda folder: (folder / "line\nbreak").write_text("x"), "'line\\nbreak' in"),
            "a manifest that is a folder": (manifest_folder, "update-manifest in"),
            "a manifest that is a link": (manifest_link, "update-manifest in"),
        }
        for number, (name, (change, reason)) in enumerate(cases.items()):
            folder = make_folder(self.base / str(number))
            change(folder)
            result = tree.run("sign", folder, "--version", "0.1.150", "--target", "linux-x86_64", key=tree.key)
            self.assertEqual(result.returncode, 1, name)
            self.assertIn(reason, result.stderr.decode(), name)
            self.assertFalse((folder / "update-manifest.sig").exists(), name)
            self.assertFalse((folder / "update-manifest").is_file() and not (folder / "update-manifest").is_symlink(), name)
        folder = make_folder(self.base / "bytes")
        try:
            with open(os.path.join(os.fsencode(folder), b"\xff.pak"), "wb") as file:
                file.write(b"x")
        except OSError:
            pass  # APFS takes only UTF-8 names
        else:
            result = tree.run("sign", folder, "--version", "0.1.150", "--target", "linux-x86_64", key=tree.key)
            self.assertEqual(result.returncode, 1)
            self.assertIn("not UTF-8", result.stderr.decode())

    def test_more_files_than_agent_checks_are_refused(self) -> None:
        folder = make_folder(self.base)
        limit = signer.MAX_FILES
        signer.MAX_FILES = 3
        self.addCleanup(setattr, signer, "MAX_FILES", limit)
        with self.assertRaises(signer.Refusal) as caught:
            signer.describe(folder)
        self.assertIn("more than 3 files", str(caught.exception))
        self.assertEqual(limit, 10_000, "manifest.rs MAX_FILES")

    def test_a_bad_version_target_or_key_input_signs_nothing(self) -> None:
        tree = Tree(self.base)
        folder = make_folder(self.base)
        sign = ["sign", folder, "--target", "linux-x86_64", "--version"]
        cases = [
            (sign + ["0.1"], tree.key, 1, "no version Agent orders"),
            (sign + ["0.1.150 extra"], tree.key, 1, "no version Agent orders"),
            (sign + ["0.1.150"], b"", 1, "there is no key"),
            (sign + ["0.1.150"], pem(der_v1(tree.seed), "ENCRYPTED PRIVATE KEY"), 1, "encrypted"),
            (["sign", folder, "--version", "0.1.150", "--target", "macos-arm64"], tree.key, 2, "invalid choice"),
            (["sign-file", folder / "missing"], tree.key, 1, "is not a file"),
        ]
        for command, key, code, reason in cases:
            result = tree.run(*command, key=key)
            self.assertEqual(result.returncode, code, (command, result.stderr))
            self.assertIn(reason, result.stderr.decode(), command)
        self.assertFalse((folder / "update-manifest").exists())
        pre = tree.run("sign", folder, "--version", "1.2.3-beta.1+build.5", "--target", "windows-x86_64", key=tree.key)
        self.assertEqual(pre.returncode, 0, pre.stderr)


class SignFileTest(TempTest):
    def test_the_detached_signature_is_the_whole_files_and_openssls(self) -> None:
        tree = Tree(self.base)
        package = self.base / "ADE-windows-x86_64.zip"
        package.write_bytes(secrets.token_bytes(2 * signer.CHUNK + 17))
        (self.base / "ADE-windows-x86_64.zip.sig").write_bytes(b"stale")
        result = tree.run("sign-file", package, key=tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        signature = (self.base / "ADE-windows-x86_64.zip.sig").read_bytes()
        self.assertEqual(len(signature), 64)
        self.assertTrue(signer.verify(tree.public, package.read_bytes(), signature))
        openssl = find_openssl()
        if openssl:
            key = self.base / "key.pem"
            key.write_bytes(tree.key)
            theirs = self.base / "theirs.sig"
            run(openssl, "pkeyutl", "-sign", "-rawin", "-inkey", key, "-in", package, "-out", theirs, check=True)
            self.assertEqual(signature, theirs.read_bytes(), "the zip signature the release job made with OpenSSL")


class VerifyTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        self.tree = Tree(self.base)
        self.folder = make_folder(self.base / "build")
        signed = self.tree.run("sign", self.folder, "--version", "0.1.150", "--target", "linux-x86_64", key=self.tree.key)
        self.assertEqual(signed.returncode, 0, signed.stderr)
        self.signed = members(self.folder)

    def check(self, package: Path, version: str | None = "0.1.150", target: str | None = "linux-x86_64", detached: Path | None = None) -> str:
        return self.tree.module.verify_package(package, version, target, detached)

    def refused(self, package: Path, reason: str, **options) -> None:
        with self.assertRaises(self.tree.module.Refusal, msg=reason) as caught:
            self.check(package, **options)
        self.assertIn(reason, str(caught.exception))

    def test_a_signed_folder_zip_and_tarball_pass(self) -> None:
        packages = [self.folder, write_zip(self.base / "python.zip", self.signed), write_tar(self.base / "python.tar.gz", self.signed)]
        run("tar", "-C", self.base / "build", "-czf", self.base / "tar.tar.gz", "ADE", env={**os.environ, "COPYFILE_DISABLE": "1"}, check=True)
        packages.append(self.base / "tar.tar.gz")
        for package in packages:
            self.assertTrue(self.check(package).startswith(f"ok   {package}: Agent 0.1.150 for linux-x86_64, 7 files"), package)
            self.assertTrue(self.check(package, None, None).startswith("ok   "), package)
            result = self.tree.run("verify", package, "--version", "0.1.150", "--target", "linux-x86_64")
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_unflagged_non_ascii_zip_names_are_refused(self) -> None:
        # Windows tar uses the local code page for unflagged names. Info-ZIP versions
        # differ in whether they set the flag, so create the ambiguous bytes directly.
        # Replace equal-length ASCII names in both the local and central headers.
        marker = b"ADE/locales/xx.pak"
        files = {name.replace("é.pak", "xx.pak"): data for name, data in self.signed.items()}
        archive = write_zip(self.base / "unflagged.zip", files)
        data = archive.read_bytes()
        self.assertEqual(data.count(marker), 2)
        archive.write_bytes(data.replace(marker, "ADE/locales/é.pak".encode("utf-8")))
        self.refused(archive, "lacks the zip's UTF-8 flag")

    @unittest.skipUnless(shutil.which("zip"), "no Info-ZIP zip")
    def test_an_info_zip_archive_passes_while_its_names_are_ascii(self) -> None:
        ascii_folder = make_folder(self.base / "ascii")
        (ascii_folder / "locales" / "é.pak").unlink()
        signed = self.tree.run("sign", ascii_folder, "--version", "0.1.150", "--target", "windows-x86_64", key=self.tree.key)
        self.assertEqual(signed.returncode, 0, signed.stderr)
        run("zip", "-q", "-X", "-9", "-r", self.base / "ascii.zip", "ADE", cwd=self.base / "ascii", check=True)
        self.assertTrue(self.check(self.base / "ascii.zip", target="windows-x86_64").startswith("ok   "))

    def test_a_package_without_its_manifest_is_refused(self) -> None:
        unsigned = {name: data for name, data in self.signed.items() if not name.startswith("ADE/update-manifest")}
        for package in (write_zip(self.base / "unsigned.zip", unsigned), write_tar(self.base / "unsigned.tar.gz", unsigned)):
            self.refused(package, "holds no update-manifest: a Windows or Linux package without it never updates itself")
            result = self.tree.run("verify", package, "--version", "0.1.150", "--target", "linux-x86_64")
            self.assertEqual(result.returncode, 1)
            self.assertIn(b"holds no update-manifest", result.stderr)
        no_signature = {name: data for name, data in self.signed.items() if name != "ADE/update-manifest.sig"}
        self.refused(write_tar(self.base / "nosig.tar.gz", no_signature), "holds no update-manifest.sig")

    def test_a_changed_package_is_refused_in_either_archive(self) -> None:
        signed = self.signed
        without = lambda name: {key: value for key, value in signed.items() if key != name}  # noqa: E731
        other = Tree(self.base)
        resigned = make_folder(self.base / "other")
        self.assertEqual(other.run("sign", resigned, "--version", "0.1.150", "--target", "linux-x86_64", key=other.key).returncode, 0)
        cases = {
            "an added file": ({**signed, "ADE/extra.so": b"planted"}, "'extra.so' in"),
            "a missing file": (without("ADE/libcef.so"), "'libcef.so' from the signed manifest is missing"),
            "a changed file": ({**signed, "ADE/locales/en-US.pak": b"strinGs"}, "'locales/en-US.pak' in"),
            "another key": (members(resigned), "is not signed by the key Agent trusts"),
            "a file beside ADE": ({**signed, "other.txt": b"x"}, "holds 'other.txt' beside ADE/"),
            "a path out of ADE": ({**signed, "ADE/../escape": b"x"}, "'../escape' in"),
            "an absolute path": ({**signed, "/ADE/x": b"x"}, "holds '/ADE/x' beside ADE/"),
            "a file named ADE": ({"ADE": b"x"}, "ADE in"),
        }
        for name, (files, reason) in cases.items():
            self.refused(write_zip(self.base / "changed.zip", files), reason)
            self.refused(write_tar(self.base / "changed.tar.gz", files), reason)
        with self.assertRaises(self.tree.module.Refusal) as caught:
            self.check(write_tar(self.base / "c.tar.gz", cases["a changed file"][0]))
        self.assertIn("changed after signing", str(caught.exception))
        self.refused(write_tar(self.base / "v.tar.gz", signed), "carries version 0.1.150, not 0.1.151", version="0.1.151")
        self.refused(write_tar(self.base / "t.tar.gz", signed), "is built for linux-x86_64, not windows-x86_64", target="windows-x86_64")

    def test_links_special_files_and_twice_listed_entries_are_refused(self) -> None:
        symlink = tarfile.TarInfo("ADE/locales/link")
        symlink.type, symlink.linkname = tarfile.SYMTYPE, "/etc/passwd"
        hardlink = tarfile.TarInfo("ADE/hard")
        hardlink.type, hardlink.linkname = tarfile.LNKTYPE, "ADE/libcef.so"
        pipe = tarfile.TarInfo("ADE/pipe")
        pipe.type = tarfile.FIFOTYPE
        for info, reason in ((symlink, "is a link"), (hardlink, "is a link"), (pipe, "is a special file")):
            self.refused(write_tar(self.base / "special.tar.gz", self.signed, (info,)), reason)
        link = zipfile.ZipInfo("ADE/locales/link")
        link.create_system, link.external_attr = 3, (stat.S_IFLNK | 0o777) << 16
        self.refused(write_zip(self.base / "link.zip", self.signed, ((link, "/etc/passwd"),)), "is a link")
        twice = zipfile.ZipInfo("ADE/libcef.so")
        self.refused(write_zip(self.base / "twice.zip", self.signed, ((twice, b"other"),)), "holds 'libcef.so' twice")
        backslash = {name.replace("ADE/locales/", "ADE\\locales\\"): data for name, data in self.signed.items()}
        self.assertTrue(self.check(write_zip(self.base / "backslash.zip", backslash)).startswith("ok   "), "Windows' tar splits on \\")

    def test_the_detached_signature_of_the_zip(self) -> None:
        package = write_zip(self.base / "ADE-windows-x86_64.zip", self.signed)
        result = self.tree.run("sign-file", package, key=self.tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        detached = self.base / "ADE-windows-x86_64.zip.sig"
        self.assertTrue(self.check(package, detached=detached).endswith("; ADE-windows-x86_64.zip.sig verifies"))
        detached.write_bytes(bytes([detached.read_bytes()[0] ^ 1]) + detached.read_bytes()[1:])
        self.refused(package, "is not the signature of", detached=detached)
        self.refused(package, "cannot read", detached=self.base / "missing.sig")
        self.refused(self.folder, "is not a file", detached=detached)


SHIMMED = ("bash", "dirname", "rm", "mkdir", "mktemp", "mv", "cp", "tar", "gzip", "zip", "wc", "du", "cut", "awk", "basename")


@unittest.skipIf(os.name == "nt" or not all(shutil.which(name, path="/usr/bin:/bin") for name in SHIMMED), "needs a Unix shell and its tools")
class PackageScriptTest(TempTest):
    """package-tauri.sh on a fake build for Linux, Windows cross from this machine and Windows in Git Bash."""

    CEF = re.search(r"^cef_build=(.+)$", (HERE / "package-tauri.sh").read_text(), re.MULTILINE)[1]

    def sandbox(self, platform: str, python: str = "python3") -> tuple[Tree, Path]:
        tree = Tree(self.base, ("package-tauri.sh", "size.sh"))
        ade = tree.root / "ade"
        home, bin, log = tree.root / "home", tree.root / "bin", tree.root / "log"
        for path in (home, bin, log):
            path.mkdir()

        def shim(name: str, body: str) -> None:
            path = bin / name
            path.write_text(
                "#!/bin/sh\n"
                f'/usr/bin/env > "$SHIM_LOG/{name}.$$.env"\n'
                f'for arg in "$@"; do printf "%s\\n" "$arg"; done > "$SHIM_LOG/{name}.$$.args"\n'
                f'echo "$$" >> "$SHIM_LOG/{name}.order"\n'
                f"{body}\n"
            )
            path.chmod(0o755)

        for name in SHIMMED:
            shim(name, f'exec {shutil.which(name, path="/usr/bin:/bin")} "$@"')
        shim("sha256sum", f'exec {shutil.which("sha256sum")} "$@"')
        shim("xz", f'exec {shutil.which("xz")} "$@"')
        shim("curl", f'while [ "$1" != -o ]; do shift; done; exec cp "{tree.root}/cef.tar.xz" "$2"')
        shim(python, f'exec {sys.executable} "$@"')
        shim("uname", {"linux": "echo Linux", "cross": "echo Darwin", "mingw": "echo MINGW64_NT-10.0-20348"}[platform])
        shim(
            "cargo",
            'case " $* " in\n'
            f'  *" pkgid "*) echo "path+file://{ade}/tauri#ade-tauri@0.1.150" ;;\n'
            '  *) echo "unexpected cargo $*" >&2; exit 1 ;;\n'
            "esac",
        )
        shim("strip", "exit 0")
        if platform == "mingw":
            shim("cygpath", 'echo "$HOME/AppData/Local"')
        shim("7z", f'shift 3; exec {shutil.which("zip", path="/usr/bin:/bin")} -q -X -9 -r "$1" "$2"')

        def payload(dir: Path, names: dict[str, bytes]) -> None:
            for name, data in names.items():
                (dir / name).parent.mkdir(parents=True, exist_ok=True)
                (dir / name).write_bytes(data)

        build = {"CMakeLists.txt": b"x", "include/cef.h": b"x", "Resources/locales/en-US.pak": b"strings"}
        windows = {**build, **{f"Release/{name}": b"x" for name in ("libcef.dll", "chrome_elf.dll", "bootstrap.exe", "bootstrapc.exe", "libcef.lib")}}
        if platform == "linux":
            payload(home / ".cache/tauri-cef" / self.CEF / "linux64", {**build, "Release/libcef.so": b"so", "Release/chrome-sandbox": b"sandbox", "Resources/locales/name with space.pak": b"spaced"})
            payload(ade, {"target/release/ade-tauri": b"linux binary", "tauri/icons/icon.png": b"icon"})
        elif platform == "cross":
            payload(home / "Library/Caches/tauri-cef" / self.CEF / "windows64", windows)
            payload(ade / "target/x86_64-pc-windows-msvc/release", {"ade-tauri.exe": b"windows binary"})
        else:
            payload(home / "AppData/Local/tauri-cef" / self.CEF / "windows64", windows)
            payload(ade / "target/release", {"ade-tauri.exe": b"windows binary"})
        return tree, log

    def package(self, tree: Tree, platform: str, key: bytes | None, script: Path | None = None, trace: bool = False) -> subprocess.CompletedProcess:
        env = {"PATH": str(tree.root / "bin"), "HOME": str(tree.root / "home"), "SHIM_LOG": str(tree.root / "log"), "COPYFILE_DISABLE": "1", "LC_ALL": "C", "SHIM_MARK": "seen by every program"}
        if platform == "mingw":
            env["LOCALAPPDATA"] = "C:\\Users\\runneradmin\\AppData\\Local"
        if key is not None:
            env["ADE_UPDATE_SIGNING_KEY"] = key.decode("ascii")
        args = ["--target", "x86_64-pc-windows-msvc"] if platform == "cross" else []
        bash = ["/bin/bash", "-x"] if trace else ["/bin/bash"]
        return run(*bash, script or tree.root / "ade/scripts/package-tauri.sh", *args, env=env, cwd=tree.root, text=True)

    def leaks(self, log: Path, key: bytes) -> list[str]:
        records = sorted(log.glob("*.env"))
        self.assertTrue(records and all("SHIM_MARK=seen by every program" in record.read_text() for record in records), "the shims record")
        return [record.name for record in records if any(mark in record.read_text() for mark in secret_marks(key))]

    def calls(self, log: Path, name: str) -> list[list[str]]:
        """The arguments of each run of `name`, in the order the runs started."""
        order = log / f"{name}.order"
        pids = order.read_text().split() if order.exists() else []
        return [(log / f"{name}.{pid}.args").read_text().splitlines() for pid in pids]

    def archive_names(self, archive: Path) -> list[str]:
        if archive.suffix == ".zip":
            with zipfile.ZipFile(archive) as opened:
                return sorted(name.rstrip("/") for name in opened.namelist())
        with tarfile.open(archive) as opened:
            return sorted(member.name.rstrip("/") for member in opened.getmembers())

    def test_linux_with_the_key_signs_the_folder_and_only_the_signer_sees_the_key(self) -> None:
        tree, log = self.sandbox("linux")
        result = self.package(tree, "linux", tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        dist = tree.root / "ade/dist/tauri"
        archive = dist / "ADE-linux-x86_64.tar.gz"
        self.assertEqual(
            self.archive_names(archive),
            ["ADE", "ADE/ade-tauri", "ADE/chrome-sandbox", "ADE/icon.png", "ADE/libcef.so", "ADE/locales", "ADE/locales/en-US.pak", "ADE/locales/name with space.pak", "ADE/update-manifest", "ADE/update-manifest.sig"],
        )
        self.assertIn("version 0.1.150\ntarget linux-x86_64\n", (dist / "ADE/update-manifest").read_text())
        self.assertTrue(tree.module.verify_package(archive, "0.1.150", "linux-x86_64", None).startswith("ok   "))
        self.assertIn("download_mb", result.stdout)
        self.assertIn("signed ", result.stdout)
        self.assertIn("ok   ", result.stdout)
        self.assertEqual(self.leaks(log, tree.key), [])
        signer_calls = [call for call in self.calls(log, "python3") if call[:1] != ["-c"]]
        self.assertEqual([call[:2] for call in signer_calls], [["scripts/sign-tauri-update.py", "sign"], ["scripts/sign-tauri-update.py", "verify"]])
        self.assertFalse((dist / "ADE-linux-x86_64.tar.gz.sig").exists(), "only the Windows zip has a detached signature")
        for mark in secret_marks(tree.key):
            self.assertNotIn(mark, result.stdout + result.stderr)

    def test_the_check_would_catch_a_key_left_in_the_environment(self) -> None:
        tree, log = self.sandbox("linux")
        script = tree.root / "ade/scripts/package-tauri.sh"
        text = script.read_text()
        self.assertIn("unset ADE_UPDATE_SIGNING_KEY\n", text)
        leaky = script.with_name("package-tauri-leaky.sh")
        leaky.write_text(text.replace("unset ADE_UPDATE_SIGNING_KEY\n", ":\n"))
        result = self.package(tree, "linux", tree.key, leaky)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(any(name.startswith("cargo.") for name in self.leaks(log, tree.key)), "the key reached cargo")

    def test_a_traced_run_prints_no_key_and_the_check_would_see_one(self) -> None:
        tree, _ = self.sandbox("linux")
        script = tree.root / "ade/scripts/package-tauri.sh"
        result = self.package(tree, "linux", tree.key, trace=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("+ set -euo pipefail", result.stderr, "bash -x traced the start")
        for mark in secret_marks(tree.key):
            self.assertNotIn(mark, result.stdout + result.stderr)
        text = script.read_text()
        self.assertIn("{ set +x; } 2> /dev/null\n", text)
        traced = script.with_name("package-tauri-traced.sh")
        traced.write_text(text.replace("{ set +x; } 2> /dev/null\n", ":\n"))
        leaked = self.package(tree, "linux", tree.key, traced, trace=True)
        self.assertEqual(leaked.returncode, 0, leaked.stderr)
        self.assertTrue(any(mark in leaked.stderr for mark in secret_marks(tree.key)[1:]), "a trace prints the key")

    def test_linux_without_a_key_packages_as_before(self) -> None:
        tree, log = self.sandbox("linux")
        result = self.package(tree, "linux", None)
        self.assertEqual(result.returncode, 0, result.stderr)
        archive = tree.root / "ade/dist/tauri/ADE-linux-x86_64.tar.gz"
        self.assertEqual(
            self.archive_names(archive),
            ["ADE", "ADE/ade-tauri", "ADE/chrome-sandbox", "ADE/icon.png", "ADE/libcef.so", "ADE/locales", "ADE/locales/en-US.pak", "ADE/locales/name with space.pak"],
        )
        self.assertEqual(self.calls(log, "python3"), [], "no Python without a key")
        self.assertEqual(self.calls(log, "cargo"), [], "no version to sign")
        self.assertIn("download_mb", result.stdout)
        with self.assertRaises(tree.module.Refusal):
            tree.module.verify_package(archive, "0.1.150", "linux-x86_64", None)

    def test_cef_is_downloaded_once_and_only_with_its_checksum(self) -> None:
        tree, log = self.sandbox("linux")
        script = tree.root / "ade/scripts/package-tauri.sh"
        archive = tree.root / "ade/dist/tauri/ADE-linux-x86_64.tar.gz"
        cached = tree.root / "home/.cache/tauri-cef" / self.CEF / "linux64"
        with tarfile.open(tree.root / "cef.tar.xz", "w:xz") as download:
            download.add(cached, "cef_binary")
        shutil.rmtree(cached)
        refused = self.package(tree, "linux", None)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("did NOT match", refused.stderr)
        self.assertFalse(cached.exists() or archive.exists())
        checksum = hashlib.sha256((tree.root / "cef.tar.xz").read_bytes()).hexdigest()
        script.write_text(re.sub(r"(?<=fetch_cef linux64 )\w+", checksum, script.read_text()))
        for _ in range(2):
            result = self.package(tree, "linux", None)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("ADE/locales/name with space.pak", self.archive_names(archive))
        self.assertEqual(len(self.calls(log, "curl")), 2, "the refused archive and the kept one")

    def test_a_key_agent_does_not_trust_stops_before_the_archive(self) -> None:
        tree, log = self.sandbox("linux")
        stranger = pem(der_v1(secrets.token_bytes(32)))
        result = self.package(tree, "linux", stranger)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("but Agent trusts", result.stderr)
        dist = tree.root / "ade/dist/tauri"
        self.assertFalse((dist / "ADE-linux-x86_64.tar.gz").exists())
        self.assertFalse((dist / "ADE/update-manifest").exists())
        self.assertEqual(self.leaks(log, stranger), [])
        for mark in secret_marks(stranger):
            self.assertNotIn(mark, result.stdout + result.stderr)

    def test_windows_cross_with_the_key_signs_the_folder_and_the_zip(self) -> None:
        tree, log = self.sandbox("cross")
        result = self.package(tree, "cross", tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        dist = tree.root / "ade/dist/tauri"
        archive = dist / "ADE-windows-x86_64.zip"
        self.assertEqual(
            self.archive_names(archive),
            ["ADE", "ADE/ade-tauri.exe", "ADE/chrome_elf.dll", "ADE/libcef.dll", "ADE/locales", "ADE/locales/en-US.pak", "ADE/update-manifest", "ADE/update-manifest.sig"],
        )
        detached = dist / "ADE-windows-x86_64.zip.sig"
        self.assertTrue(tree.module.verify_package(archive, "0.1.150", "windows-x86_64", detached).endswith("verifies"))
        commands = [call[1] for call in self.calls(log, "python3") if call[:1] != ["-c"]]
        self.assertEqual(commands, ["sign", "verify", "sign-file"])
        self.assertEqual(self.leaks(log, tree.key), [])

    def test_windows_cross_without_a_key_packages_as_before(self) -> None:
        tree, log = self.sandbox("cross")
        result = self.package(tree, "cross", None)
        self.assertEqual(result.returncode, 0, result.stderr)
        dist = tree.root / "ade/dist/tauri"
        self.assertEqual(
            self.archive_names(dist / "ADE-windows-x86_64.zip"),
            ["ADE", "ADE/ade-tauri.exe", "ADE/chrome_elf.dll", "ADE/libcef.dll", "ADE/locales", "ADE/locales/en-US.pak"],
        )
        self.assertFalse((dist / "ADE-windows-x86_64.zip.sig").exists())
        self.assertEqual(self.calls(log, "python3"), [])

    def test_windows_in_git_bash_signs_with_python_where_python3_does_not_run(self) -> None:
        tree, log = self.sandbox("mingw", python="python")
        result = self.package(tree, "mingw", tree.key)
        self.assertEqual(result.returncode, 0, result.stderr)
        dist = tree.root / "ade/dist/tauri"
        detached = dist / "ADE-windows-x86_64.zip.sig"
        self.assertTrue(tree.module.verify_package(dist / "ADE-windows-x86_64.zip", "0.1.150", "windows-x86_64", detached).endswith("verifies"))
        self.assertEqual([call[1] for call in self.calls(log, "python") if call[:1] != ["-c"]], ["sign", "verify", "sign-file"])
        self.assertEqual(self.leaks(log, tree.key), [])


if __name__ == "__main__":
    unittest.main()
