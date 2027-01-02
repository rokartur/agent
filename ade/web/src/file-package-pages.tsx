import { Button } from "@rokartur/ui/button";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useRef, useState } from "react";
import { DocumentButton, DocumentNavigation } from "./file-document-navigation";
import type { Block, Cue, Page } from "./file-document-xml";
import type { PageSet } from "./file-package.worker";
import { formatBytes } from "./file-preview-binary";
import { mimeOf } from "./file-preview-kind";
import { useTranslation } from "./internationalization";

type Media = Map<string, Uint8Array<ArrayBuffer>>;
type Sources = Map<string, string>;

function useSources(page: Page, assets: Media) {
  const [urls, setUrls] = useState<Sources>(new Map());
  useEffect(() => {
    const next = new Map<string, string>();
    const add = (key: string) => {
      const bytes = assets.get(key);
      if (bytes && !next.has(key)) next.set(key, URL.createObjectURL(new Blob([bytes], { type: mimeOf(key) })));
    };
    for (const block of page.blocks) if ("src" in block) add(block.src);
    for (const cue of page.cues ?? []) add(cue.src);
    setUrls(next);
    return () => {
      for (const url of next.values()) URL.revokeObjectURL(url);
    };
  }, [page, assets]);
  return urls;
}

/** An EPUB overlay can contain many adjacent clips of one local track.
 * Start only from a user gesture and release the player on chapter changes. */
function Narration({ cues, urls, mark }: { cues: Cue[]; urls: Sources; mark: (id: string | undefined) => void }) {
  const t = useTranslation();
  const audio = useRef<HTMLAudioElement>(null);
  const [current, setCurrent] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [failed, setFailed] = useState(false);
  const previous = useRef<Cue | null>(null);
  const cue = cues[current]!;
  useEffect(() => {
    const player = audio.current;
    const url = urls.get(cue.src);
    if (!player || !url || !playing) return;
    let active = true;
    function finish(error: boolean) {
      if (!active) return;
      active = false;
      player!.pause();
      previous.current = null;
      setPlaying(false);
      setCurrent(0);
      setFailed(error);
      mark(undefined);
    }
    const fail = () => finish(true);
    function advance() {
      if (!active) return;
      if (current + 1 === cues.length) return finish(false);
      active = false;
      setCurrent(current + 1);
    }
    const check = () => {
      if (cue.end !== undefined && player.currentTime >= cue.end) advance();
    };
    player.addEventListener("ended", advance);
    player.addEventListener("error", fail);
    if (player.getAttribute("src") !== url) player.src = url;
    if (previous.current !== cue) player.currentTime = cue.start;
    previous.current = cue;
    mark(cue.anchor);
    void player.play().catch(fail);
    const timer = setInterval(check, 50);
    return () => {
      active = false;
      clearInterval(timer);
      player.removeEventListener("ended", advance);
      player.removeEventListener("error", fail);
      player.pause();
    };
  }, [cue, cues, current, playing, urls, mark]);
  return (
    <div className="flex min-h-11 shrink-0 flex-wrap items-center gap-2 border-b border-border-subtle px-3 py-1">
      <Button
        size="sm"
        type="button"
        variant="secondary"
        disabled={!urls.has(cue.src)}
        onClick={() => {
          if (failed) audio.current?.load();
          setFailed(false);
          setPlaying(!playing);
        }}
      >
        {playing ? t("Pause narration") : t("Read aloud")}
      </Button>
      {failed && (
        <span role="status" className="text-xs">
          {t("Could not play narration.")}
        </span>
      )}
      <audio ref={audio} preload="none" />
    </div>
  );
}

function Content({ block, urls, active }: { block: Block; urls: Sources; active?: string }) {
  const t = useTranslation();
  if (block.kind === "text") {
    const selected = !!active && active === block.anchor;
    return (
      <p
        role={block.heading ? "heading" : undefined}
        aria-level={block.heading}
        dir="auto"
        data-narrating={selected || undefined}
        className="my-[0.55em] whitespace-pre-wrap [overflow-wrap:anywhere] data-[narrating]:bg-accent-subtle"
        style={
          block.heading
            ? { fontWeight: 650, fontSize: Math.max(1.05, 1.9 - 0.18 * block.heading) + "em", lineHeight: 1.28 }
            : undefined
        }
      >
        {block.runs.map((run, i) => (
          <span
            key={i}
            style={{
              fontWeight: run.bold ? 700 : undefined,
              fontStyle: run.italic ? "italic" : undefined,
              textDecoration: run.underline ? "underline" : undefined,
            }}
          >
            {run.text}
          </span>
        ))}
      </p>
    );
  }
  if (block.kind === "table") {
    return (
      <div className="my-3 overflow-auto">
        <table className="w-full border-collapse text-[0.9em]">
          <tbody>
            {block.rows.map((row, i) => (
              <tr key={i}>
                {row.map((cell, j) => (
                  <td key={j} className="border border-border px-2 py-1 align-top whitespace-pre-wrap">
                    {cell}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    );
  }
  const src = urls.get(block.src);
  if (!src) return null;
  if (block.kind === "image")
    return (
      <img
        loading="lazy"
        decoding="async"
        src={src}
        alt={block.alt}
        className="my-2 max-h-[75vh] max-w-full object-contain"
      />
    );
  if (block.kind === "video")
    return (
      <video
        controls
        preload="metadata"
        src={src}
        aria-label={block.alt || t("Embedded video")}
        className="my-2 max-h-[75vh] max-w-full"
      />
    );
  return (
    <audio
      controls
      preload="metadata"
      src={src}
      aria-label={block.alt || t("Embedded audio")}
      className="my-2 max-w-full"
    />
  );
}

function PageContent({
  page,
  assets,
  zoom,
  format,
}: {
  page: Page;
  assets: Media;
  zoom: number;
  format: PageSet["format"];
}) {
  const t = useTranslation();
  const urls = useSources(page, assets);
  const [active, mark] = useState<string>();
  const scroll = useRef<HTMLDivElement>(null);
  const large = page.blocks.length > 250;
  const virtual = useVirtualizer({
    enabled: large,
    count: page.blocks.length,
    getScrollElement: () => scroll.current,
    estimateSize: () => Math.ceil(zoom * 48),
    overscan: 8,
  });
  useEffect(() => {
    if (large) virtual.measure();
  }, [large, virtual, zoom]);
  useEffect(() => {
    if (!active) return;
    if (large) {
      const index = page.blocks.findIndex((block) => block.kind === "text" && block.anchor === active);
      if (index !== -1) virtual.scrollToIndex(index, { align: "auto" });
    } else scroll.current?.querySelector("[data-narrating]")?.scrollIntoView({ block: "nearest" });
  }, [active, large, page, virtual]);
  return (
    <>
      {!!page.cues?.length && <Narration cues={page.cues} urls={urls} mark={mark} />}
      <div
        role="document"
        tabIndex={0}
        aria-label={page.title}
        ref={scroll}
        className="min-h-0 flex-1 overflow-auto p-3 text-foreground select-text [--focus-outline-offset:-2px]"
      >
        <div
          className="relative mx-auto max-w-[48rem] overflow-hidden rounded-sm border border-border bg-surface p-[1.4em] leading-relaxed shadow-resting"
          style={{
            fontSize: zoom * (format === "slides" ? 19 : 15),
            minHeight: format === "slides" ? undefined : "100%",
            aspectRatio: format === "slides" ? "16 / 9" : undefined,
          }}
        >
          {large ? (
            <div className="relative" style={{ height: virtual.getTotalSize() }}>
              {virtual.getVirtualItems().map((row) => (
                <div
                  key={row.key}
                  data-index={row.index}
                  ref={virtual.measureElement}
                  className="absolute top-0 left-0 flow-root w-full"
                  style={{ transform: "translateY(" + row.start + "px)" }}
                >
                  <Content block={page.blocks[row.index]!} urls={urls} active={active} />
                </div>
              ))}
            </div>
          ) : (
            page.blocks.map((block, i) => <Content key={i} block={block} urls={urls} active={active} />)
          )}
          {!page.blocks.length && <p className="text-xs text-secondary">{t("No readable content on this page.")}</p>}
        </div>
      </div>
    </>
  );
}

export function Pages({ view, assets, size }: { view: PageSet; assets: Media; size: number }) {
  const t = useTranslation();
  const [index, select] = useState(0);
  const [zoom, setZoom] = useState(1);
  const book = view.format === "book";
  const name = book ? "Chapter" : view.format === "slides" ? "Slide" : "Page";
  return (
    <div data-file-preview={view.format} className="flex min-h-0 min-w-0 flex-1 flex-col">
      {(!book || view.pages.length > 1) && (
        <DocumentNavigation
          name={name}
          index={index}
          total={view.pages.length}
          titles={book ? view.pages.map((page) => page.title) : undefined}
          select={select}
        />
      )}
      <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-1 border-b border-border-subtle px-3 py-1 text-xs text-secondary">
        <span role="status" className="min-w-0 flex-1 tabular-nums">
          {book &&
            `${t("{name} {number} of {total}", { name: t(name), number: index + 1, total: view.pages.length })} · `}
          {formatBytes(size)}
        </span>
        <DocumentButton
          label={book ? t("Decrease reading size") : t("Zoom out")}
          icon="minus"
          disabled={zoom <= 0.5}
          click={() => setZoom(zoom - 0.25)}
        />
        <span className="min-w-10 text-center tabular-nums">{Math.round(zoom * 100)}%</span>
        <DocumentButton
          label={book ? t("Increase reading size") : t("Zoom in")}
          icon="plus"
          disabled={zoom >= 2}
          click={() => setZoom(zoom + 0.25)}
        />
        <DocumentButton
          label={book ? t("Reset reading size") : t("Reset zoom")}
          icon="refresh-cw"
          disabled={zoom === 1}
          click={() => setZoom(1)}
        />
      </div>
      <PageContent key={index} page={view.pages[index]!} zoom={zoom} format={view.format} assets={assets} />
    </div>
  );
}
