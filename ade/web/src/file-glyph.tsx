// The file type mapping and colors follow T3 Code Nightly 6517,
// packages/shared/src/fileTreeIcons.ts (MIT, public/licenses/t3-code-MIT.txt).
import { surface } from "virtual:icons";

const blue = "light-dark(#1a85d4, #69b1ff)";
const green = "light-dark(#199f43, #5ecc71)";
const orange = "light-dark(#d47628, #ffa359)";
const formats = new Map<string, { icon: string; color: string }>();
for (const [extensions, icon, color] of [
  ["pdf", surface["file-type"], "light-dark(#d52c36, #ff6762)"],
  ["doc docx odt rtf", surface["file-text"], blue],
  ["xls xlsx ods csv tsv", surface["file-spreadsheet"], green],
  ["ppt pptx odp", surface["presentation"], orange],
  ["epub", surface["book-open"], "light-dark(#693acf, #9d6afb)"],
  ["xml", surface["code-xml"], orange],
  ["diff patch", surface["diff"], green],
  ["mp4 m4v webm mov ogv avi mkv", surface["film"], "#a631be"],
] as const)
  for (const ext of extensions.split(" ")) formats.set(ext, { icon, color });

const badges = new Map<string, [string, string]>([
  ["ts", ["TS", blue]],
  ["tsx", ["TS", blue]],
  ["js", ["JS", "light-dark(#d4a20c, #e1b645)"]],
  ["jsx", ["JS", "light-dark(#d4a20c, #e1b645)"]],
  ["md", ["M↓", green]],
  ["mdx", ["M↓", green]],
  ["html", ["#", orange]],
  ["htm", ["#", orange]],
]);

export function FileGlyph({ name }: { name: string }) {
  const ext = name.split(".").at(-1)?.toLowerCase() ?? "";
  const badge = badges.get(ext);
  if (badge) {
    const [label, color] = badge;
    return (
      <span
        aria-hidden
        className="grid size-3.5 shrink-0 place-items-center rounded-sm text-[9px] leading-none font-semibold"
        style={{
          color,
          backgroundColor: label === "M↓" ? undefined : "color-mix(in srgb, currentColor 20%, transparent)",
          fontSize: label === "#" ? "13px" : undefined,
        }}
      >
        {label}
      </span>
    );
  }
  if (ext === "svg")
    return (
      <span aria-hidden className="relative inline-block size-3.5 shrink-0" style={{ color: orange }}>
        <span className="absolute left-0 top-0 size-2.5 rounded-full bg-current opacity-50" />
        <span className="absolute bottom-0 right-0 size-2.5 rounded-[2px] bg-current outline outline-[var(--background)]" />
      </span>
    );
  const format = formats.get(ext);
  return (
    <span
      aria-hidden
      className="inline-block size-3.5 shrink-0 bg-current text-secondary"
      style={{
        maskImage: 'url("' + (format?.icon ?? surface["file-text"]) + '")',
        maskSize: "100% 100%",
        color: format?.color,
      }}
    />
  );
}
