import { Button } from "@rokartur/ui/button";
import { indentUnit } from "@codemirror/language";
import { Compartment, EditorState, findClusterBreak, type Text } from "@codemirror/state";
import { EditorView, keymap } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { useContext, useEffect, useRef, useState } from "react";
import { editorAppearance } from "./editor-appearance";
import { recoveryWriter } from "./editor-drafts";
import { openRemoteDraft } from "./file-remote-drafts";
import { languageOf } from "./file-language";
import { editorFind, EditorFindBar, type EditorFind } from "./file-editor-find";
import { FileEvent, useRetry } from "./file-listing";
import { sourceReview } from "./file-comments";
import { FileReview } from "./file-review";
import { fileBlame, formatFile, readEditorDraft, readTextFile, writeTextFile } from "./ipc";

import type { OpenFile } from "./files-tab";
import { useTranslation } from "./internationalization";
import { editorPhrases } from "./text-editor-phrases";

export { flushEditorDrafts, recoveryWriter } from "./editor-drafts";

const AUTOSAVE_MS = 1_000;

/** A source link counts lines and UTF-16 columns from one. Land on the start of the addressed grapheme. */
export function sourcePosition(doc: Text, row: number, column = 1) {
  const line = doc.line(Math.max(1, Math.min(doc.lines, Math.trunc(row) || 1)));
  const offset = Math.max(0, (Math.trunc(column) || 1) - 1);
  if (!offset) return line.from;
  if (offset >= line.length) return line.to;
  return line.from + findClusterBreak(line.text, offset + 1, false);
}

/** A file with a line that starts with a tab goes on with tabs. */
export const indentation = (text: string) => (/^\t/m.test(text) ? indentUnit.of("\t") : []);

/** Where the open file stands against the disk. */
type Status = "saved" | "unsaved" | "conflict";

type HostFile = { text: string; revision: string };
export type RemoteSource = HostFile & {
  scope: string;
  resumeId?: number;
  read: () => Promise<HostFile>;
  write: (revision: string, text: string) => Promise<string>;
};

type OpenEditor = {
  view: EditorView;
  saved: string | null;
  crlf: boolean;
  dirty: boolean;
  saving: Promise<void> | null;
  blocked: boolean;
  loading: boolean;
  copy: ReturnType<typeof recoveryWriter> | ReturnType<typeof openRemoteDraft>["copy"];
  hostRevision?: string;
};

/** What `read` gives while no save runs. An event is not repeated, so a change that met a save must not be dropped. */
export async function readBetweenSaves<T>(open: Pick<OpenEditor, "saving">, read: () => Promise<T>) {
  for (;;) {
    while (open.saving) await open.saving;
    const source = await read();
    if (!open.saving) return source;
  }
}

function contents(open: OpenEditor) {
  const text = open.view.state.doc.toString();
  return open.crlf ? text.replaceAll("\n", "\r\n") : text;
}

/** Session `session`'s file `path` in CodeMirror. Edits save a second after the last key and when the editor loses
 * focus; a save that finds other text on disk stops, and so does a reload over unsaved text: both show the conflict. */
export function FileEditor({
  session,
  file,
  uncommitted = false,
  wrap = true,
  revision,
  remote,
  onClose,
}: {
  session: string;
  file: OpenFile;
  uncommitted?: boolean;
  wrap?: boolean;
  revision: number | string;
  remote?: RemoteSource;
  onClose: () => void;
}) {
  const t = useTranslation();
  const { path } = file;
  const [ready, setReady] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const [status, setStatus] = useState<Status>("saved");
  const [deleted, setDeleted] = useState(false);
  const [recovered, setRecovered] = useState(false);
  const [line, setLine] = useState(1);
  const [attribution, setAttribution] = useState("");
  const [find, setFind] = useState<EditorFind | null>(null);
  const [replacing, setReplacing] = useState(false);
  // A commit leaves the file as it is but not who wrote its lines.
  const event = useContext(FileEvent);
  useEffect(() => {
    let active = true;
    setAttribution("");
    if (remote || !ready || status !== "saved") return;
    // Git cannot attribute a line before its first commit. A project outside
    // Git has no status letters and continues to show just the save state.
    if (uncommitted) {
      setAttribution(t("not committed yet"));
      return;
    }
    const timer = setTimeout(() => {
      void fileBlame(session, path, line)
        .then((blame) => {
          if (active && blame)
            setAttribution(blame.uncommitted ? t("not committed yet") : `${blame.author} · ${blame.summary}`);
        })
        .catch(() => {});
    }, 200);
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [line, path, ready, event, session, status, uncommitted, remote, t]);
  const host = useRef<HTMLDivElement>(null);
  const [error, setError] = useState<string | null>(null);
  const editor = useRef<OpenEditor | null>(null);
  const [wrapping] = useState(() => new Compartment());
  useEffect(() => {
    if (ready) editor.current?.view.dispatch({ effects: wrapping.reconfigure(wrap ? EditorView.lineWrapping : []) });
  }, [ready, wrapping, wrap]);

  const read = async (): Promise<{ text: string | null; revision?: string }> =>
    remote ? remote.read() : { text: await readTextFile(session, path) };

  const save = (): Promise<void> => {
    const open = editor.current;
    if (open?.saving) return open.saving;
    if (!open?.dirty || open.blocked) return Promise.resolve();
    open.saving = commit(open).finally(() => {
      open.saving = null;
    });
    return open.saving;
  };

  const commit = async (open: OpenEditor) => {
    try {
      while (open.dirty && !open.blocked) {
        const text = contents(open);
        await open.copy(text);
        if (contents(open) !== text || open.blocked) continue;
        const committed = await open.copy.commit(text, async (current?: string) => {
          if (remote) {
            if (!open.hostRevision) throw new Error(t("Reload the file from its host before saving."));
            open.hostRevision = await remote.write(open.hostRevision, text);
          } else {
            if (!current) throw new Error(t("The recovery draft changed. Reopen this file before saving."));
            await writeTextFile(session, path, open.saved, text, current);
          }
        });
        if (!committed) continue;
        open.saved = text;
        open.dirty = contents(open) !== text;
        if (!open.dirty) await open.copy(null);
      }
      if (editor.current === open && !open.blocked) {
        setError(null);
        setRecovered(false);
        setStatus(open.dirty ? "unsaved" : "saved");
      }
    } catch (failed) {
      if (editor.current !== open) return;
      open.blocked = true;
      setStatus("conflict");
      setError(String(failed));
    }
  };

  // Only on Mod+S: autosave runs while the user types, and the formatter would move text under the caret.
  const saveAndFormat = async () => {
    const open = editor.current;
    await save();
    if (remote || !open || open.dirty || open.blocked || open.saving) return;
    setError(null);
    let failure = "";
    // Holding `saving` keeps the watcher's reread and the autosave out until the formatted text is in.
    open.saving = formatFile(session, path)
      .then(async (ran) => {
        const disk = ran ? await readTextFile(session, path) : open.saved;
        if (editor.current !== open || disk === null || disk === open.saved) return;
        if (open.dirty) open.saved = disk;
        else showDisk(disk);
      })
      .catch((failed: unknown) => {
        failure = String(failed);
      })
      .finally(() => {
        open.saving = null;
      });
    await open.saving;
    // Keys typed meanwhile win over the formatting.
    await (open.dirty ? save() : reread());
    if (failure && editor.current === open) setError(failure);
  };

  /** Takes the disk's text when the editor holds nothing unsaved; with unsaved text, marks the conflict. */
  const reading = useRef(0);
  const [unread, setUnread] = useState(false);
  const retry = useRetry(unread);
  const reread = async () => {
    const open = editor.current;
    if (!open) return;
    const request = ++reading.current;
    let source: Awaited<ReturnType<typeof read>>;
    try {
      source = await readBetweenSaves(open, read);
    } catch (failure) {
      if (request === reading.current) {
        setError(String(failure));
        setUnread(true);
      }
      return;
    }
    if (request !== reading.current || open !== editor.current) return;
    setUnread(false);
    const disk = source.text;
    setDeleted(disk === null);
    if (disk === null || (disk !== open.saved && open.dirty)) {
      open.blocked = true;
      if (open.dirty) {
        try {
          await open.copy(contents(open));
          if (open === editor.current) setError(null);
        } catch (failure) {
          if (open === editor.current) setError(String(failure));
        }
      }
      if (request !== reading.current || open !== editor.current || !open.blocked) return;
      setStatus("conflict");
      return;
    }
    if (open.blocked) return;
    open.hostRevision = source.revision;
    if (disk === open.saved) return;
    showDisk(disk);
  };

  const showDisk = (disk: string) => {
    const open = editor.current!;
    open.saved = disk;
    open.crlf = disk.includes("\r\n");
    open.loading = true;
    const { doc, selection } = open.view.state;
    const caret = doc.lineAt(selection.main.head);
    const next = open.view.state.toText(disk);
    open.view.dispatch({
      changes: { from: 0, to: doc.length, insert: next },
      selection: { anchor: sourcePosition(next, caret.number, selection.main.head - caret.from + 1) },
    });
    open.loading = false;
    open.dirty = false;
    open.blocked = false;
    setDeleted(false);
    setRecovered(false);
    setError(null);
    setStatus("saved");
  };

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let view: EditorView | undefined;
    let stopAppearance: (() => void) | undefined;
    let volatile: ReturnType<typeof openRemoteDraft> | undefined;
    let gone = false;
    const language = new Compartment();
    setReady(false);
    setError(null);
    setStatus("saved");
    setRecovered(false);
    const initial = remote
      ? Promise.resolve([remote.text, null] as const)
      : Promise.all([readTextFile(session, path), readEditorDraft(session, path)]);
    void initial.then(
      ([text, draft]) => {
        if (gone) return;
        if (text === null && !draft) {
          setError("This file was deleted.");
          return;
        }
        volatile = remote ? openRemoteDraft(remote.scope, save, remote.resumeId) : undefined;
        const copy = volatile?.copy ?? recoveryWriter(session, path, draft);
        const previous = volatile?.text ?? draft?.text ?? null;
        const restore = previous !== null && previous !== text;
        setDeleted(text === null);
        setRecovered(restore);
        if (restore) setStatus("conflict");
        else if (previous !== null) void copy(null).catch((failure: unknown) => !gone && setError(String(failure)));
        const appearance = editorAppearance();
        view = new EditorView({
          parent: host.current!,
          state: EditorState.create({
            doc: previous ?? text ?? "",
            extensions: [
              keymap.of([{ key: "Mod-s", preventDefault: true, run: () => (void saveAndFormat(), true) }]),
              editorFind(setFind),
              basicSetup,
              editorPhrases(),
              appearance.extension,
              wrapping.of(wrap ? EditorView.lineWrapping : []),
              language.of([]),
              indentation(previous ?? text ?? ""),
              EditorView.updateListener.of((update) => {
                if (update.selectionSet || update.docChanged)
                  setLine(update.state.doc.lineAt(update.state.selection.main.head).number);
                const open = editor.current;
                if (!update.docChanged || !open || open.loading || gone) return;
                const next = contents(open);
                open.dirty = next !== open.saved;
                if (!open.blocked) setStatus(open.dirty ? "unsaved" : "saved");
                void open.copy(open.dirty ? next : null).catch((failure: unknown) => {
                  if (!gone) setError(String(failure));
                });
                clearTimeout(timer);
                if (!open.blocked) timer = setTimeout(() => void save(), AUTOSAVE_MS);
              }),
              EditorView.domEventHandlers({ blur: () => void save() }),
            ],
          }),
        });
        stopAppearance = appearance.watch(view);
        editor.current = {
          view,
          saved: text,
          crlf: (previous ?? text ?? "").includes("\r\n"),
          dirty: restore,
          saving: null,
          blocked: restore,
          loading: false,
          copy,
          hostRevision: remote?.revision,
        };
        setReady(true);
        void languageOf(path).then((support) => {
          if (support && !gone) view?.dispatch({ effects: language.reconfigure(support) });
        });
      },
      (failed: unknown) => {
        if (!gone) setError(String(failed));
      },
    );
    // An agent's write shows when the window comes back to the front.
    const focused = () => void reread();
    window.addEventListener("focus", focused);
    return () => {
      gone = true;
      reading.current++;
      clearTimeout(timer);
      stopAppearance?.();
      window.removeEventListener("focus", focused);
      void save().finally(() => {
        volatile?.detach();
        view?.destroy();
      });
      editor.current = null;
    };
    // The editor is made once per file; FilesTab keys it by path.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [session, path, attempt]);

  useEffect(() => {
    if (revision) void reread();
    // Only a new version of the file, or a failed read, schedules this read.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [revision, ready, retry]);

  useEffect(() => {
    const view = editor.current?.view;
    if (!ready || !view || file.line === undefined) return;
    const pos = sourcePosition(view.state.doc, file.line, file.column);
    view.dispatch({ selection: { anchor: pos }, effects: EditorView.scrollIntoView(pos, { y: "center" }) });
    // The dock can focus an empty file search while the editor module loads.
    // Complete a line-link navigation in the editor unless the user has since
    // moved to another tab or started typing a search.
    const frame = requestAnimationFrame(() => {
      const tab = view.dom.closest<HTMLElement>("[data-tab-content]");
      if (!tab || tab.hidden || tab.inert) return;
      const active = document.activeElement;
      const fallback =
        active instanceof HTMLInputElement &&
        !active.value &&
        tab.contains(active) &&
        active.matches("[data-file-explorer] [role=searchbox]");
      if (active === document.body || active?.getAttribute("data-tab") === tab.dataset.tabContent || fallback)
        view.focus();
    });
    return () => cancelAnimationFrame(frame);
  }, [ready, file]);

  return (
    <div className="flex min-h-0 flex-1 flex-col" data-at-line={file.line}>
      {status === "conflict" && (
        <div
          role="alert"
          className="flex flex-none flex-wrap items-center gap-2 border-b border-border px-3 py-1.5 text-xs"
        >
          <span className="flex-1">
            {recovered && t("Recovered an unsaved edit. ")}
            {deleted && t("This file was deleted on disk. ")}
            {error ??
              (!deleted &&
                (recovered
                  ? t("Choose which version to keep.")
                  : remote
                    ? t("The file changed on the host.")
                    : t("The file changed on disk while you were editing. Saving replaces that change.")))}
          </span>
          <Button size="sm" variant="secondary" onClick={() => void keepMine()}>
            {deleted ? t("Restore my version") : t("Save")}
          </Button>
          <Button size="sm" variant="ghost" onClick={() => void takeDisk()}>
            {deleted ? t("Discard and close") : t("Load the file and drop my changes")}
          </Button>
          {remote && (
            <Button size="sm" variant="ghost" onClick={() => void discardRemote()}>
              {t("Discard and close")}
            </Button>
          )}
        </div>
      )}
      {error && status !== "conflict" && (
        <div role="alert" className="flex items-center gap-2 p-3 text-sm text-danger">
          <span className="flex-1">{t(error)}</span>
          {!ready && (
            <Button size="sm" variant="secondary" onClick={() => setAttempt((n) => n + 1)}>
              {t("Retry")}
            </Button>
          )}
        </div>
      )}
      <div ref={host} data-editor={path} className="min-h-0 flex-1 overflow-auto" />
      {find && <EditorFindBar find={find} replacing={replacing} onReplacing={setReplacing} />}
      {ready && (
        <FileReview
          session={session}
          path={path}
          label={t("Comment on selected lines")}
          selection={() => {
            const state = editor.current?.view.state;
            if (!state) return;
            const { anchor, head } = state.selection.main;
            return sourceReview(path, state.doc, anchor, head);
          }}
        >
          <p aria-live="polite" className="flex-none px-1 text-xs text-secondary">
            {status === "saved" ? t("Saved") : status === "unsaved" ? t("Unsaved") : t("Not saved")}
          </p>
          {attribution && (
            <p className="min-w-0 flex-1 truncate text-xs text-muted">
              {t("Line {line}: {attribution}", { line, attribution })}
            </p>
          )}
        </FileReview>
      )}
    </div>
  );

  async function takeDisk() {
    const open = editor.current;
    if (!open) return;
    const editing = open.view.state.doc;
    try {
      const { text: disk, revision: current } = await read();
      if (editor.current !== open || editing !== open.view.state.doc) return;
      if (disk === null && !deleted) {
        setDeleted(true);
        return;
      }
      // Given up from here on: a change on disk that is noticed meanwhile must not keep the edit once more.
      open.dirty = false;
      try {
        await open.copy(null);
      } catch (failure) {
        open.dirty = contents(open) !== open.saved;
        throw failure;
      }
      if (editor.current !== open || editing !== open.view.state.doc) return;
      open.hostRevision = current;
      if (disk !== null) showDisk(disk);
      else {
        open.dirty = false;
        onClose();
      }
    } catch (failure) {
      setError(String(failure));
    }
  }

  async function discardRemote() {
    const open = editor.current;
    if (!remote || !open || open.saving) return;
    open.dirty = false;
    await open.copy(null);
    if (editor.current === open && !open.dirty) onClose();
  }

  async function keepMine() {
    const open = editor.current!;
    try {
      const { text: disk, revision: current } = await read();
      if (editor.current !== open) return;
      if ((disk === null) !== deleted) {
        setDeleted(disk === null);
        setError(t("The file changed on disk again."));
        return;
      }
      open.saved = disk;
      open.hostRevision = current;
    } catch (failure) {
      setError(String(failure));
      return;
    }
    open.dirty = true;
    open.blocked = false;
    setError(null);
    setStatus("unsaved");
    await save();
    if (!open.dirty) setDeleted(false);
  }
}
