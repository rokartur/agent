import { Uint8ArrayReader, Uint8ArrayWriter, ZipWriter } from "@zip.js/zip.js";
import { describe, expect, it, vi, afterEach } from "vitest";
import { readThemes, installThemes, searchThemes } from "./open-vsx";

const extension = {
  publisher: "example",
  name: "ink",
  title: "Ink",
  license: "MIT",
  version: "1.0",
  download: "https://open-vsx.org/api/example/ink/file/a.vsix",
  checksum: "https://open-vsx.org/api/example/ink/file/a.sha256",
};
const signal = new AbortController().signal;

async function archive(themes: unknown[], files: Record<string, string> = {}) {
  const zip = new ZipWriter(new Uint8ArrayWriter(), { useWebWorkers: false });
  const manifest = { ...extension, contributes: { themes } };
  for (const [name, text] of Object.entries({ "package.json": JSON.stringify(manifest), ...files })) {
    await zip.add("extension/" + name, new Uint8ArrayReader(new TextEncoder().encode(text)), { level: 0 });
  }
  return zip.close();
}

describe("Open VSX color collections", () => {
  afterEach(() => vi.unstubAllGlobals());
  it.each(["../outside.json", "a.json"])("refuses escaping or cyclic includes %s", async (include) => {
    const data = await archive([{ path: "a.json" }], { "a.json": JSON.stringify({ include }) });
    await expect(readThemes(data, extension, [], signal)).rejects.toThrow("invalid extension");
  });
  it("checks the digest before looking at an extension", async () => {
    const fetch = vi
      .fn()
      .mockResolvedValueOnce(new Response("0".repeat(64)))
      .mockResolvedValueOnce(new Response("bad archive"));
    vi.stubGlobal("fetch", fetch);
    await expect(installThemes(extension, [], signal)).rejects.toThrow("checksum");
    expect(fetch).toHaveBeenCalledTimes(2);
  });
  it("never fetches third-party URLs supplied by a search result", async () => {
    const fetch = vi
      .fn()
      .mockResolvedValueOnce(new Response(JSON.stringify({ extensions: [{ namespace: "example", name: "ink" }] })))
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            ...extension,
            namespace: "example",
            files: { download: extension.download, sha256: "https://outside.invalid/a" },
          }),
        ),
      );
    vi.stubGlobal("fetch", fetch);
    const rows = await searchThemes("ink", signal);
    await expect(installThemes(rows[0]!, [], signal)).rejects.toThrow("invalid extension");
    expect(fetch).toHaveBeenCalledTimes(2);
  });
});
