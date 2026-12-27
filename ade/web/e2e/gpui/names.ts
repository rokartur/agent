// What the page called an element by a class, a `data-` attribute or a test id, and the id the app gives it, where the
// two differ. A `data-` attribute with a value stands as `data-kind=image`.
export const NAMES: Record<string, string | RegExp> = {
  // The Files tab.
  file: "file-editor",
  "data-file-explorer": "explorer",
  "data-drop-target": "drop-target",
  "data-row": /^row-\d+$/,
  "data-row=0": "row-0",
  "data-row=1800000": "row-1800000",
  "data-row=1999999": "row-1999999",
  "data-item-path=notes.md": "notes.md",
  "data-item-path=sample2.txt": "sample2.txt",
  "data-file-preview=hex": "hex",
  "data-narrating": "narrating",
};
