// The editors' own marks, from T3 Code (apps/web/src/components/Icons.tsx and JetBrainsIcons.tsx). Copyright (c) 2026
// T3 Tools Inc. MIT license in ade/assets/brands/editors/LICENSE; each mark belongs to its editor's maker.
import { cn } from "cn";
import { Brand, Glyph, Icon } from "./icon";

const files = import.meta.glob<string>("../../assets/brands/editors/*.svg", {
  eager: true,
  query: "?url",
  import: "default",
});
/** Marks of one color, which take the text's like T3's `currentColor`. */
const PLAIN = new Set(["trae", "devin", "zed"]);
const FILE_MANAGERS: Partial<Record<string, string>> = { macos: "finder", windows: "file-explorer" };

export function EditorMark({ id, platform, className }: { id: string; platform: string; className?: string }) {
  if (id === "cursor") return <Brand name="cursor" className={cn("text-foreground", className)} />;
  const name = id === "file-manager" ? FILE_MANAGERS[platform] : id;
  const url = files[`../../assets/brands/editors/${name}.svg`];
  if (!url)
    return <Icon name={id === "file-manager" ? "folder" : "external-link"} className={cn("text-muted", className)} />;
  if (PLAIN.has(id)) return <Glyph url={url} className={cn("text-foreground", className)} />;
  return <img src={url} alt="" draggable={false} className={cn("size-4 shrink-0", className)} />;
}
