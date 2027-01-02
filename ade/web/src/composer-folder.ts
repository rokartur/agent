import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useEffect, useRef } from "react";
import { msg, useTranslation } from "./internationalization";
import { pickFolder } from "./project-sources-ipc";

const localOnly = msg("Local folders cannot be attached to a remote thread. Choose a folder on that host instead.");

/** Attach a directory by reference. Do not enumerate its contents into the upload queue. */
export function useComposerFolder(session: string | undefined, remote: boolean, notice: (message: string) => void) {
  const t = useTranslation();
  const prompt = usePromptInput();
  const current = useRef(prompt);
  current.current = prompt;
  const owner = useRef<object | null>(null);
  useEffect(() => {
    owner.current = {};
    return () => {
      owner.current = null;
    };
  }, [session, remote, notice]);

  function append(paths: string[]) {
    if (remote) return notice(localOnly);
    if (current.current.disabled) return;
    if (paths.some((path) => /[\0\r\n]/u.test(path)))
      return notice(msg("This folder name cannot be inserted into a message."));
    const input = current.current;
    const refs = paths.map((path) => "@" + path).join(" ");
    const next = input.text + (input.text && !/\s$/u.test(input.text) ? " " : "") + refs + " ";
    input.setText(next);
    input.setCaret(next.length);
    input.announce(paths.length === 1 ? t("Folder attached.") : t("Folders attached."));
  }

  return { append, choose };

  async function choose() {
    if (remote) return notice(localOnly);
    const token = owner.current;
    try {
      const folder = await pickFolder(null);
      if (!folder || !token || owner.current !== token) return;
      notice("");
      append([folder]);
    } catch {
      if (owner.current === token) notice(msg("Could not open the folder chooser."));
    }
  }
}
