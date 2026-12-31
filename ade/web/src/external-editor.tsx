// "Open in": T3 Code's OpenInPicker (apps/web/src/components/chat/OpenInPicker.tsx), its favorite editor shortcut
// (`editor.openFavorite`, mod+o) and the file menu of apps/web/src/fileContextMenu.ts. The page names an editor by
// T3's id and a path inside the session's folder; ade/host/src/file_preview.rs finds the program and launches it.
import {
  DropdownMenuPanel,
  DropdownMenuRoot,
  DropdownMenuTrigger,
  type DropdownItem,
} from "@rokartur/ui/dropdown-menu";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useState } from "react";
import { Brand, Icon } from "./icon";
import { titled } from "./key-title";
import { useKeys } from "./keys";
import { externalEditors, openInEditor, type EditorsInfo, type RevealKind } from "./file-preview-ipc";
import { useTranslation } from "./internationalization";

/** T3 Code's `EDITORS` (packages/contracts/src/editor.ts), in its order. */
export const EDITORS = [
  { id: "cursor", label: "Cursor" },
  { id: "trae", label: "Trae" },
  { id: "kiro", label: "Kiro" },
  { id: "vscode", label: "VS Code" },
  { id: "vscode-insiders", label: "VS Code Insiders" },
  { id: "vscodium", label: "VSCodium" },
  { id: "zed", label: "Zed" },
  { id: "antigravity", label: "Antigravity" },
  { id: "idea", label: "IntelliJ IDEA" },
  { id: "aqua", label: "Aqua" },
  { id: "clion", label: "CLion" },
  { id: "datagrip", label: "DataGrip" },
  { id: "dataspell", label: "DataSpell" },
  { id: "goland", label: "GoLand" },
  { id: "phpstorm", label: "PhpStorm" },
  { id: "pycharm", label: "PyCharm" },
  { id: "rider", label: "Rider" },
  { id: "rubymine", label: "RubyMine" },
  { id: "rustrover", label: "RustRover" },
  { id: "webstorm", label: "WebStorm" },
  { id: "file-manager", label: "File Manager" },
  { id: "devin", label: "Devin" },
] as const;

export type EditorId = (typeof EDITORS)[number]["id"];

/** Match the schemes supported by the host-aware launcher in file_preview/remote.rs. */
export function remoteEditors(info: EditorsInfo): EditorsInfo {
  const localOnly = new Set(["trae", "kiro", "antigravity", "file-manager", "devin"]);
  return { ...info, reveal: null, editors: info.editors.filter((id) => !localOnly.has(id)) };
}

const PREFERRED_KEY = "ade.preferredEditor";

type Storage = Pick<globalThis.Storage, "getItem" | "setItem">;

function storage(): Storage | null {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
}

/** The file manager's own name, like T3's `getLocalFileManagerName`. */
function fileManagerName(platform: string) {
  return platform === "macos" ? "Finder" : platform === "windows" ? "File Explorer" : "Files";
}

export function editorLabel(id: string, platform: string) {
  if (id === "file-manager") return fileManagerName(platform);
  return EDITORS.find((editor) => editor.id === id)?.label ?? "Editor";
}

/** T3's `revealInFileExplorerLabelForKind`. */
export function revealLabel(kind: RevealKind) {
  return kind === "finder"
    ? "Reveal in Finder"
    : kind === "file-explorer"
      ? "Reveal in File Explorer"
      : "Reveal in Files";
}

export type OpenInOption = { id: EditorId; label: string };

/** The installed editors in T3's order, each with the name the picker shows. */
export function openInOptions(info: EditorsInfo): OpenInOption[] {
  return EDITORS.filter((editor) => info.editors.includes(editor.id)).map((editor) => ({
    id: editor.id,
    label: editorLabel(editor.id, info.platform),
  }));
}

/** The remembered favorite while it is installed, else the first installed editor (T3's `usePreferredEditor`). */
export function preferredEditor(installed: readonly string[], store: Storage | null = storage()): EditorId | null {
  let saved: string | null = null;
  try {
    saved = store?.getItem(PREFERRED_KEY) ?? null;
  } catch {
    saved = null;
  }
  const ordered = EDITORS.filter((editor) => installed.includes(editor.id));
  return ordered.find((editor) => editor.id === saved)?.id ?? ordered[0]?.id ?? null;
}

export function setPreferredEditor(id: EditorId, store: Storage | null = storage()) {
  try {
    store?.setItem(PREFERRED_KEY, id);
  } catch {
    // A full or blocked storage only forgets the choice.
  }
}

export type FileMenuAction = "open" | "reveal-in-folder" | `editor:${EditorId}`;
export type FileMenuItem = { id: FileMenuAction; label: string; disabled?: boolean };

/** T3's `buildFileContextMenuItems`: Open, Reveal, then every editor but the file manager. Open is disabled for an
 * item the default app would run (Rust refuses it anyway). */
export function fileMenuItems(info: EditorsInfo, target?: { executable?: boolean }): FileMenuItem[] {
  const items: FileMenuItem[] = [];
  if (info.editors.includes("file-manager"))
    items.push({ id: "open", label: "Open", disabled: target?.executable === true });
  if (info.reveal && info.editors.includes("file-manager"))
    items.push({ id: "reveal-in-folder", label: revealLabel(info.reveal) });
  for (const option of openInOptions(info))
    if (option.id !== "file-manager") items.push({ id: `editor:${option.id}`, label: option.label });
  return items.map((item) => (item.disabled ? item : { id: item.id, label: item.label }));
}

/** A launcher error, `code: message` from Rust; anything else is a failed start. */
export function editorError(error: unknown): { code: string; message: string } {
  const text = String(error instanceof Error ? error.message : error);
  const match = /^([a-z-]+): (.*)$/s.exec(text);
  return match ? { code: match[1]!, message: match[2]! } : { code: "spawn-failed", message: text };
}

const FAILURE_TITLES: Record<string, string> = {
  "command-not-found": "is not installed",
  "unsupported-target": "cannot open a path containing line breaks or double quotes",
  "reveal-target-missing": "No file or folder exists there",
  "refused-executable": "Opening this would run a program. Reveal it or open it in an editor instead",
};

/** What to tell the user when opening failed. */
export function failureText(error: unknown, editor: string, platform: string) {
  const { code, message } = editorError(error);
  const label = editorLabel(editor, platform);
  const reason = FAILURE_TITLES[code];
  if (code === "command-not-found") return `Could not open in ${label}: ${label} ${reason}.`;
  if (reason) return `Could not open in ${label}: ${reason}.`;
  return `Could not open in ${label}: ${message}`;
}

/** The editors on this computer; found once, again only on `refresh`. */
export function useEditors(remote = false) {
  return useQuery({
    queryKey: ["external-editors"],
    queryFn: () => externalEditors(false),
    select: remote ? remoteEditors : undefined,
    staleTime: Infinity,
    retry: false,
  });
}

export type OpenRequest = {
  session: string;
  path?: string;
  line?: number;
  column?: number;
  editor: EditorId;
  reveal?: boolean;
};

export async function openWith({ session, path = "", line, column, editor, reveal = false }: OpenRequest) {
  await openInEditor(session, { path, editor, line: line ?? null, column: column ?? null, reveal });
}

/** `mod+o`: the favorite editor opens `path` (the session's folder without one). False when none is installed. */
export async function openFavoriteEditor(
  session: string,
  path?: string,
  line?: number,
  column?: number,
  remote = false,
) {
  const installed = await externalEditors(false);
  const info = remote ? remoteEditors(installed) : installed;
  const editor = preferredEditor(info.editors);
  if (!editor) return false;
  await openWith({ session, path, line, column, editor });
  return true;
}

/** A file's menu action, as T3's `useFileContextMenu().activate`. */
export async function runFileMenuAction(session: string, action: FileMenuAction, path: string) {
  if (action === "open") return openWith({ session, path, editor: "file-manager" });
  if (action === "reveal-in-folder") return openWith({ session, path, editor: "file-manager", reveal: true });
  return openWith({ session, path, editor: action.slice("editor:".length) as EditorId });
}

function EditorGlyph({ id, className }: { id: string; className?: string }) {
  // Only Cursor's mark ships with Agent (ade/assets/brands); the others use the generic glyph, like T3 without icons.
  if (id === "cursor") return <Brand name="cursor" className={className} />;
  return <Icon name={id === "file-manager" ? "folder-open" : "external-link"} className={className} />;
}

const ROW =
  "flex h-8 min-w-0 items-center gap-2.5 rounded-lg px-2.5 text-left text-[13px] font-medium text-foreground/80";
const HOVER = "hover:bg-black/[0.035] dark:hover:bg-white/[0.08]";

/** T3's OpenInPicker. `panel` (default): the split row of the thread details panel, "Open in VS Code" and a chevron
 * that chooses the editor; `toolbar`: a compact "Open" button and chevron. Without `path` it opens the session's
 * folder. */
export function OpenInPicker({
  session,
  path,
  line,
  column,
  remote = false,
  blockDefaultApp = false,
  displayMode = "panel",
}: {
  session: string;
  path?: string;
  line?: number;
  column?: number;
  remote?: boolean;
  blockDefaultApp?: boolean;
  displayMode?: "panel" | "toolbar";
}) {
  const t = useTranslation();
  const editors = useEditors(remote);
  const favoriteKey = useKeys().get("ade::OpenFavoriteEditor");
  const [error, setError] = useState("");
  const [favorite, setFavorite] = useState<EditorId | null>(null);
  const info = editors.data;
  const options = info ? openInOptions(info) : [];
  const current =
    favorite && options.some((option) => option.id === favorite)
      ? favorite
      : info
        ? preferredEditor(info.editors)
        : null;
  const primary = options.find((option) => option.id === current) ?? null;
  const platform = info?.platform ?? "macos";
  const open = (editor: EditorId) => {
    setError("");
    setPreferredEditor(editor);
    setFavorite(editor);
    openWith({ session, path, line, column, editor }).catch((failure) =>
      setError(failureText(failure, editor, platform)),
    );
  };
  const items: DropdownItem[] =
    options.length === 0
      ? [{ label: editors.isError ? t("Could not look for editors") : t("No installed editors found"), disabled: true }]
      : options.map((option) => ({
          label: option.label,
          icon: <EditorGlyph id={option.id} />,
          disabled: option.id === "file-manager" && blockDefaultApp,
          onSelect: () => open(option.id),
        }));
  const panel = displayMode === "panel";
  const label = panel ? (primary ? `Open in ${primary.label}` : t("Open in editor")) : t("Open");
  return (
    <div className="min-w-0">
      <div
        role="group"
        aria-label={t("Open in editor")}
        className={cn(
          "group/details-split flex items-center rounded-lg",
          panel ? cn("w-full", HOVER) : "h-6 w-[50px] border border-border",
          "has-[[data-popup-open]]:bg-black/[0.035] dark:has-[[data-popup-open]]:bg-white/[0.08]",
        )}
      >
        <button
          type="button"
          aria-label={panel ? label : t("Open in preferred editor")}
          title={titled(primary ? "Open in " + primary.label : label, favoriteKey)}
          data-open-favorite-editor=""
          disabled={!primary || (primary.id === "file-manager" && blockDefaultApp)}
          onClick={() => primary && open(primary.id)}
          className={cn(ROW, "flex-1 rounded-e-none disabled:opacity-50", panel ? HOVER : "h-6 justify-center px-0")}
        >
          <EditorGlyph id={primary?.id ?? ""} className="size-4 shrink-0 text-secondary" />
          {panel && <span className="min-w-0 truncate">{label}</span>}
        </button>
        <span
          aria-hidden
          className="h-4 w-px shrink-0 bg-transparent group-hover/details-split:bg-border/65 group-has-[[data-popup-open]]/details-split:bg-border/65"
        />
        <DropdownMenuRoot>
          <DropdownMenuTrigger
            label={t("Choose editor")}
            aria-label={t("Choose editor")}
            className={cn(
              "flex items-center justify-center self-stretch rounded-s-none rounded-e-lg border-0 bg-transparent p-0 dark:bg-transparent",
              panel ? "min-h-8 w-8" : "min-h-0! w-6",
              HOVER,
            )}
          >
            <Icon name="chevron-down" className="size-4 text-secondary" />
          </DropdownMenuTrigger>
          <DropdownMenuPanel items={items} className="max-h-(--available-height) overflow-y-auto" />
        </DropdownMenuRoot>
      </div>
      {error && (
        <p role="alert" className="px-2.5 pt-1 text-xs text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
