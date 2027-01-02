import { parseJsonc, parseThemeImport, type Theme } from "./appearance-themes";
import { msg } from "./internationalization";

const registry = "https://open-vsx.org/api/";
const licenses = new Set([
  "0BSD",
  "Apache-2.0",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "CC0-1.0",
  "ISC",
  "MIT",
  "MPL-2.0",
  "Unlicense",
]);
const fileLimit = 256 * 1024;
const invalid = msg("Open VSX returned invalid extension data.");
const noTheme = msg("This extension has no color theme.");
type Data = Record<string, unknown>;
export type Extension = {
  publisher: string;
  name: string;
  version: string;
  title: string;
  license: string;
  download: string;
  checksum: string;
};
const object = (value: unknown): Data =>
  typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Data) : {};
function id(value: unknown) {
  if (typeof value !== "string" || !/^[a-zA-Z0-9][a-zA-Z0-9._+-]{0,150}$/.test(value)) throw new Error(invalid);
  return value;
}
async function bytes(url: string, limit: number, signal: AbortSignal) {
  if (!url.startsWith(registry) || !new URL(url).href.startsWith(registry)) throw new Error(invalid);
  const response = await fetch(url, {
    credentials: "omit",
    referrerPolicy: "no-referrer",
    signal: AbortSignal.any([signal, AbortSignal.timeout(15000)]),
  });
  if (!response.ok || !response.body) throw new Error(msg("Open VSX did not return the requested file."));
  const output = new Uint8Array(limit);
  const reader = response.body.getReader();
  let length = 0;
  try {
    while (true) {
      const part = await reader.read();
      if (part.done) break;
      if (part.value.length > limit - length) throw new Error(msg("The Open VSX file is too large."));
      output.set(part.value, length);
      length += part.value.length;
    }
  } finally {
    await reader.cancel();
  }
  return output.subarray(0, length);
}
const decode = (data: Uint8Array) => new TextDecoder("utf-8", { fatal: true }).decode(data);
export async function searchThemes(term: string, signal: AbortSignal) {
  const params = new URLSearchParams({
    query: term.trim(),
    category: "Themes",
    size: "16",
    sortBy: "relevance",
    sortOrder: "desc",
  });
  const data = object(JSON.parse(decode(await bytes(registry + "-/search?" + params, 512 * 1024, signal))));
  if (!Array.isArray(data.extensions)) throw new Error(invalid);
  const hits = await Promise.allSettled(
    data.extensions.slice(0, 16).map(async (item: unknown): Promise<Extension | null> => {
      const publisher = id(object(item).namespace),
        name = id(object(item).name);
      const detail = object(
        JSON.parse(decode(await bytes(registry + publisher + "/" + name + "/latest", fileLimit, signal))),
      );
      const files = object(detail.files);
      if (
        detail.name !== name ||
        detail.namespace !== publisher ||
        typeof files.download !== "string" ||
        typeof files.sha256 !== "string"
      )
        throw new Error(invalid);
      if (typeof detail.license !== "string" || !licenses.has(detail.license)) return null;
      return {
        publisher,
        name,
        version: id(detail.version),
        title: typeof detail.displayName === "string" ? detail.displayName.slice(0, 100) : name,
        license: detail.license,
        download: files.download,
        checksum: files.sha256,
      };
    }),
  );
  signal.throwIfAborted();
  if (hits.length && hits.every((hit) => hit.status === "rejected"))
    throw new Error(msg("Could not read the Open VSX results."));
  return hits.flatMap((hit) => (hit.status === "fulfilled" && hit.value ? [hit.value] : []));
}

function resolvePath(base: string, path: unknown) {
  if (typeof path !== "string" || !path || path.length > 1024 || /^[/]|[\\:\0]/.test(path)) throw new Error(invalid);
  const parts = base.split("/").slice(0, -1);
  for (const part of path.split("/")) {
    if (part === "..") {
      if (parts.length <= 1) throw new Error(invalid);
      parts.pop();
    } else if (part && part !== ".") parts.push(part);
  }
  return parts.join("/");
}

// Only read package.json and the JSON color files it references. No scripts, CSS, or archive paths reach disk.
export async function readThemes(data: Uint8Array, extension: Extension, existing: Theme[], signal: AbortSignal) {
  const { ZipReader, Uint8ArrayReader } = await import("@zip.js/zip.js");
  const zip = new ZipReader(new Uint8ArrayReader(data), {
    useWebWorkers: false,
    strictness: "strict",
    checkAmbiguity: true,
  });
  try {
    const files = new Map<string, import("@zip.js/zip.js").FileEntry>();
    let total = 0,
      count = 0;
    for await (const entry of zip.getEntriesGenerator()) {
      if (++count > 5000) throw new Error(invalid);
      if (entry.directory) continue;
      total += entry.uncompressedSize;
      if (
        total > 100 * 1024 * 1024 ||
        entry.uncompressedSize > 200 * entry.compressedSize ||
        entry.encrypted ||
        files.has(entry.filename)
      )
        throw new Error(invalid);
      files.set(entry.filename, entry);
    }
    const cache = new Map<string, Data>();
    async function read(path: string) {
      signal.throwIfAborted();
      const saved = cache.get(path);
      if (saved) return saved;
      const entry = files.get(path);
      if (
        !entry ||
        entry.uncompressedSize > fileLimit ||
        cache.size >= 321 ||
        !path.startsWith("extension/") ||
        !/\.jsonc?$/i.test(path)
      )
        throw new Error(invalid);
      const output = new Uint8Array(entry.uncompressedSize);
      let offset = 0;
      await entry.getData(
        new WritableStream<Uint8Array>({
          write(chunk) {
            if (chunk.length > output.length - offset) throw new Error(invalid);
            output.set(chunk, offset);
            offset += chunk.length;
          },
        }),
        { signal, useWebWorkers: false, checkOverlappingEntry: true, checkSignature: true, strictness: "strict" },
      );
      if (offset !== output.length) throw new Error(invalid);
      const parsed = object(parseJsonc(decode(output)));
      cache.set(path, parsed);
      return parsed;
    }
    const manifest = await read("extension/package.json");
    if (
      manifest.name !== extension.name ||
      manifest.publisher !== extension.publisher ||
      manifest.version !== extension.version ||
      manifest.license !== extension.license ||
      !licenses.has(extension.license)
    )
      throw new Error(invalid);
    const themes = object(manifest.contributes).themes;
    if (!Array.isArray(themes) || !themes.length) throw new Error(noTheme);
    if (themes.length > 40) throw new Error(invalid);
    async function colors(path: string, parents: string[]): Promise<Data> {
      if (parents.includes(path) || parents.length >= 8) throw new Error(invalid);
      const file = await read(path);
      const base: Data =
        file.include === undefined ? {} : await colors(resolvePath(path, file.include), [...parents, path]);
      const tokens = [
        ...(Array.isArray(base.tokenColors) ? base.tokenColors : []),
        ...(Array.isArray(file.tokenColors) ? file.tokenColors : []),
      ];
      if (tokens.length > 2000) throw new Error(invalid);
      return {
        type: file.type ?? base.type,
        colors: { ...object(base.colors), ...object(file.colors) },
        tokenColors: tokens,
      };
    }
    const result: Theme[] = [];
    for (const entry of themes) {
      const row = object(entry);
      const fields = await colors(resolvePath("extension/package.json", row.path), []);
      const type = row.uiTheme === "vs" || row.uiTheme === "hc-light" ? "light" : (fields.type ?? "dark");
      const parsed = parseThemeImport(JSON.stringify({ ...fields, type, name: row.label ?? extension.title }), [
        ...existing,
        ...result,
      ]);
      if (!parsed.ok) throw new Error(parsed.error);
      result.push(...parsed.themes);
    }
    return result;
  } finally {
    await zip.close();
  }
}
export async function installThemes(extension: Extension, existing: Theme[], signal: AbortSignal) {
  const checksum = decode(await bytes(extension.checksum, 1024, signal))
    .trim()
    .split(/\s/)[0]
    ?.toLowerCase();
  if (!checksum || !/^[a-f0-9]{64}$/.test(checksum)) throw new Error(invalid);
  const data = await bytes(extension.download, 20 * 1024 * 1024, signal);
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", data));
  if (Array.from(digest, (b) => b.toString(16).padStart(2, "0")).join("") !== checksum)
    throw new Error(msg("The Open VSX checksum does not match."));
  return readThemes(data, extension, existing, signal);
}
