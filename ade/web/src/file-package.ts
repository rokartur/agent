import {
  ERR_ENCRYPTED,
  ERR_INVALID_PASSWORD,
  ERR_UNSUPPORTED_ENCRYPTION,
  Uint8ArrayReader,
  ZipReader,
  type FileEntry,
} from "@zip.js/zip.js";
import { isCompoundOfficeFile } from "./file-office-streams";
import { isPreviewError } from "./file-opening-error";

export type ArchiveResult =
  | { state: "ready"; files: Map<string, Uint8Array<ArrayBuffer>> }
  | { state: "locked"; incorrect: boolean }
  | { state: "error"; error: string };

const MAX_PART = 16 << 20;
const MAX_DOCUMENT = 48 << 20;
const MAX_ENTRIES = 8192;
const PART = /\.(?:xml|rels|opf|x?html?|smil|ncx|txt|png|jpe?g|gif|webp|mp3|wav|m4a|ogg|opus|mp4|webm)$/i;
const error = (message: string): ArchiveResult => ({ state: "error", error: message });

function safeName(name: string) {
  return name.length <= 2048 && !/[\0\\:]/.test(name) && name.split("/").every((p) => p && p !== "." && p !== "..");
}

/** Decode the requested ZIP entry, or just document parts. Nothing is written
 * to disk. Check both the directory and the actual bytes emitted by the inflater. */
export async function readPackage(
  bytes: Uint8Array,
  chosen?: string,
  password?: string,
  allParts = false,
): Promise<ArchiveResult> {
  if (bytes.length > 64 << 20) return error("This archive is over 64 MiB. Open it in another app.");
  const zip = new ZipReader(new Uint8ArrayReader(bytes), {
    useWebWorkers: false,
    strictness: "strict",
    checkAmbiguity: true,
  });
  try {
    let count = 0,
      total = 0;
    const entries = new Map<string, FileEntry>();
    for await (const entry of zip.getEntriesGenerator()) {
      if (++count > MAX_ENTRIES) return error("This document contains too many entries.");
      if (entry.directory) continue;
      const name = entry.filename;
      if (!safeName(name) || entries.has(name)) return error("This file has unsafe or ambiguous entry names.");
      // The presence of an LCP license is enough to decline a preview.
      // Do not decompress, log or transfer the license itself.
      if (chosen === undefined && name === "META-INF/license.lcpl")
        return error("This ebook requires a reader that supports its DRM.");
      if (chosen !== undefined ? name !== chosen : !allParts && !PART.test(name)) continue;
      const length = entry.uncompressedSize;
      total += length;
      if (!Number.isSafeInteger(length) || length < 0 || length > MAX_PART || total > MAX_DOCUMENT)
        return error("This document exceeds the safe preview size. Open it in another app.");
      entries.set(name, entry);
    }
    if (!entries.size) return error("No readable document parts were found.");
    if (!password && Array.from(entries.values()).some((entry) => entry.encrypted))
      return { state: "locked", incorrect: false };
    const files = new Map<string, Uint8Array<ArrayBuffer>>();
    for (const [name, entry] of entries) {
      const size = entry.uncompressedSize;
      const data = new Uint8Array(size);
      let offset = 0;
      const writer = new WritableStream<Uint8Array>({
        write(chunk) {
          if (chunk.byteLength > size - offset) throw new Error("Document size mismatch");
          data.set(chunk, offset);
          offset += chunk.byteLength;
        },
      });
      await entry.getData(writer, {
        password: entry.encrypted ? password : undefined,
        useWebWorkers: false,
        checkOverlappingEntry: true,
        checkSignature: true,
        checkAuthenticationCode: true,
        strictness: "strict",
      });
      if (offset !== size) return error("The document is incomplete. Check your copy.");
      files.set(name, data);
    }
    return { state: "ready", files };
  } catch (cause) {
    const reason = cause instanceof Error ? cause.message : "";
    if (reason === ERR_INVALID_PASSWORD || reason === ERR_ENCRYPTED) return { state: "locked", incorrect: !!password };
    if (reason === ERR_UNSUPPORTED_ENCRYPTION)
      return error("This file uses unsupported encryption. Open it in its original app.");
    return error("Could not read the archive. Check the file or open it in another app.");
  } finally {
    await zip.close().catch(() => {});
  }
}

/** One local opening attempt per worker. No password is reused after closing
 * the tab or forwarded to another document, the backend or app storage. */
export async function openDocumentPackage(kind: string, bytes: Uint8Array, password?: string): Promise<ArchiveResult> {
  if (bytes.length > 64 << 20) return error("This document is over 64 MiB. Open it in another app.");
  if (password && password.length > 1024) return error("This password exceeds the safe preview limit.");
  try {
    if (/^(docx|xlsx|pptx)$/.test(kind)) {
      const source =
        bytes.buffer instanceof ArrayBuffer && bytes.byteLength === bytes.buffer.byteLength
          ? bytes.buffer
          : bytes.slice().buffer;
      if (isCompoundOfficeFile(source)) {
        const { decryptOffice } = await import("./file-office");
        return await readPackage(new Uint8Array(decryptOffice(source, password)));
      }
    }
    const odf = /^(odt|ods|odp)$/.test(kind);
    const result = await readPackage(bytes, undefined, password, odf);
    if (odf && result.state === "ready" && result.files.has("META-INF/manifest.xml")) {
      const { unlockOpenDocument } = await import("./file-odf");
      await unlockOpenDocument(result.files, password);
    }
    return result;
  } catch (reason) {
    if (isPreviewError(reason)) {
      switch (reason.code) {
        case "password-required":
          return { state: "locked", incorrect: false };
        case "password-incorrect":
          return { state: "locked", incorrect: true };
        case "encryption-unsupported":
          return error("This file uses unsupported encryption. Open it in its original app.");
        case "office-too-large-expanded":
        case "office-decryption-limit":
          return error("This protected file exceeds the safe preview limit. Open it in its original app.");
      }
    }
    return error("Could not read the document. Check the file or open it in another app.");
  }
}
