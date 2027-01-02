import {
  closeSearchPanel,
  findNext,
  findPrevious,
  getSearchQuery,
  replaceAll,
  replaceNext,
  search,
  SearchQuery,
  setSearchQuery,
} from "@codemirror/search";
import type { EditorState } from "@codemirror/state";
import { EditorView, runScopeHandlers } from "@codemirror/view";
import { cn } from "cn";
import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { FindBar, FindButton, type FindMatches } from "./find-bar";
import { useTranslation } from "./internationalization";

export type EditorFind = { view: EditorView; dom: HTMLElement; query: SearchQuery; matches: FindMatches | null };

/** Keeps the match clear of the bar, which lies over the first lines on screen. */
const scrollToMatch = ({ from }: { from: number }) => EditorView.scrollIntoView(from, { yMargin: 90 });

/** CodeMirror's search without its own panel: `onChange` gets the place for the shared find bar and what it shows. */
export const editorFind = (onChange: (find: EditorFind | null) => void) =>
  search({
    top: true,
    scrollToMatch,
    createPanel: (view) => {
      const dom = document.createElement("div");
      dom.className = "relative h-0";
      const publish = () => {
        const query = getSearchQuery(view.state);
        onChange({ view, dom, query, matches: countMatches(view.state, query) });
      };
      return {
        dom,
        top: true,
        mount: publish,
        update: ({ docChanged, selectionSet, startState, state }) => {
          if (docChanged || selectionSet || getSearchQuery(startState) !== getSearchQuery(state)) publish();
        },
        destroy: () => onChange(null),
      };
    },
  });

export function countMatches(state: EditorState, query: SearchQuery): FindMatches | null {
  if (!query.search) return null;
  const { from, to } = state.selection.main;
  const matches = { active: 0, total: 0 };
  if (!query.valid) return matches;
  const cursor = query.getCursor(state);
  for (let next = cursor.next(); !next.done; next = cursor.next()) {
    matches.total++;
    if (next.value.from === from && next.value.to === to) matches.active = matches.total;
  }
  return matches;
}

/** Takes the new query and goes to its first match from the caret on, or from the top when there is none below. */
export function searchFor(view: EditorView, query: SearchQuery) {
  view.dispatch({ effects: setSearchQuery.of(query) });
  if (!query.valid) return;
  const below = query.getCursor(view.state, view.state.selection.main.from).next();
  const found = below.done ? query.getCursor(view.state).next() : below;
  if (found.done) return;
  const { from, to } = found.value;
  view.dispatch({
    selection: { anchor: from, head: to },
    effects: scrollToMatch(found.value),
    userEvent: "select.search",
  });
}

export function EditorFindBar({
  find: { view, dom, query, matches },
  replacing,
  onReplacing,
}: {
  find: EditorFind;
  replacing: boolean;
  onReplacing: (replacing: boolean) => void;
}) {
  const t = useTranslation();
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    // CodeMirror looks for this attribute when Mod+F comes while the bar is open.
    field.current?.setAttribute("main-field", "true");
    field.current?.select();
  }, []);
  const change = (next: Partial<SearchQuery>) => searchFor(view, new SearchQuery({ ...query, ...next }));
  return createPortal(
    <div
      className="contents"
      onKeyDown={(event) => {
        if (!event.defaultPrevented && runScopeHandlers(view, event.nativeEvent, "search-panel"))
          event.preventDefault();
      }}
    >
      <FindBar
        label={t("Find in file")}
        className="w-[min(26rem,calc(100%-1.5rem))]"
        inputRef={field}
        query={query.search}
        matches={matches}
        onQuery={(text) => change({ search: text })}
        onStep={(by) => (by > 0 ? findNext : findPrevious)(view)}
        onClose={() => closeSearchPanel(view)}
        before={
          <FindButton
            label={t("Toggle replace")}
            icon={replacing ? "chevron-down" : "chevron-right"}
            expanded={replacing}
            onClick={() => onReplacing(!replacing)}
          />
        }
        options={
          <>
            <Option
              label={t("Match case")}
              on={query.caseSensitive}
              onChange={(caseSensitive) => change({ caseSensitive })}
            >
              Aa
            </Option>
            <Option label={t("Match whole word")} on={query.wholeWord} onChange={(wholeWord) => change({ wholeWord })}>
              <span className="underline underline-offset-2">ab</span>
            </Option>
            <Option label={t("Use regular expression")} on={query.regexp} onChange={(regexp) => change({ regexp })}>
              .*
            </Option>
          </>
        }
      >
        {replacing && (
          <div className="flex h-9 items-center gap-0.5 border-t border-foreground/10 ps-[calc(1.5rem+8px)]">
            <input
              aria-label={t("Replace")}
              placeholder={t("Replace")}
              spellCheck={false}
              autoComplete="off"
              value={query.replace}
              onChange={(event) =>
                view.dispatch({
                  effects: setSearchQuery.of(new SearchQuery({ ...query, replace: event.target.value })),
                })
              }
              onKeyDown={(event) => {
                if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
                event.preventDefault();
                replaceNext(view);
              }}
              className="min-w-0 flex-1 bg-transparent ps-1 pe-2 text-sm outline-none placeholder:text-muted"
            />
            <ReplaceButton disabled={!matches?.total} onClick={() => replaceNext(view)}>
              {t("Replace")}
            </ReplaceButton>
            <ReplaceButton disabled={!matches?.total} onClick={() => replaceAll(view)}>
              {t("Replace all")}
            </ReplaceButton>
          </div>
        )}
      </FindBar>
    </div>,
    dom,
  );
}

const quiet = "shrink-0 cursor-pointer rounded-md text-xs hover:bg-surface-muted hover:text-foreground";

function Option({
  label,
  on,
  onChange,
  children,
}: {
  label: string;
  on: boolean;
  onChange: (on: boolean) => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={on}
      onClick={() => onChange(!on)}
      className={cn(
        quiet,
        "flex size-6 items-center justify-center",
        on ? "bg-surface-muted text-accent" : "text-muted",
      )}
    >
      {children}
    </button>
  );
}

function ReplaceButton({
  disabled,
  onClick,
  children,
}: {
  disabled: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      onClick={onClick}
      className={cn(quiet, "h-6 px-2 text-secondary disabled:pointer-events-none disabled:opacity-50")}
    >
      {children}
    </button>
  );
}
