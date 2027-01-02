// The marks of Git, its hosts and the issue trackers, from T3 Code (packages/source-control-*/src/shared/icon.ts and
// apps/web/src/components/Icons.tsx). Copyright (c) 2026 T3 Tools Inc. License in ade/assets/brands/hosts/LICENSE;
// each mark belongs to its maker.
import { cn } from "cn";
import type { Provider } from "./forge-ipc";
import { Glyph } from "./icon";

const files = import.meta.glob<string>("../../assets/brands/hosts/*.svg", {
  eager: true,
  query: "?url",
  import: "default",
});
/** Marks of one color, which take the text's like T3's `currentColor`. */
const PLAIN = new Set(["github", "cursor-origin", "tanstack-source", "linear", "jira"]);

export type HostMarkName = Provider | "git" | "linear" | "jira";

export function HostMark({ name, className }: { name: HostMarkName; className?: string }) {
  const url = files[`../../assets/brands/hosts/${name === "bitbucket-data-center" ? "bitbucket" : name}.svg`]!;
  if (PLAIN.has(name)) return <Glyph url={url} className={className} />;
  return <img src={url} alt="" draggable={false} className={cn("size-4 shrink-0", className)} />;
}
