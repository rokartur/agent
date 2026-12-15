import { Button } from "@rokartur/ui/button";
import { languages } from "@codemirror/language-data";
import { LanguageDescription } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { basicSetup } from "codemirror";
import { useEffect, useRef, useState } from "react";
import { readTextFile, writeTextFile } from "./ipc";

const AUTOSAVE_MS = 1_000;

/** Where the open file stands against the disk. */
type Status = "saved" | "unsaved" | "conflict";

/** Session `session`'s file `path` in CodeMirror. Edits save a second after the last key and when the editor loses
 * focus; a save that finds other text on disk stops, and so does a reload over unsaved text: both show the conflict. */
export function FileEditor({ session, path }: { session: string; path: string }) {
  const host = useRef<HTMLDivElement>(null);
  const [status, setStatus] = useState<Status>("saved");
  const [error, setError] = useState<string | null>(null);
  const editor = useRef<{ view: EditorView; saved: string; dirty: boolean } | null>(null);

  const save = async () => {
    const open = editor.current;
    if (!open?.dirty) return;
    const text = open.view.state.doc.toString();
    try {
      await writeTextFile(session, path, open.saved, text);
      open.saved = text;
      open.dirty = open.view.state.doc.toString() !== text;
      setStatus(open.dirty ? "unsaved" : "saved");
    } catch (failed) {
      setStatus("conflict");
      setError(String(failed));
    }
  };

  /** Takes the disk's text when the editor holds nothing unsaved; with unsaved text, marks the conflict. */
  const reread = async () => {
    const open = editor.current;
    if (!open) return;
    const disk = await readTextFile(session, path);
    if (disk === open.saved) return;
    if (open.dirty) setStatus("conflict");
    else showDisk(disk);
  };

  const showDisk = (disk: string) => {
    const open = editor.current!;
    open.saved = disk;
    open.view.dispatch({ changes: { from: 0, to: open.view.state.doc.length, insert: disk } });
    open.dirty = false;
    setError(null);
    setStatus("saved");
  };

  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let view: EditorView | undefined;
    let gone = false;
    const language = new Compartment();
    void readTextFile(session, path).then(
      (text: string) => {
        if (gone) return;
        view = new EditorView({
          parent: host.current!,
          state: EditorState.create({
            doc: text,
            extensions: [
              basicSetup,
              language.of([]),
              EditorView.updateListener.of((update) => {
                if (!update.docChanged || !editor.current) return;
                editor.current.dirty = update.state.doc.toString() !== editor.current.saved;
                setStatus((status) => (status === "conflict" ? status : editor.current!.dirty ? "unsaved" : "saved"));
                clearTimeout(timer);
                timer = setTimeout(() => void save(), AUTOSAVE_MS);
              }),
              EditorView.domEventHandlers({ blur: () => void save() }),
            ],
          }),
        });
        editor.current = { view, saved: text, dirty: false };
        void LanguageDescription.matchFilename(languages, path)
          ?.load()
          .then((support) => view?.dispatch({ effects: language.reconfigure(support) }));
      },
      (failed: unknown) => setError(String(failed)),
    );
    // An agent's write shows when the window comes back to the front.
    const focused = () => void reread();
    window.addEventListener("focus", focused);
    return () => {
      gone = true;
      clearTimeout(timer);
      window.removeEventListener("focus", focused);
      void save().finally(() => view?.destroy());
    };
    // The editor is made once per file; FilesTab keys it by path.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {status === "conflict" && (
        <div role="alert" className="flex flex-none items-center gap-2 bg-surface-raised px-3 py-1 text-xs">
          <span className="flex-1">{error ?? "The file changed on disk while it had unsaved edits."}</span>
          <Button size="sm" variant="secondary" onClick={() => void takeDisk()}>
            Use the disk's version
          </Button>
          <Button size="sm" variant="secondary" onClick={() => void keepMine()}>
            Keep mine
          </Button>
        </div>
      )}
      {error && status !== "conflict" && <p className="p-3 text-sm text-danger">{error}</p>}
      <div ref={host} data-editor={path} className="min-h-0 flex-1 overflow-auto text-[13px]" />
      <p aria-live="polite" className="flex-none px-3 py-0.5 text-xs text-secondary">
        {status === "saved" ? "Saved" : status === "unsaved" ? "Unsaved" : "Not saved: changed on disk"}
      </p>
    </div>
  );

  async function takeDisk() {
    showDisk(await readTextFile(session, path));
  }

  async function keepMine() {
    editor.current!.saved = await readTextFile(session, path);
    editor.current!.dirty = true;
    setError(null);
    setStatus("unsaved");
    await save();
  }
}
