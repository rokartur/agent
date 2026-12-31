const MAX = 16 * 1024 * 1024;

/** The file as text, or null when it is none. */
export async function readableText(file: Blob): Promise<{ text: string } | null> {
  if (file.size > MAX) return null;
  try {
    const text = new TextDecoder("utf-8", { fatal: true }).decode(await file.arrayBuffer());
    return text.includes("\0") ? null : { text };
  } catch {
    // Not UTF-8, or the file is gone from the disk.
    return null;
  }
}
