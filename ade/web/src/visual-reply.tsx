import { Dialog, DialogPopup, DialogHeader } from "@rokartur/ui/dialog";
import { cn } from "cn";
import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { inertDocument, localImagePaths } from "./file-html";
import { useAppearance } from "./appearance";
import { useTranslation } from "./internationalization";
import { MessageButton } from "./message-button";

/** An agent's page in the thread, as T3 Code's HtmlRenderFrame: no frame around it, one button over its corner. It has
 * no scripts and no origin, so its height cannot be read and stays the same for every page. */
export default function VisualReply({ html, localSession }: { html: string; localSession?: string }) {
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
  const title = t("HTML preview");
  const frame = source ? (
    <iframe
      title={title}
      sandbox=""
      referrerPolicy="no-referrer"
      srcDoc={source}
      className="block min-h-0 w-full flex-1 border-0"
    />
  ) : render && !waiting ? (
    <p role="alert" className="text-sm text-danger">
      {t("Unable to load {title}", { title })}
    </p>
  ) : null;
  const width = { chat: "max-w-[46rem]", wide: "max-w-[72rem]", full: "max-w-none" }[htmlPreviewWidth];
  return (
    <div
      ref={host}
      data-visual-reply={htmlPreviewWidth}
      className={cn("group/preview relative mx-auto flex h-[360px] flex-col overflow-hidden rounded-control", width)}
    >
      {!expanded && frame}
      {source && (
        <div className="transcript-glass absolute end-2 top-2 rounded-md opacity-0 shadow-resting transition-opacity group-hover/preview:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100">
          <MessageButton
            label={t("Open full screen")}
            icon="maximize"
            iconClass="size-3.5"
            onClick={() => setExpanded(true)}
          />
        </div>
      )}
      <Dialog open={expanded} onOpenChange={setExpanded}>
        <DialogPopup initialFocus="content" className="flex h-[90dvh] w-[94vw] max-w-none flex-col">
          <DialogHeader title={title} />
          {expanded && frame}
        </DialogPopup>
      </Dialog>
    </div>
  );
}
