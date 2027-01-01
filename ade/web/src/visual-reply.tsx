import { Dialog, DialogPopup, DialogHeader } from "@rokartur/ui/dialog";
import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { inertDocument, localImagePaths } from "./file-html";
import { IconButton } from "./icon";
import { useAppearance } from "./appearance";
import { useTranslation } from "./internationalization";

type Mini = { back: () => void; close: () => void };

export default function VisualReply({
  html,
  mini,
  localSession,
}: {
  html: string;
  mini?: Mini;
  localSession?: string;
}) {
  const t = useTranslation();
  const host = useRef<HTMLDivElement>(null);
  const [visible, setVisible] = useState(false);
  const [expanded, setExpanded] = useState(false);
  const {
    shown: { htmlPreviewWidth },
  } = useAppearance();
  const [dark, setDark] = useState(() => document.documentElement.dataset.theme === "dark");
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => setVisible(!!entry?.isIntersecting));
    observer.observe(host.current!);
    const theme = new MutationObserver(() => setDark(document.documentElement.dataset.theme === "dark"));
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    return () => {
      observer.disconnect();
      theme.disconnect();
    };
  }, []);
  const render = visible || expanded;
  const [images, setImages] = useState<{ session: string; html: string; values: Record<string, string> }>();
  const paths = useMemo(() => (render && localSession ? localImagePaths(html) : []), [render, localSession, html]);
  useEffect(() => {
    if (!localSession || !paths.length) {
      setImages(undefined);
      return;
    }
    let active = true;
    const finish = (values: Record<string, string>) => {
      if (active) setImages({ session: localSession, html, values });
    };
    void invoke<Record<string, string>>("visual_images", { id: localSession, paths }).then(finish, () => finish({}));
    return () => {
      active = false;
    };
  }, [paths, localSession, html]);
  // Create the browsing context once the image lookup completes. Navigating a
  // still-loading srcdoc can leave the frame showing the first (empty) document.
  const resolved = images?.session === localSession && images?.html === html ? images.values : undefined;
  const waiting = paths.length > 0 && !resolved;
  const source = useMemo(() => {
    if (!render || waiting) return null;
    try {
      return inertDocument(html, dark ? "dark" : "light", resolved);
    } catch {
      return null;
    }
  }, [render, waiting, html, dark, resolved]);
  const frame = source ? (
    <iframe
      title={mini ? "Mini preview" : "Agent frame"}
      sandbox=""
      referrerPolicy="no-referrer"
      srcDoc={source}
      className="block min-h-0 w-full flex-1 border-0"
    />
  ) : render && !waiting ? (
    <p role="alert">Could not display this preview.</p>
  ) : null;
  const width = { chat: "max-w-[46rem]", wide: "max-w-[68rem]", full: "max-w-none" }[htmlPreviewWidth];
  return (
    <div
      ref={host}
      data-visual-reply={mini ? "mini" : htmlPreviewWidth}
      className={
        mini
          ? "absolute right-4 bottom-4 z-20 flex h-48 w-80 max-w-[90%] flex-col overflow-hidden rounded-panel border bg-surface-raised shadow-raised transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-2 starting:opacity-0"
          : "mx-auto flex h-[360px] flex-col overflow-hidden rounded-panel border " + width
      }
    >
      <div className="flex items-center justify-end gap-1 border-b border-border-subtle p-1">
        {mini && <IconButton label="Scroll to preview" icon="arrow-up" onClick={mini.back} />}
        <IconButton label={t("Expand preview")} icon="maximize" onClick={() => setExpanded(true)} />
        {mini && <IconButton label="Close mini preview" icon="close" onClick={mini.close} />}
      </div>
      {!expanded && frame}
      <Dialog open={expanded} onOpenChange={setExpanded}>
        <DialogPopup initialFocus="content" className="flex h-[90dvh] w-[94vw] max-w-none flex-col">
          <DialogHeader title="HTML preview" />
          {expanded && frame}
        </DialogPopup>
      </Dialog>
    </div>
  );
}
