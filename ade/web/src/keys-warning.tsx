// T3 Code's KeybindingsConfigWarning (`apps/web/src/components/KeybindingsUpdateToast.tsx` and its logic at 3f4e5a2):
// when keybindings.json cannot be used as written, a toast says why and opens the file. Once per distinct problem, so
// a reload of the same file says nothing again, and never a toast for a file that is fine.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useEffect, useRef } from "react";
import { notify } from "./add-project-toasts";
import { useTranslation } from "./internationalization";
import { useKeyState } from "./keys";
import { openKeyFile } from "./keys-file";
import type { KeyIssue } from "./keys-rules";

/** The problem to warn of now, or null: none, or the one already warned of. */
export function warningFor(issues: readonly KeyIssue[], warned: string | null) {
  const message = issues[0]?.message ?? null;
  return { message, warn: message !== null && message !== warned };
}

/** Why a call failed, in the words the app sent. */
export function failureText(failure: unknown) {
  return failure instanceof Error ? failure.message : typeof failure === "string" ? failure : "";
}

/** Opens keybindings.json, and says so in a toast when it cannot. */
export function openKeyFileOrWarn() {
  openKeyFile().catch((failure: unknown) =>
    notify({
      type: "error",
      title: "Unable to open keybindings file",
      description: failureText(failure) || "The keybindings file was not opened.",
    }),
  );
}

/** Warns of a keybindings.json the window cannot use as written, with a way to open it. Mount once per window. */
export function useKeybindingsWarning() {
  const t = useTranslation();
  const { issues } = useKeyState();
  const warned = useRef<string | null>(null);
  useEffect(() => {
    const { message, warn } = warningFor(issues, warned.current);
    warned.current = message;
    if (!warn || message === null) return;
    notify({
      id: "keybindings-config",
      type: "warning",
      title: "Invalid keybindings configuration",
      description: message,
      action: { label: t("Open keybindings.json"), onClick: openKeyFileOrWarn },
    });
  }, [issues, t]);
}
