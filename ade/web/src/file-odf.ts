// Adapted from T3 Code Nightly 6517, apps/web/src/components/files/openDocumentEncryption.ts.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { cbc } from "@noble/ciphers/aes.js";
import { sha1 } from "@noble/hashes/legacy.js";
import { sha256 } from "@noble/hashes/sha2.js";
import { pbkdf2 } from "@noble/hashes/pbkdf2.js";
import { Reader, attr, descendants, first } from "./file-document-xml";
import { PreviewError } from "./file-opening-error";

const OFFICE_PREVIEW_MAX_BYTES = 48 << 20;
const manifestAlgorithm = "urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#";

function unsupported(): never {
  throw new PreviewError({ code: "encryption-unsupported" });
}

function invalid(): never {
  throw new PreviewError({ code: "office-invalid" });
}

function decode(value: string | undefined) {
  if (!value || value.length > 512) invalid();
  try {
    return Uint8Array.from(atob(value), (char) => char.charCodeAt(0));
  } catch {
    invalid();
  }
}

async function inflate(compressed: Uint8Array<ArrayBuffer>, size: number) {
  const stream = new Blob([compressed]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
  const reader = stream.getReader();
  const output = new Uint8Array(size);
  let length = 0;
  try {
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      if (length + value.length > size) invalid();
      output.set(value, length);
      length += value.length;
    }
    if (length !== size) invalid();
    return output;
  } finally {
    void reader.cancel().catch(() => undefined);
  }
}

export async function unlockOpenDocument(archive: Map<string, Uint8Array<ArrayBuffer>>, password?: string) {
  const manifest = "META-INF/manifest.xml";
  if (!archive.has(manifest)) return;
  const xml = new Reader(archive).require(manifest);
  const parts = Array.from(descendants(xml, "file-entry")).flatMap((entry) => {
    const encryption = first(entry, "encryption-data");
    if (!encryption) return [];
    const path = attr(entry, "full-path");
    const size = Number(attr(entry, "size"));
    const key = first(encryption, "key-derivation");
    const algorithm = first(encryption, "algorithm");
    const start = first(encryption, "start-key-generation");
    const cipher = attr(algorithm, "algorithm-name");
    const keyBytes =
      Number(/^http:\/\/www\.w3\.org\/2001\/04\/xmlenc#aes(128|192|256)-cbc$/.exec(cipher ?? "")?.[1]) / 8;
    const derivation = attr(key, "key-derivation-name");
    const startName = attr(start, "start-key-generation-name");
    const check = attr(encryption, "checksum-type");
    if (
      !key ||
      !algorithm ||
      !Number.isFinite(keyBytes) ||
      (derivation !== "PBKDF2" && derivation !== manifestAlgorithm + "pbkdf2") ||
      (startName &&
        startName !== "SHA1" &&
        startName !== "http://www.w3.org/2000/09/xmldsig#sha1" &&
        startName !== "http://www.w3.org/2000/09/xmldsig#sha256" &&
        startName !== "http://www.w3.org/2001/04/xmlenc#sha256") ||
      (check !== "SHA1/1K" && check !== manifestAlgorithm + "sha1-1k" && check !== manifestAlgorithm + "sha256-1k")
    )
      unsupported();
    const iterations = Number(attr(key, "iteration-count"));
    if (!Number.isSafeInteger(iterations) || iterations < 1) invalid();
    if (!path || !Number.isSafeInteger(size) || size < 0) invalid();
    return [
      {
        path,
        size,
        iterations,
        keyBytes,
        iv: decode(attr(algorithm, "initialisation-vector")),
        salt: decode(attr(key, "salt")),
        expected: decode(attr(encryption, "checksum")),
        startHash: startName?.endsWith("sha256") ? sha256 : sha1,
        checksum: check.endsWith("sha256-1k") ? sha256 : sha1,
      },
    ];
  });
  if (parts.length === 0) return;
  if (parts.some((part) => part.path === "encrypted-package")) unsupported();
  if (password === undefined) throw new PreviewError({ code: "password-required" });
  const paths = new Set(parts.map((part) => part.path));
  if (paths.size !== parts.length || paths.has(manifest)) invalid();
  let total = parts.reduce((sum, part) => sum + part.size, 0);
  for (const [name, bytes] of archive) if (!paths.has(name)) total += bytes.byteLength;
  const rounds = parts.reduce((sum, part) => sum + part.iterations * Math.ceil(part.keyBytes / 20), 0);
  if (rounds > 4_000_000 || parts.some((part) => part.iterations > 1_000_000))
    throw new PreviewError({ code: "office-decryption-limit" });
  if (
    total > OFFICE_PREVIEW_MAX_BYTES ||
    parts.some((part) => part.size > 16 << 20 || (part.path.toLowerCase().endsWith(".xml") && part.size > 8 << 20))
  )
    throw new PreviewError({ code: "office-too-large-expanded" });
  const utf8 = new TextEncoder().encode(password);
  for (const part of parts) {
    const encrypted = archive.get(part.path);
    if (!encrypted?.length || encrypted.length % 16 !== 0 || part.iv.length !== 16 || part.salt.length > 64) invalid();
    const key = pbkdf2(sha1, part.startHash(utf8), part.salt, {
      c: part.iterations,
      dkLen: part.keyBytes,
    });
    const padded = new Uint8Array(encrypted.length);
    cbc(key, part.iv, { disablePadding: true }).decrypt(encrypted, padded);
    const padding = padded.at(-1)!;
    const compressed = padded.subarray(0, padded.length - padding);
    const hash = part.checksum(compressed.subarray(0, 1024));
    if (
      padding < 1 ||
      padding > 16 ||
      hash.length !== part.expected.length ||
      hash.some((value, index) => value !== part.expected[index])
    )
      throw new PreviewError({ code: "password-incorrect" });
    archive.set(part.path, await inflate(compressed, part.size));
  }
  // Only fully opened packages may bypass readDocument's protected-content guard.
  archive.delete(manifest);
}
