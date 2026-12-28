import { TreeView } from "@rokartur/ui/tree-view";
import { useLayoutEffect, useRef, useState } from "react";
import { fileTree } from "../../src/file-explorer";
import { FileGlyph } from "../../src/file-glyph";
import { Icon } from "../../src/icon";
import "../../src/file-explorer.css";

const nodes = fileTree([
  "src/ui/kit/tree_view.rs", "src/ui/icons.rs", "src/main.rs", "web/index.html", "web/app.tsx", "web/data.json", "web/tool.js", "web/logo.svg", "web/film.mp4", "web/sheet.csv",
  "README.md", "Cargo.toml", "a file with a name too long for the width that the pane has.pdf", "fix.patch",
]);

export default () => {
  const [open, setOpen] = useState(["src/", "web/"]);
  const tree = useRef<HTMLDivElement>(null);
  // The Files pane chooses files, never folders.
  useLayoutEffect(() => tree.current?.querySelectorAll('[role="treeitem"]').forEach((row) => row.setAttribute("aria-selected", "false")));
  return (
    <div ref={tree} style={{ padding: 24 }}>
      <div data-file-explorer="" style={{ width: 260 }}>
        <TreeView
          nodes={nodes}
          expandedIds={open}
          onExpandedChange={setOpen}
          renderItem={(row) => (
            <span className="relative flex min-w-0 items-center gap-1.5">
              {row.node.children ? <Icon name={row.expanded ? "chevron-down" : "chevron-right"} className="size-3.5 shrink-0 text-secondary" /> : <FileGlyph name={row.node.label} />}
              <span className="truncate">{row.node.label}</span>
            </span>
          )}
        />
      </div>
    </div>
  );
};
