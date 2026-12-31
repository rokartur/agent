import { droppedFiles } from "./ipc";

/** The paths of each drop: off macOS the app hands them out once. */
const asked = new WeakMap<Event, Promise<string[]>>();

export const hasFiles = (event: { dataTransfer: DataTransfer | null }) => !!event.dataTransfer?.types.includes("Files");

/** The full paths of the files and folders of a DOM `drop`, whose own file list has only their names. */
export function droppedPaths(event: Event, ask: () => Promise<string[]> = droppedFiles) {
  let paths = asked.get(event);
  if (!paths) asked.set(event, (paths = ask()));
  return paths;
}

/** The files of a drop, and the names of its folders. A web view lists a folder as a file that cannot be read. */
export function sortDropped({ items }: Pick<DataTransfer, "items">) {
  const files: File[] = [];
  const folders: string[] = [];
  for (const item of items) {
    const entry = item.webkitGetAsEntry?.();
    const file = item.getAsFile();
    if (entry?.isDirectory) folders.push(entry.name);
    else if (file) files.push(file);
  }
  return { files, folders };
}

/** A web view opens a link dropped outside a field, also one dragged from the page itself. */
const isLoneLink = ({ dataTransfer, target }: DragEvent) =>
  !!dataTransfer?.types.includes("text/uri-list") &&
  !(target instanceof Element && target.closest("input, textarea, [contenteditable]"));

/** Files and links dropped where nothing takes them stay outside: a web view would open them in place of the app. */
export function watchFileDrops(target: EventTarget) {
  // Every drop is asked for, as the app would give the paths of a drop nobody took to the next one.
  target.addEventListener("drop", (event) => void (hasFiles(event as DragEvent) && droppedPaths(event)), true);
  const refuse = (raw: Event) => {
    const event = raw as DragEvent;
    if (event.defaultPrevented || !(hasFiles(event) || isLoneLink(event))) return;
    event.preventDefault();
    event.dataTransfer!.dropEffect = "none";
  };
  target.addEventListener("dragover", refuse);
  target.addEventListener("drop", refuse);
}
