import { TreeView, TreeViewItem, type TreeNode } from "@rokartur/ui/tree-view";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { FileEditor } from "./file-editor";
import { IconButton } from "./icon";
import { sessionListing, type SessionInfo } from "./ipc";
import { onRecords } from "./live";

/** The files tab: the session folder's files as a tree with their git status; a picked file opens in the editor. */
/** A file quick open asks this tab to show; a new request object opens it again. */
export type OpenFile = { path: string };

export function FilesTab({ session, request }: { session: SessionInfo; request?: OpenFile }) {
  const listing = useQuery({ queryKey: ["listing", session.id], queryFn: () => sessionListing(session.id) });
  const client = useQueryClient();
  const [open, setOpen] = useState<string | null>(request?.path ?? null);
  const [taken, setTaken] = useState(request);
  if (request !== taken) {
    setTaken(request);
    if (request) setOpen(request.path);
  }
  // shortcut: the listing reads again when a turn ends or the window gets focus, not on each write (mechanic 14's
  // watcher); a shell's writes show on the next focus.
  useEffect(
    () =>
      onRecords(session.id, (batch) => {
        if (batch.some(({ event }) => event.type === "turn_end"))
          void client.invalidateQueries({ queryKey: ["listing", session.id] });
      }),
    [session.id, client],
  );
  const nodes = useMemo(() => fileTree(listing.data?.paths ?? []), [listing.data?.paths]);
  if (listing.isError) return <p className="p-4 text-sm text-danger">{String(listing.error)}</p>;
  if (open)
    return (
      <div className="flex h-full flex-col">
        <div className="flex flex-none items-center gap-1 border-b border-border-subtle px-1 py-0.5">
          <IconButton label="Back to the files" icon="chevron-left" onClick={() => setOpen(null)} />
          <span className="truncate font-mono text-xs">{open}</span>
        </div>
        <FileEditor key={open} session={session.id} path={open} />
      </div>
    );
  const changes = listing.data?.changes ?? {};
  return (
    <div className="h-full overflow-y-auto p-1">
      <TreeView
        nodes={nodes}
        aria-label="Files"
        onSelect={(node) => {
          if (!node.children) setOpen(node.id);
        }}
        renderItem={(row) => (
          <TreeViewItem {...row}>
            {row.node.label}
            {changes[row.node.id] && (
              <span className="ml-auto pr-2 font-mono text-xs text-secondary">{changes[row.node.id]}</span>
            )}
          </TreeViewItem>
        )}
      />
      {listing.data && nodes.length === 0 && <p className="p-3 text-sm text-secondary">No files.</p>}
    </div>
  );
}

type Folder = { folders: Map<string, Folder>; files: string[] };

/** `paths` as nested nodes, folders first, each level by name; a folder's id ends in `/`. */
export function fileTree(paths: string[]) {
  const root: Folder = { folders: new Map(), files: [] };
  for (const path of paths) {
    const parts = path.split("/");
    const file = parts.pop()!;
    let folder = root;
    for (const part of parts) {
      let inner = folder.folders.get(part);
      if (!inner) folder.folders.set(part, (inner = { folders: new Map(), files: [] }));
      folder = inner;
    }
    folder.files.push(file);
  }
  return nodesOf(root, "");
}

function nodesOf(folder: Folder, prefix: string): TreeNode[] {
  const nodes: TreeNode[] = [];
  for (const name of [...folder.folders.keys()].sort()) {
    const id = `${prefix}${name}/`;
    nodes.push({ id, label: name, children: nodesOf(folder.folders.get(name)!, id) });
  }
  for (const name of folder.files.sort()) nodes.push({ id: `${prefix}${name}`, label: name });
  return nodes;
}
