import { getCurrentWindow } from "@tauri-apps/api/window";
import { bindPersistentLayer } from "@ui-sdk/core";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { menuAction } from "./desktop-ipc";
import { useTranslation } from "./internationalization";
import { ownsCaption } from "./window-state";
import "./window-caption.css";

/** Minimize, maximize and close on Windows and Linux. They stay usable over an open dialog, as the system's own do. */
export function WindowCaption() {
  return ownsCaption() && <Buttons />;
}

function Buttons() {
  const t = useTranslation();
  const bar = useRef<HTMLDivElement>(null);
  const [maximized, setMaximized] = useState(false);
  useEffect(() => {
    const layer = bar.current!;
    // WebKitGTK has it from 2.42 on.
    if ("showPopover" in layer) layer.showPopover();
    return bindPersistentLayer(layer);
  }, []);
  useEffect(() => {
    const read = () => void getCurrentWindow().isMaximized().then(setMaximized);
    read();
    window.addEventListener("resize", read);
    return () => window.removeEventListener("resize", read);
  }, []);
  const maximize = maximized ? t("Restore") : t("Maximize");
  return (
    <div ref={bar} popover="manual" className="window-caption" onMouseDown={(event) => event.preventDefault()}>
      <Caption label={t("Minimize")} run={() => menuAction("minimize")}>
        <path d="M0 5.5h10" />
      </Caption>
      <Caption label={maximize} run={() => getCurrentWindow().toggleMaximize()}>
        <path d={maximized ? "M.5 2.5h7v7h-7zM2.5 2.5v-2h7v7h-2" : "M.5.5h9v9h-9z"} />
      </Caption>
      <Caption label={t("Close")} run={() => menuAction("close-window")} close>
        <path d="m.5.5 9 9m0-9-9 9" />
      </Caption>
    </div>
  );
}

type CaptionProps = { label: string; run: () => Promise<void>; close?: boolean; children: ReactNode };

function Caption({ label, run, close, children }: CaptionProps) {
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-label={label}
      title={label}
      data-close={close || undefined}
      onClick={() => void run()}
    >
      <svg aria-hidden width="10" height="10" fill="none" stroke="currentColor">
        {children}
      </svg>
    </button>
  );
}
