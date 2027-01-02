// The menu a trigger opens over the composer, after T3 Code's `ComposerCommandMenu.tsx` at 3f4e5a2: `/` commands,
// `$` skills, `:` a skill's text, `@` files, sessions and more, `#` pull requests. One drawer for all of them, as
// wide as the composer, with every row reachable: the list is virtual, not cut at a count.
import { Popover, PopoverContent } from "@rokartur/ui/popover";
import { usePromptInput, type MenuHandle } from "@rokartur/ui/prompt-input";
import { RowLight } from "@rokartur/ui/row-light";
import { useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { IconName } from "../icons";
import { applyEdit } from "./composer-editor";
import {
  MENU_LABELS,
  MENU_LOADING,
  SECRET_COMMAND,
  WRAPPED_COMMAND,
  argumentMenu,
  commandMenu,
  emptyMenuText,
  mentionMenu,
  mentionPaths,
  pullRequestMenu,
  skillMenu,
  stripFrontmatter,
  type ComposerMenuItem,
  type MentionSources,
} from "./composer-menu-items";
import { NARROW_VIEW } from "./composer-layout";
import { detectTrigger, insertSkillCommand, replaceTrigger } from "./composer-triggers";
import { forgeLinks, forgeRepo, forgeQuery } from "./forge-ipc";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { projects, sessionAction, sessionFiles, sessions, type Command, type ConfigOption } from "./ipc";
import { RELATIONS_KEY } from "./side-chat-actions";
import { branchRelations } from "./side-chat-ipc";
import { mentionChoices } from "./side-chat-model";

type Props = {
  session: string;
  remote?: boolean;
  commands: Command[];
  config?: readonly ConfigOption[];
  /** Whether the `/` menu lists the skills too. */
  showSkills: boolean;
  hiddenSkills: readonly string[];
  /** Reads a skill's instructions for `:name`; without it that trigger does nothing. */
  expandSkill?: (name: string) => Promise<string>;
  /** The lists the window gives; sessions and projects are read here when it gives none. */
  sources?: Omit<MentionSources, "files">;
  /** Another menu has the field, as `/workspace add` has for its folders. */
  suspended: boolean;
  /** A pull request was picked: its text is attached to the message. */
  onPullRequest: (number: number) => void;
  /** Opens the dialog of `/secret`; left out where a secret saved here would not reach the agent. */
  onSecret?: () => void;
  /** Opens `/wrapped`; left out where no window can. */
  onWrapped?: () => void;
  report: (error: unknown) => void;
};

// The file, skill and session glyphs are the ones their chips carry in the thread.
const ICONS: Record<ComposerMenuItem["kind"], IconName> = {
  command: "square-terminal",
  skill: "book-open",
  expand: "book-open",
  file: "file",
  thread: "inbox",
  project: "folder",
  model: "bot",
  environment: "hard-drive",
  bot: "bot",
  "pull-request": "git-pull-request",
};

/** The room around the rows of the list, as T3 Code's `CommandList` has it (`p-2`). */
const LIST_PADDING = 8;

/** A row is 28 px high, and 32 px in a narrow view, as T3 Code's `AutocompleteItem` is (`min-h-8 sm:min-h-7`); 44 px
 * under a finger. */
export function menuRowHeight(narrow: boolean, touch: boolean) {
  if (touch) return 44;
  return narrow ? 32 : 28;
}

/** The item `step` away from `from` that can be picked, around the ends; `from` itself when none can. */
export function nextEnabled(items: readonly { disabled?: boolean }[], from: number, step: 1 | -1) {
  for (let moved = 1; moved <= items.length; moved++) {
    const at = (from + step * moved + items.length * moved) % items.length;
    if (!items[at]?.disabled) return at;
  }
  return from;
}

export function ComposerMenu({
  session,
  remote,
  commands,
  config,
  showSkills,
  hiddenSkills,
  expandSkill,
  sources,
  suspended,
  onPullRequest,
  onSecret,
  onWrapped,
  report,
}: Props) {
  const { text, caret, focused, disabled, textareaRef, setMenu, announce, t: kit } = usePromptInput("ComposerMenu");
  const t = useTranslation();
  const listId = useId();
  const [dismissed, dismiss] = useState<number | null>(null);
  const [picked, select] = useState(0);
  const [panel, setPanel] = useState<HTMLDivElement | null>(null);
  const [expanding, setExpanding] = useState(false);

  const found = focused && !disabled && !suspended ? detectTrigger(text, caret) : null;
  const argumentsForCommand = useMemo(() => {
    if (!config || !focused || disabled || suspended || found || caret !== text.length || !text.startsWith("/"))
      return [];
    return argumentMenu(
      text,
      commands,
      config.find((option) => option.id === "effort")?.choices.map((choice) => choice.value) ?? [],
    );
  }, [config, focused, disabled, suspended, found, caret, text, commands]);
  const trigger = argumentsForCommand.length
    ? { kind: "command" as const, query: text.slice(1), start: 0, end: text.length, atStart: true }
    : found && (found.kind !== "expand" || expandSkill)
      ? found
      : null;
  const kind = trigger?.kind;
  const start = trigger?.start;
  const query = trigger?.query ?? "";
  // A dismissed menu stays away until the caret leaves the word it was dismissed on.
  useEffect(() => {
    if (start === undefined || start !== dismissed) dismiss(null);
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- reset only when the trigger moves
  }, [start]);
  useEffect(() => select(0), [kind, start, query]);

  // Listed once the prompt has an `@`, and again after a minute.
  const files = useQuery({
    queryKey: ["files", session],
    queryFn: () => sessionFiles(session),
    enabled: text.includes("@"),
    staleTime: 60_000,
  });
  const mentioning = kind === "mention";
  // The host knows which extra directories belong to a served session. Older
  // hosts, untrusted projects and non-CLI adapters retain the local index.
  const [requested, request] = useState<string>();
  const complete = !!config && mentioning && dismissed !== start && query.length > 0;
  useEffect(() => {
    if (!complete) return;
    const timer = setTimeout(() => request(query), 120);
    return () => clearTimeout(timer);
  }, [complete, query]);
  const hostPaths = useQuery({
    queryKey: ["mention-paths", session, complete ? requested : undefined],
    queryFn: async () => {
      const result = await sessionAction(session, "workspace_paths", "@" + requested);
      return result.choices
        .filter((row) => row.command === "@" + row.label && !/[\r\n\0]/u.test(row.label))
        .map((row) => row.label);
    },
    enabled: complete && requested === query,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const matches = complete && requested === query && hostPaths.data?.length ? hostPaths.data : undefined;
  const listedSessions = useQuery({
    queryKey: ["sessions"],
    queryFn: sessions,
    enabled: mentioning && !sources?.sessions,
    staleTime: 30_000,
  });
  const listedProjects = useQuery({
    queryKey: ["projects"],
    queryFn: projects,
    enabled: mentioning && !sources?.projects,
    staleTime: 30_000,
  });
  // The side chats made from this session: the same list its details show.
  const relations = useQuery({
    queryKey: [RELATIONS_KEY, session],
    queryFn: () => branchRelations(session),
    enabled: mentioning && !sources?.sideChats,
  });
  const pulling = kind === "pull-request";
  // The generic forge client defaults to GitHub without a remote. The composer
  // must not query that fallback for a local-only repo or a remote session's scratch directory.
  const repo = useQuery({
    queryKey: ["forge-repo", session],
    queryFn: () => forgeRepo({ session }),
    enabled: pulling && !remote,
    staleTime: 60_000,
    retry: false,
  });
  const unavailable = !!remote || !!repo.data?.blocked || (!!repo.data && !repo.data.remote);
  const canList = pulling && !!repo.data && !unavailable;
  const pulls = useQuery({
    queryKey: ["composer-pull-requests", session, repo.data?.remote],
    queryFn: () => forgeQuery({ session }, "pull_requests", { state: "all" }),
    enabled: canList,
    staleTime: 60_000,
    retry: false,
  });
  const links = useQuery({
    queryKey: ["forge-links", session],
    queryFn: () => forgeLinks(session),
    enabled: canList,
    staleTime: 60_000,
    retry: false,
  });

  const secrets = !!onSecret;
  const wrapped = !!onWrapped;
  const atLineStart = kind === "command" && text.slice(text.lastIndexOf("\n", start) + 1, start).trim() === "";
  const items = useMemo((): ComposerMenuItem[] => {
    switch (kind) {
      case undefined:
        return [];
      case "command":
        if (argumentsForCommand.length) return argumentsForCommand;
        return commandMenu({
          commands,
          query,
          atStart: trigger!.atStart,
          atLineStart,
          showSkills,
          hiddenSkills,
          secrets,
          wrapped,
        });
      case "skill":
        return skillMenu({ commands, query, hiddenSkills });
      case "expand":
        return skillMenu({ commands, query, hiddenSkills, expand: true });
      case "mention":
        return mentionMenu({
          query,
          files: matches ?? mentionPaths(files.data ?? [], query),
          sideChats: sources?.sideChats ?? mentionChoices(relations.data),
          sessions:
            sources?.sessions ??
            listedSessions.data
              // A side chat is its source's, as in the sidebar: its source offers it under "Side chats".
              ?.filter((listed) => !listed.side_parent && !listed.private)
              .map((listed) => ({ id: listed.id, title: listed.title, project: listed.project })),
          projects: sources?.projects ?? listedProjects.data,
          models: sources?.models,
          environments: sources?.environments,
          bots: sources?.bots,
          current: session,
        });
      case "pull-request":
        return canList && !links.isPending && !pulls.isPending
          ? pullRequestMenu({ rows: pulls.data ?? [], query, links: links.data })
          : [];
    }
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- `trigger` is new on every render; its parts are listed
  }, [
    kind,
    query,
    trigger?.atStart,
    argumentsForCommand,
    atLineStart,
    commands,
    showSkills,
    hiddenSkills,
    files.data,
    matches,
    sources,
    listedSessions.data,
    listedProjects.data,
    relations.data,
    pulls.data,
    canList,
    links.data,
    links.isPending,
    pulls.isPending,
    session,
    secrets,
    wrapped,
  ]);

  const wanted = trigger !== null && dismissed !== trigger.start;
  const open = wanted && items.length > 0;
  const first = items.findIndex((item) => !item.disabled);
  const pickedItem = items[picked];
  const active = pickedItem && !pickedItem.disabled ? picked : first;
  const media = (rule: string) => typeof matchMedia === "function" && matchMedia(rule).matches;
  const rowHeight = menuRowHeight(media(NARROW_VIEW), media("(pointer: coarse)"));

  // One flat list, as T3 Code's: the kinds are told apart by their icons, not by headings.
  const virtual = useVirtualizer({
    count: items.length,
    getScrollElement: () => panel,
    estimateSize: () => rowHeight,
    paddingStart: LIST_PADDING,
    paddingEnd: LIST_PADDING,
    scrollPaddingStart: LIST_PADDING,
    scrollPaddingEnd: LIST_PADDING,
    overscan: 6,
    // Keep aria-activedescendant valid while the user scrolls independently of the selection.
    rangeExtractor(range) {
      const shown = defaultRangeExtractor(range);
      if (active >= 0 && !shown.includes(active)) {
        if (active < range.startIndex) shown.unshift(active);
        else shown.push(active);
      }
      return shown;
    },
  });

  const choose = (item: ComposerMenuItem) => {
    const field = textareaRef.current;
    if (!field || !trigger || item.disabled) return;
    const token = field.value.slice(trigger.start, trigger.end);
    const replace = (replacement: string) => {
      // The draft may have changed while a skill was read: the pick then has nothing left to replace.
      if (field.value.slice(trigger.start, trigger.end) !== token) return false;
      const next =
        item.kind === "skill" && trigger.kind === "command" && !trigger.atStart
          ? insertSkillCommand(field.value, trigger, replacement)
          : replaceTrigger(field.value, trigger, replacement);
      applyEdit(field, { text: next.text, start: next.caret, end: next.caret });
      return true;
    };
    if (item.kind === "expand") {
      if (!expandSkill || expanding) return;
      setExpanding(true);
      void expandSkill(item.value)
        .then((raw) => {
          const body = stripFrontmatter(raw);
          if (!body) throw new Error(t("The skill {name} has no instructions to insert.", { name: item.value }));
          if (!replace(body))
            throw new Error(t("The draft changed while {name} was read. Nothing was inserted.", { name: item.value }));
        })
        .catch(report)
        .finally(() => setExpanding(false));
      return;
    }
    if (!replace(item.insert)) return;
    if (item.kind === "pull-request") onPullRequest(Number(item.value));
    if (item.id === SECRET_COMMAND.id && !item.insert) onSecret?.();
    if (item.id === WRAPPED_COMMAND.id && !item.insert) onWrapped?.();
  };

  // Use PromptInput's menu contract so the focused textarea owns its ARIA relationships. Only a menu with rows takes
  // the keys: an empty one leaves Enter to the composer, and a private command typed during a turn still runs at once.
  const key = useRef<MenuHandle["handleKey"]>(() => false);
  key.current = (event) => {
    if (!open || event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return false;
    if (event.altKey || event.metaKey || event.ctrlKey || event.shiftKey) return false;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      const to = nextEnabled(items, active, event.key === "ArrowDown" ? 1 : -1);
      select(to);
      virtual.scrollToIndex(to, { align: "auto" });
    } else if (event.key === "Enter" || event.key === "Tab") {
      const item = items[active];
      if (!item) return false;
      // Enter sends a fully typed command through the usual submit path. A bare space
      // before choices still asks for the command panel. Tab always inserts the selection.
      if (
        event.key === "Enter" &&
        trigger.kind === "command" &&
        trigger.atStart &&
        item.insert &&
        (text === item.label || (argumentsForCommand.length && text.endsWith(" ")))
      )
        return false;
      choose(item);
    } else if (event.key === "Escape") dismiss(trigger.start);
    else return false;
    event.preventDefault();
    event.stopPropagation();
    return true;
  };

  useLayoutEffect(() => {
    if (open) setMenu({ listId, activeId: `${listId}-${active}`, handleKey: (event) => key.current(event) });
  }, [open, listId, active, setMenu]);
  useLayoutEffect(() => {
    if (open) return () => setMenu(null);
  }, [open, setMenu]);
  useEffect(() => {
    if (open) announce(kit.suggestions(items.length));
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- announce when the menu opens or its rows change count
  }, [open, items.length]);

  // What to say in place of rows: still reading, could not read, or nothing matches.
  const failed = kind === "mention" ? files.error : kind === "pull-request" ? (repo.error ?? pulls.error) : null;
  const loading =
    (kind === "mention" && files.isPending && files.fetchStatus === "fetching") ||
    (pulling && !unavailable && !repo.isError && (repo.isPending || pulls.isPending || links.isPending)) ||
    expanding;
  const note =
    !wanted || !kind
      ? null
      : expanding
        ? t(MENU_LOADING.expand!)
        : open
          ? null
          : loading
            ? kind in MENU_LOADING
              ? t(MENU_LOADING[kind]!)
              : null
            : pulling && unavailable
              ? emptyMenuText("pull-request", query, "unavailable", t)
              : failed
                ? kind === "pull-request"
                  ? emptyMenuText(
                      kind,
                      query,
                      /not available|no remote|not a git|no host/iu.test(String(failed)) ? "unavailable" : "error",
                      t,
                    )
                  : String(failed)
                : emptyMenuText(kind, query, "ready", t);

  // Escape closes a drawer that only says something, before anything else reads the key as Stop.
  const shown = wanted && (open || note !== null);
  const silent = shown && !open;
  const triggerStart = trigger?.start;
  useEffect(() => {
    const field = textareaRef.current;
    if (!silent || !field || triggerStart === undefined) return;
    const close = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      dismiss(triggerStart);
    };
    field.addEventListener("keydown", close, true);
    return () => field.removeEventListener("keydown", close, true);
  }, [silent, triggerStart, textareaRef]);

  const field = textareaRef.current;
  if (!shown || !kind || !field) return null;
  const label = t(MENU_LABELS[kind]);
  // The prompt form scrolls and clips its children. The popover lives outside that form, tracks it through resizing
  // and leaves both focus and the insertion point in the editor. It sits on the form's top edge, 22 px in from each
  // side, as T3 Code's drawer does (`ComposerCommandMenuLayer.tsx`); `composer-editor.css` has its surface.
  return (
    <Popover
      open
      modal={false}
      onOpenChange={(next, details) => {
        if (!next && details.reason === "escape-key" && trigger) dismiss(trigger.start);
      }}
    >
      <PopoverContent
        anchor={field.form ?? field}
        side="top"
        align="center"
        sideOffset={0}
        container={field.ownerDocument.body}
        initialFocus="none"
        finalFocus="none"
        aria-label={t("{label} suggestions", { label })}
        data-composer-menu={kind}
        className="flex min-w-0 flex-col"
        // The SDK exposes --available-height only on the positioned element.
        style={{ maxHeight: "min(18rem, var(--available-height, 40vh))" }}
      >
        {note !== null && (
          <p role={failed && !loading ? "alert" : "status"} className="px-5 pt-3.5 pb-7 text-xs text-secondary">
            {note}
          </p>
        )}
        {open && (
          <div
            id={listId}
            role="listbox"
            aria-label={label}
            aria-activedescendant={`${listId}-${active}`}
            tabIndex={0}
            // A scrollable listbox needs a keyboard entry point in Safari. The editor owns navigation, including Tab
            // for accepting the highlighted row.
            onFocus={() => field.focus({ preventScroll: true })}
            onMouseDown={(event) => event.preventDefault()}
            ref={setPanel}
            className="relative min-h-0 flex-auto overflow-y-auto overscroll-contain"
          >
            <div className="relative" style={{ height: virtual.getTotalSize() }}>
              <RowLight className="rounded-control" />
              {virtual.getVirtualItems().map((entry) => {
                const item = items[entry.index]!;
                const at = entry.index;
                const style = { height: rowHeight, top: entry.start };
                return (
                  <div
                    id={`${listId}-${at}`}
                    key={entry.key}
                    role="option"
                    aria-label={item.name}
                    aria-selected={at === active}
                    aria-disabled={item.disabled || undefined}
                    aria-posinset={at + 1}
                    aria-setsize={items.length}
                    data-highlighted={at === active ? "" : undefined}
                    data-kind={item.kind}
                    data-group={item.group}
                    className="composer-menu-row absolute inset-x-2 flex cursor-pointer items-center gap-2 rounded-control px-2 text-xs select-none"
                    style={style}
                    onMouseMove={() => {
                      if (!item.disabled && at !== active) select(at);
                    }}
                    onClick={() => choose(item)}
                  >
                    <Icon name={ICONS[item.kind]} className="size-4 shrink-0 text-secondary" />
                    <span className="max-w-[45%] min-w-0 shrink-0 truncate font-medium">{item.label}</span>
                    {item.description ? (
                      <span className="min-w-0 flex-1 truncate text-secondary">{t(item.description)}</span>
                    ) : (
                      <span className="flex-1" />
                    )}
                    {item.hint ? <span className="min-w-0 shrink truncate ps-2 text-muted">{t(item.hint)}</span> : null}
                  </div>
                );
              })}
            </div>
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}
