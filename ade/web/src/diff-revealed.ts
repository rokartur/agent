import type { DiffFile, ReviewFile } from "@rokartur/ui/diff-review";
import { useMemo, useState } from "react";
import { notify } from "./add-project-toasts";
import { errorText } from "./desktop-ipc";
import { fits, reveal, textLines, widenPatch, type Context, type Reveal } from "./diff-context";
import { useTranslation } from "./internationalization";

/** The files of a diff with the unchanged lines the user asked for, read from disk on the first press. A file whose
 * patch changes starts anew. */
export function useRevealedLines(files: DiffFile[], read: ((path: string) => Promise<string | null>) | undefined) {
  const t = useTranslation();
  const [revealed, setRevealed] = useState<ReadonlyMap<string, { patch: string; context: Context }>>(new Map());
  const contexts = useMemo(() => {
    const contexts = new Map<string, Context>();
    for (const { path, patch } of files) {
      const found = revealed.get(path);
      if (found && found.patch === patch) contexts.set(path, found.context);
    }
    return contexts;
  }, [files, revealed]);
  const shown = useMemo(
    () =>
      files.map((file) => {
        const context = contexts.get(file.path);
        return context && file.patch ? { ...file, patch: widenPatch(file.patch, context) } : file;
      }),
    [files, contexts],
  );
  const gaps = useMemo(() => {
    if (!read) return;
    const press = async ({ path, hunks }: ReviewFile, index: number, how: Reveal) => {
      const patch = files.find((file) => file.path === path)!.patch!;
      try {
        const context = contexts.get(path) ?? { lines: textLines((await read(path)) ?? ""), gaps: new Map() };
        if (!fits(hunks, context.lines)) throw new Error(t("The file has changed since. Refresh the diff."));
        setRevealed((old) => new Map(old).set(path, { patch, context: reveal(context, hunks, index, how) }));
      } catch (error) {
        notify({ type: "error", title: t("Could not show the unchanged lines."), description: errorText(error) });
      }
    };
    return { total: (file: ReviewFile) => contexts.get(file.path)?.lines.length, reveal: press };
  }, [files, contexts, read, t]);
  return { files: shown, gaps };
}
