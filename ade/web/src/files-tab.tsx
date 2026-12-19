import { TreeView, TreeViewItem, type TreeNode } from "@rokartur/ui/tree-view";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useState } from "react";
import { FileEditor } from "./file-editor";
import { IconButton } from "./icon";
import { readImageFile, sessionListing, watchFiles, type SessionInfo } from "./ipc";

/** The files tab: the session folder's files as a tree with their git status; a picked file opens in the editor. */
/** A file quick open asks this tab to show; a new request object opens it again. */
export type OpenFile = { path: string; line?: number };

export function FilesTab({
  session,
  request,
  visible,
}: {
  session: SessionInfo;
  request?: OpenFile;
  visible: boolean;
}) {
  const listing = useQuery({
    queryKey: ["listing", session.id],
    queryFn: () => sessionListing(session.id),
    enabled: visible,
    retry: false,
  });
  const client = useQueryClient();
  const [open, setOpen] = useState<OpenFile | null>(request ?? null);
  const [taken, setTaken] = useState(request);
  if (request !== taken) {
    setTaken(request);
    if (request) setOpen(request);
  }
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (!visible || listing.isError) return;
    // A hidden editor can miss changes while its root has no listeners.
    setRevision((n) => n + 1);
    return watchFiles(session.id, () => {
      setRevision((n) => n + 1);
      void client.invalidateQueries({ queryKey: ["listing", session.id] });
    });
  }, [session.id, client, visible, listing.isError]);
  const nodes = useMemo(() => fileTree(listing.data?.paths ?? []), [listing.data?.paths]);
  if (!open && listing.isError) return <p className="p-4 text-sm text-danger">{String(listing.error)}</p>;
  if (open)
    return (
      <div className="flex h-full flex-col">
        <div className="flex flex-none items-center gap-1 border-b border-border-subtle px-1 py-0.5">
          <IconButton label="Back to the files" icon="chevron-left" onClick={() => setOpen(null)} />
          <span className="truncate font-mono text-xs">{open.path}</span>
        </div>
        {/\.(?:png|jpe?g|gif|webp|bmp|ico|svg)$/i.test(open.path) ? (
          <ImagePreview session={session.id} path={open.path} revision={revision} />
        ) : (
          <FileEditor
            key={open.path}
            session={session.id}
            file={open}
            revision={revision}
            onClose={() => setOpen(null)}
          />
        )}
      </div>
    );
  const changes = listing.data?.changes ?? {};
  return (
    <div className="h-full overflow-y-auto p-1">
      <TreeView
        nodes={nodes}
        aria-label="Files"
        onSelect={(node) => {
          if (!node.children) setOpen({ path: node.id });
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

function ImagePreview({ session, path, revision }: { session: string; path: string; revision: number }) {
  const { data, error, refetch } = useQuery({
    queryKey: ["file-image", session, path],
    queryFn: () => readImageFile(session, path),
    retry: false,
    gcTime: 0,
  });
  useEffect(() => {
    if (revision) void refetch();
  }, [revision, refetch]);
  if (error) return <p role="alert">{String(error)}</p>;
  return data && <img className="min-h-0 flex-1 object-contain p-2" src={data} alt={path} />;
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
