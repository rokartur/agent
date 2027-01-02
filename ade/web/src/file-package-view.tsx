import { useEffect, useRef, useState } from "react";
import type { PackageMessage, PackageState } from "./file-package.worker";
import { Sheets } from "./file-package-grid";
import { Pages } from "./file-package-pages";
import { Unlock, type Password } from "./file-password";
import { ArchiveEntryPreview } from "./file-archive";
import { msg, useTranslation } from "./internationalization";

type State = Exclude<PackageState, { state: "locked" }> | { state: "locked"; lock: Password };

export default function PackagePreview({ path, entry, bytes }: { path: string; entry?: string; bytes: Uint8Array }) {
  const t = useTranslation();
  const [state, setState] = useState<State>();
  const worker = useRef<Worker | null>(null);
  useEffect(() => {
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    const close = () => {
      clearTimeout(timer);
      worker.current?.terminate();
      worker.current = null;
    };
    function open(password?: string) {
      if (!live) return;
      close();
      setState(undefined);
      const problem = () => {
        close();
        setState({
          state: "error",
          error: msg("Could not preview this file within the document limits. Open it in another app."),
        });
      };
      try {
        const current = new Worker(new URL("./file-package.worker.ts", import.meta.url), { type: "module" });
        worker.current = current;
        timer = setTimeout(problem, 15000);
        current.onerror = problem;
        current.onmessageerror = problem;
        current.onmessage = ({ data }: MessageEvent<PackageMessage>) => {
          if (!live || worker.current !== current || data.state === "cells") return;
          clearTimeout(timer);
          if (data.state !== "sheets") close();
          if (data.state === "locked") setState({ state: "locked", lock: { incorrect: data.incorrect, send: open } });
          else setState(data);
        };
        // Clone into this isolated attempt. The original bytes allow a retry
        // without ever saving a password alongside the file or in app state.
        current.postMessage({ op: "open", bytes, entry, password, kind: path.split(".").at(-1)?.toLowerCase() });
      } catch {
        problem();
      }
    }
    open();
    return () => {
      live = false;
      close();
    };
  }, [path, entry, bytes]);
  if (!state)
    return (
      <p role="status" className="p-4 text-sm text-secondary">
        {t("Opening document…")}
      </p>
    );
  if (state.state === "error")
    return (
      <p role="alert" className="p-4 text-sm text-danger">
        {t(state.error)}
      </p>
    );
  if (state.state === "locked") return <Unlock lock={state.lock} />;
  if (state.state === "entry") return <ArchiveEntryPreview bytes={state.bytes} name={entry ?? path} />;
  if (state.state === "pages") return <Pages view={state.view} assets={state.assets} size={bytes.length} />;
  return worker.current ? <Sheets worker={worker.current} sheets={state.sheets} /> : null;
}
