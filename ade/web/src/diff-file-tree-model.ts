export type TreeFolder<File> = { path: string; name: string; folders: TreeFolder<File>[]; files: File[] };

/** The folders the files are in; one whose only content is another folder shares its row, as `src/lib`. */
export function fileTree<File extends { path: string }>(files: readonly File[]): TreeFolder<File> {
  const root: TreeFolder<File> = { path: "", name: "", folders: [], files: [] };
  for (const file of files) {
    let at = root;
    for (const name of file.path.split("/").slice(0, -1)) {
      let next = at.folders.find((folder) => folder.name === name);
      if (!next) {
        next = { path: `${at.path}${name}/`, name, folders: [], files: [] };
        at.folders.push(next);
      }
      at = next;
    }
    at.files.push(file);
  }
  root.folders = root.folders.map(joined);
  return root;
}

function joined<File>(folder: TreeFolder<File>): TreeFolder<File> {
  const only = folder.folders[0];
  if (only && folder.folders.length === 1 && !folder.files.length)
    return joined({ ...only, name: `${folder.name}/${only.name}` });
  return { ...folder, folders: folder.folders.map(joined) };
}

export function folderPaths<File>(folder: TreeFolder<File>): string[] {
  return folder.folders.flatMap((each) => [each.path, ...folderPaths(each)]);
}
