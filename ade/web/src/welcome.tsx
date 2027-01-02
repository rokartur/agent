// The words over the composer of a new thread, after T3 Code's `DraftHeroHeadline.tsx` and
// `DraftHeroProjectHeading.tsx` (MIT): what to build, in which project, and a picker on the project's name.
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useId, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode, type RefObject } from "react";
import { notify } from "./add-project-toasts";
import { aroundValue } from "./diagnostics-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { projects, setProject, type SessionInfo } from "./ipc";
import { label, matches, useKeys } from "./keys";
import { ease, ms, play, still } from "./motion";
import { isScratch } from "./navigation";
import { ProjectMark } from "./sidebar-row";
import { useSidebarPrefs } from "./sidebar-prefs";
import { Tip } from "./tooltip";
import { ADD_PROJECT, folderName, pickerRows } from "./welcome-model";
import "./welcome.css";

type Props = {
  session: SessionInfo;
  /** Moves the draft to the project at `path`, or to none on "". A window without it only names the project. */
  start?: (path: string) => void;
  addProject?: () => void;
};

export function Welcome({ session, start, addProject }: Props) {
  const t = useTranslation();
  const scratch = isScratch(session);
  const name = scratch ? t("No project") : folderName(session.project) || session.folder;
  const withoutProject = useKeys().get("ade::NewScratchSession");
  const [prefs, , views] = useSidebarPrefs();
  const groupId = views?.sessions.find((view) => view.id === session.id)?.sidebar.group;
  const group = prefs.groupsEnabled ? prefs.groups.find((each) => each.id === groupId) : undefined;
  const project =
    start && addProject ? (
      <ProjectPicker
        name={name}
        current={scratch ? null : session.project}
        icons={prefs.projectIcons}
        start={start}
        addProject={addProject}
      />
    ) : (
      <span className="block truncate font-medium">{name}</span>
    );
  return (
    <div className="welcome">
      {scratch ? <h1>{t("What should we work on?")}</h1> : <ProjectHeading name={name}>{project}</ProjectHeading>}
      <div className="mt-2 flex h-6 w-full items-center justify-center text-sm">
        {scratch ? (
          project
        ) : (
          <Tip label={withoutProject && label(withoutProject)} side="bottom" off={!withoutProject}>
            <button
              type="button"
              className="font-medium text-muted underline-offset-2 hover:text-foreground hover:underline"
              onClick={() => start?.("")}
              hidden={!start}
            >
              {t("or start without a project")}
            </button>
          </Tip>
        )}
      </div>
      {group && (
        <p className="mt-2 flex max-w-full items-center justify-center gap-1.5 text-sm text-muted">
          <Icon name="list-tree" className="size-4" />
          <span className="min-w-0 truncate">{t("In group {name}", { name: group.name })}</span>
        </p>
      )}
    </div>
  );
}

/** One line where the whole question fits, else the question over the project's name. */
function ProjectHeading({ name, children }: { name: string; children: ReactNode }) {
  const t = useTranslation();
  const [before, after] = aroundValue(t, "What should we build in {project}?", "project");
  const box = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLSpanElement>(null);
  const [fits, setFits] = useState(false);
  useLayoutEffect(() => {
    // The line is measured apart from the heading, so moving the name under it cannot change the answer.
    const measure = () =>
      setFits(line.current!.getBoundingClientRect().width <= box.current!.getBoundingClientRect().width);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box.current!);
    observer.observe(line.current!);
    return () => observer.disconnect();
  }, []);
  return (
    <div ref={box} className="group/hero relative w-full" data-inline={fits}>
      <span aria-hidden className="pointer-events-none invisible absolute inset-x-0 top-0 h-0 overflow-hidden">
        <span
          ref={line}
          className="flex w-max items-baseline gap-2 text-3xl font-normal tracking-tight whitespace-nowrap"
        >
          <span>{before.trim()}</span>
          <span>
            <span className="font-medium">{name}</span>
            {after.trimEnd()}
          </span>
        </span>
      </span>
      <h1 className="flex flex-col items-center justify-center gap-2 lg:group-data-[inline=true]/hero:flex-row">
        <span className="max-w-full lg:group-data-[inline=true]/hero:shrink-0 [@media(max-height:28rem)]:sr-only">
          <span className="lg:group-data-[inline=true]/hero:hidden">{t("What should we build?")}</span>
          <span className="hidden lg:group-data-[inline=true]/hero:inline">{before.trim()}</span>
        </span>
        <span className="flex max-w-full min-w-0 items-baseline justify-center text-base tracking-normal lg:group-data-[inline=true]/hero:text-3xl lg:group-data-[inline=true]/hero:tracking-tight">
          <span className="min-w-0">{children}</span>
          <span className="hidden shrink-0 whitespace-pre lg:group-data-[inline=true]/hero:inline [@media(max-height:28rem)]:hidden!">
            {after.trimEnd()}
          </span>
        </span>
      </h1>
    </div>
  );
}

function ProjectPicker({
  name,
  current,
  icons,
  start,
  addProject,
}: {
  name: string;
  current: string | null;
  icons: Record<string, string>;
  start: (path: string) => void;
  addProject: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const pinKey = useKeys().get("ade::PinThread");
  const listId = useId();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [active, setActive] = useState(0);
  // Pinning a project leaves the rows where they are until the picker opens again.
  const [order, setOrder] = useState<string[]>([]);
  const { data = [] } = useQuery({ queryKey: ["projects"], queryFn: projects });
  const rows = pickerRows(data, { current, query, order });
  const choose = (path: string) => {
    setOpen(false);
    if (path === ADD_PROJECT) return addProject();
    if (path !== current) start(path);
  };
  const pin = async (path: string, pinned: boolean) => {
    try {
      await setProject(path, { pinned });
      await client.invalidateQueries({ queryKey: ["projects"] });
    } catch (error) {
      notify({ type: "error", title: t("Could not pin the project"), description: String(error) });
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    const row = rows[active];
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!rows.length) return;
      const next = (active + (event.key === "ArrowDown" ? 1 : -1) + rows.length) % rows.length;
      setActive(next);
      document.getElementById(`${listId}-${next}`)?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter" && row) {
      event.preventDefault();
      choose(row.path);
    } else if (pinKey && row && row.path !== ADD_PROJECT && matches(event.nativeEvent, pinKey)) {
      event.preventDefault();
      event.stopPropagation();
      void pin(row.path, !row.pinned);
    }
  };
  return (
    <Popover
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (!next) return;
        setQuery("");
        setActive(0);
        setOrder(pickerRows(data, { current, query: "", order: [] }).map((row) => row.path));
      }}
    >
      <Tip label={name} side="top" off={open || !current}>
        <PopoverTrigger
          aria-label={name}
          data-draft-project-trigger=""
          className="block max-w-full truncate font-medium decoration-from-font underline-offset-4 hover:underline aria-expanded:underline"
        >
          {name}
        </PopoverTrigger>
      </Tip>
      <PopoverContent align="center" sideOffset={4} className="project-picker" aria-label={t("Projects")}>
        <label className="project-picker-search">
          <Icon name="search" className="size-4" />
          <input
            role="combobox"
            aria-expanded
            aria-controls={listId}
            aria-activedescendant={rows.length ? `${listId}-${active}` : undefined}
            aria-label={t("Search projects")}
            placeholder={t("Search projects...")}
            value={query}
            // oxlint-disable-next-line jsx-a11y/no-autofocus -- the popup opens to search, as T3's combobox does.
            autoFocus
            onChange={(event) => {
              setQuery(event.target.value);
              setActive(0);
            }}
            onKeyDown={onKeyDown}
          />
        </label>
        {rows.length === 0 && <p className="p-2 text-center text-sm text-muted">{t("No matching projects.")}</p>}
        <div id={listId} role="listbox" aria-label={t("Projects")} className="project-picker-list">
          {rows.map((row, index) => (
            <div
              key={row.path}
              id={`${listId}-${index}`}
              role="option"
              aria-label={row.path === ADD_PROJECT ? t("Add project") : row.name}
              aria-selected={row.path === current}
              data-highlighted={index === active}
              title={row.path === ADD_PROJECT ? undefined : row.path}
              className="project-picker-row"
              onMouseMove={() => setActive(index)}
              onClick={() => choose(row.path)}
            >
              {row.path === ADD_PROJECT ? (
                <Icon name="folder-plus" className="size-4 text-muted" />
              ) : (
                <ProjectMark label={row.name} icon={icons[row.path]} />
              )}
              <span className="min-w-0 flex-1 truncate">{row.path === ADD_PROJECT ? t("Add project") : row.name}</span>
              {row.path !== ADD_PROJECT && (
                <button
                  type="button"
                  tabIndex={-1}
                  aria-hidden
                  title={t(row.pinned ? "Unpin {name}" : "Pin {name}", { name: row.name })}
                  className={cn("project-picker-pin", row.pinned && "opacity-100")}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={(event) => {
                    event.stopPropagation();
                    void pin(row.path, !row.pinned);
                  }}
                >
                  <Icon name="pin" className="size-3.5" />
                </button>
              )}
            </div>
          ))}
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** The composer goes from the middle of a new thread to its place under the first message, as T3's hero does. The words
 * over it rise and the picture behind it stays a moment, both fading. */
export function useHeroMotion(body: RefObject<HTMLDivElement | null>, blank: boolean) {
  const was = useRef(blank);
  const words = useRef<HTMLElement>(null);
  const picture = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    const chat = body.current;
    const left = was.current && !blank;
    was.current = blank;
    if (!chat) return;
    if (blank) {
      words.current = chat.querySelector<HTMLElement>(".welcome");
      picture.current = chat.querySelector<HTMLElement>(":scope > .chat-backdrop");
    } else if (left && !still()) leaveMiddle(chat, words.current, picture.current);
  });
}

/** `words` and `picture` are out of the page by now. */
function leaveMiddle(chat: HTMLElement, words: HTMLElement | null, picture: HTMLElement | null) {
  const composer = chat.querySelector<HTMLElement>(":scope > .composer-wrap");
  const box = composer?.querySelector<HTMLElement>(":scope > form");
  if (!composer || !box) return;
  const now = box.getBoundingClientRect().top;
  // The places they leave are those the empty layout gives: laid out once more before the browser paints.
  chat.dataset.empty = "true";
  const before = box.getBoundingClientRect().top;
  if (words) {
    chat.querySelector(":scope > .transcript")!.append(words);
    const place = words.getBoundingClientRect();
    const ground = chat.getBoundingClientRect();
    chat.append(words);
    words.style.cssText = `inset:${place.top - ground.top}px auto auto ${place.left - ground.left}px;width:${place.width}px;margin:0`;
    fadeOut(words, "0px -12px");
  }
  chat.dataset.empty = "false";
  if (picture) {
    // Only an empty thread is a ground of its own, which keeps a picture under everything over the pane's color.
    picture.style.zIndex = "0";
    chat.prepend(picture);
    fadeOut(picture, "0px 0px");
  }
  if (Math.abs(before - now) < 0.5) return;
  play(composer, [{ transform: `translate3d(0, ${before - now}px, 0)` }, { transform: "translate3d(0, 0, 0)" }], {
    duration: ms.travel,
    ease: ease.drawer,
  });
}

function fadeOut(part: HTMLElement, translate: string) {
  part.inert = true;
  part.dataset.ghost = "";
  const keyframes = [
    { opacity: 1, translate: "0px 0px" },
    { opacity: 0, translate },
  ];
  play(part, keyframes, { duration: ms.standard, ease: ease.exit })!.onfinish = () => part.remove();
}
