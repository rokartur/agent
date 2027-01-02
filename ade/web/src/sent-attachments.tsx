// The pictures and files of a sent prompt, over its bubble, as T3 Code's UserMessageMedia and UserFileCard. Each has
// the same context menu: copy, open, save.
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { groupAttachments, type SentFile, type SentMedia } from "./attachment-groups";
import { claimPlayback } from "./audio";
import { AudioPlayerView } from "./audio-player";
import { copyAttachmentFile } from "./file-copy";
import { FileGlyph } from "./file-glyph";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { attachmentPreview } from "./ipc";
import {
  attachmentActions,
  baseName,
  decodable,
  extension,
  formatSize,
  mediaKind,
  mimeFor,
  relativeMediaPath,
  type AttachmentAction,
} from "./media";
import { mediaAttachment, mediaAttachmentSize, mediaOpen, mediaSave } from "./media-ipc";
import { copyImage, Lightbox, useNotice } from "./media-view";
import { MessageButton } from "./message-button";
import { MoreChevron } from "./work-row";

type Report = (action: Promise<string>) => void;

/** Past this many files the bubble shows one fewer and folds the rest. */
const FOLD_FILES_AT = 4;

/** T3 Code's collage: two side by side, one large with two beside it, or rows of two with a lone last one across. */
const COLLAGES: Record<number, string> = {
  2: "auto-rows-[12rem] grid-cols-2",
  3: "auto-rows-[calc(6rem-0.5px)] grid-cols-[3fr_2fr] *:first:row-span-2",
};
const LARGE_COLLAGE = "auto-rows-[6rem] grid-cols-2 *:last:odd:col-span-2";

/** `textBelow`: the prompt's bubble follows, and the corner that meets it is tighter. */
export function SentAttachments({
  paths,
  cwd,
  textBelow,
}: {
  paths: readonly string[];
  cwd?: string;
  textBelow: boolean;
}) {
  const { notice, report } = useNotice();
  const { media, files } = groupAttachments(paths);
  const corner = (last: boolean) => last && "rounded-br-md";
  return (
    <>
      {media.length === 1 && (
        <Media {...media[0]} cwd={cwd} report={report} lone corner={corner(files.length > 0 || textBelow)} />
      )}
      {media.length > 1 && (
        <div
          className={cn(
            "transcript-media-edge grid w-80 max-w-full gap-px overflow-hidden rounded-surface bg-black/9 dark:bg-white/12",
            COLLAGES[media.length] ?? LARGE_COLLAGE,
            corner(files.length > 0 || textBelow),
          )}
        >
          {media.map((item, ix) => (
            <Media key={`${ix}:${item.path}`} {...item} cwd={cwd} report={report} />
          ))}
        </div>
      )}
      <Files files={files} cwd={cwd} report={report} corner={corner(textBelow)} />
      {notice && (
        <span role="status" className="text-xs text-secondary">
          {notice}
        </span>
      )}
    </>
  );
}

function Files({
  files,
  cwd,
  report,
  corner,
}: {
  files: SentFile[];
  cwd?: string;
  report: Report;
  corner: string | false;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const folds = files.length > FOLD_FILES_AT;
  const shown = folds && !open ? files.slice(0, FOLD_FILES_AT - 1) : files;
  return (
    <>
      {shown.map((file, ix) => (
        <File
          key={`${ix}:${file.path ?? file.name}`}
          {...file}
          cwd={cwd}
          report={report}
          corner={!folds && ix === shown.length - 1 && corner}
        />
      ))}
      {folds && (
        <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="transcript-small-button">
          {open ? t("Show less") : t("Show {count} more", { count: files.length - shown.length })}
          <MoreChevron open={open} />
        </button>
      )}
    </>
  );
}

function File({
  path,
  name,
  cwd,
  report,
  corner,
}: SentFile & { cwd?: string; report: Report; corner: string | false }) {
  const t = useTranslation();
  if (path && mediaKind(name) === "audio")
    return (
      <AttachmentMenu path={path} cwd={cwd} report={report}>
        <AudioPlayerView key={path} name={name} load={() => mediaAttachment(path)} />
      </AttachmentMenu>
    );
  const face = (
    <>
      <span className="flex size-9 shrink-0 items-center justify-center rounded-control bg-background/60">
        <FileGlyph name={name} />
      </span>
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm font-medium group-hover/file:underline">{name}</span>
        {path && <FileFacts path={path} name={name} />}
      </span>
    </>
  );
  const card = cn(
    "flex w-64 max-w-full items-center gap-1 rounded-surface bg-(--transcript-message-surface) py-2 ps-2 pe-1",
    corner,
  );
  if (!path) return <div className={cn(card, "gap-3")}>{face}</div>;
  return (
    <AttachmentMenu path={path} cwd={cwd} report={report} className={card}>
      <button
        type="button"
        aria-label={t("Open {name}", { name })}
        onClick={() => report(mediaOpen(path).then(() => ""))}
        className="group/file flex min-w-0 flex-1 cursor-pointer items-center gap-3 rounded-panel text-start"
      >
        {face}
      </button>
      <MessageButton
        label={t("Download {name}", { name })}
        icon="download"
        onClick={() => report(mediaSave(path).then((saved) => t("Saved to {path}", { path: saved })))}
      />
    </AttachmentMenu>
  );
}

/** The kind alone while the size loads, and where the file is gone or the phone cannot ask for it. */
function FileFacts({ path, name }: { path: string; name: string }) {
  const t = useTranslation();
  const size = useQuery({
    queryKey: ["attachment-size", path],
    queryFn: () => mediaAttachmentSize(path),
    staleTime: Infinity,
    retry: false,
  });
  const kind = extension(name).toUpperCase() || t("File");
  return (
    <span className="block text-xs text-muted tabular-nums">
      {size.data === undefined ? kind : `${kind} · ${formatSize(size.data)}`}
    </span>
  );
}

function Media({
  path,
  number,
  cwd,
  report,
  lone = false,
  corner,
}: SentMedia & { cwd?: string; report: Report; lone?: boolean; corner?: string | false }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const name = baseName(path);
  const video = mediaKind(name) === "video";
  const preview = useAttachmentPreview(path);
  const label = number === undefined ? name : `[Image #${number}] ${name}`;
  const tile = cn(
    "relative max-w-full overflow-hidden bg-(--transcript-message-surface)",
    lone ? "transcript-media-edge rounded-surface" : "size-full",
    lone && !preview.data && (video ? "aspect-video w-80" : "h-48 w-64"),
    corner,
  );
  return (
    <AttachmentMenu path={path} cwd={cwd} report={report} className={tile}>
      {video ? (
        <Video name={name} path={path} onOpen={() => report(mediaOpen(path).then(() => ""))} />
      ) : preview.data ? (
        <button
          type="button"
          aria-label={t("Preview {label}", { label })}
          title={label}
          onClick={() => setOpen(true)}
          className="block size-full cursor-zoom-in"
        >
          <img
            src={preview.data}
            alt={label}
            className={lone ? "h-auto max-h-48 w-auto max-w-full min-w-24 object-cover" : "size-full object-cover"}
          />
        </button>
      ) : (
        !preview.isPending && (
          <span className="flex size-full items-center justify-center p-2 text-center text-xs break-all text-muted">
            {name}
          </span>
        )
      )}
      {open && preview.data && <Lightbox src={preview.data} name={name} onClose={() => setOpen(false)} />}
    </AttachmentMenu>
  );
}

/** A video until it is asked for, then the player. Where the app's policy or the codec refuses the file, it offers the
 * system's player. */
function Video({ name, path, onOpen }: { name: string; path: string; onOpen: () => void }) {
  const t = useTranslation();
  const [url, setUrl] = useState("");
  const [state, setState] = useState<"tile" | "loading" | "playing" | "refused">("tile");
  const release = useRef(() => {});
  useEffect(
    () => () => {
      release.current();
      if (url) URL.revokeObjectURL(url);
    },
    [url],
  );
  const load = () => {
    setState("loading");
    mediaAttachment(path).then(
      (bytes) => {
        setUrl(URL.createObjectURL(new Blob([bytes], { type: mimeFor(name) })));
        setState("playing");
      },
      () => setState("refused"),
    );
  };
  if (state === "playing" && url)
    return (
      <video
        src={url}
        controls
        autoPlay
        aria-label={name}
        className="size-full bg-black object-contain"
        onPlay={(event) => {
          const video = event.currentTarget;
          release.current = claimPlayback(() => video.pause());
        }}
        onPause={() => release.current()}
        onError={() => setState("refused")}
      />
    );
  const refused = state === "refused";
  return (
    <button
      type="button"
      aria-label={t(refused ? "Open {name}" : "Preview {label}", { name, label: name })}
      disabled={state === "loading"}
      onClick={refused ? onOpen : load}
      className="flex size-full cursor-pointer flex-col items-center justify-center gap-1.5 bg-black p-2 text-white"
    >
      <span className="flex size-9 items-center justify-center rounded-full bg-white/20">
        <Icon
          name={state === "loading" ? "loader-circle" : refused ? "external-link" : "play"}
          className={cn("size-4", state === "loading" && "animate-spin motion-reduce:animate-none")}
        />
      </span>
      <span className="max-w-full truncate text-xs">{refused ? "cannot be played here" : name}</span>
    </button>
  );
}

/** The right-click menu of an attachment. A click on what it holds is the attachment's own. */
function AttachmentMenu({
  path,
  cwd,
  report,
  className,
  children,
}: {
  path: string;
  cwd?: string;
  report: Report;
  className?: string;
  children: ReactNode;
}) {
  const t = useTranslation();
  const relative = relativeMediaPath(path, cwd);
  const name = baseName(path);
  const preview = useAttachmentPreview(path);
  const run: Record<AttachmentAction, () => void> = {
    "copy-image": () =>
      report(preview.data ? copyImage(preview.data) : Promise.reject(new Error(t("The image is not loaded yet.")))),
    "copy-file": () => report(copyAttachmentFile(path).then(() => t("File copied"))),
    "copy-full-path": () => report(navigator.clipboard.writeText(path).then(() => t("Copied the path."))),
    "copy-relative-path": () =>
      relative && report(navigator.clipboard.writeText(relative).then(() => t("Copied the relative path."))),
    "open-file": () => report(mediaOpen(path).then(() => "")),
    save: () => report(mediaSave(path).then((saved) => t("Saved to {path}", { path: saved }))),
  };
  const items: ContextMenuItem[] = attachmentActions(name, undefined, relative).map((action) => ({
    id: action.id,
    label: t(action.label),
    disabled: action.id === "copy-image" && (!preview.data || typeof ClipboardItem === "undefined"),
    onSelect: run[action.id],
  }));
  return (
    <ContextMenuRoot label={t("{name} attachment", { name })} items={items}>
      <ContextMenuTrigger className={className}>
        <div className="contents" onClick={(event) => event.stopPropagation()}>
          {children}
        </div>
      </ContextMenuTrigger>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );
}

function useAttachmentPreview(path: string) {
  return useQuery({
    queryKey: ["preview", path],
    queryFn: () => attachmentPreview(path),
    staleTime: Infinity,
    enabled: decodable(baseName(path)),
  });
}
