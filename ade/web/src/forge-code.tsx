// The Code tab of a pull request: its diff with line comments drafted on it, files ticked off as viewed, and the guide's
// stops one at a time. After T3 Code's PullRequestCodeTab.tsx at 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT license
// in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Menu, MenuContent, MenuItem, MenuRadioGroup, MenuRadioItem, MenuTrigger } from "@rokartur/ui/menu";
import {
  DiffReviewBody,
  DiffReviewRoot,
  parsePatch,
  useDiffReviewSurface,
  type DiffComment,
  type ReviewFile,
} from "@rokartur/ui/diff-review";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useMemo, useRef, useState, type ReactNode } from "react";
import { DiffFileHeader } from "./diff-file-header";
import { DiffFileTree, FilesHeader } from "./diff-file-tree";
import { LayoutSwitch, Tool, WrapTool } from "./diff-header";
import { LargeDiffFiles, usePreferredWrap } from "./diff-large";
import type { DiffBlock } from "./diff-large-model";
import { ExplorerColumn } from "./file-explorer-pane";
import { forgeCi, type ForgeEvent, type ForgeItem, type Stop } from "./forge-ipc";
import { can, commitsOf, itemOf } from "./forge-panel-model";
import { Hint, type Act, type Shown } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { isTestFile, type DiffSearchMatch } from "./review-model";
import { DiffVoice } from "./review-voice";
import { Rolled } from "./rolled";
import { devicePreferences, useDevicePreferences } from "./settings-store";

const TREE_KEY = "ade.forge.fileTreeOpen";
const NONE_VIEWED: ReadonlySet<string> = new Set();

export function CodeTab({
  shown,
  scope,
  number,
  busy,
  act,
  commit,
  setCommit,
  drafts,
  setDrafts,
  guide,
  at,
  setAt,
  leave,
}: Shown & {
  /** The commit whose diff shows; empty for the whole change. */
  commit: string;
  setCommit: (oid: string) => void;
  drafts: DiffComment[];
  setDrafts: (drafts: DiffComment[]) => void;
  guide: Stop[];
  at: number;
  setAt: (at: number) => void;
  /** Ends the walk through the guide. */
  leave: () => void;
}) {
  const t = useTranslation();
  const { diffLayout } = useDevicePreferences();
  const container = useRef<HTMLDivElement>(null);
  const [hideTests, setHideTests] = useState(false);
  const commits = commitsOf(shown);
  // A push may have taken the commit away: the whole change shows then.
  const picked = commits.find(({ id }) => id === commit);
  const read = useQuery({
    queryKey: ["forge-commit", itemOf(shown).url, commit],
    queryFn: () => forgeCi(scope, number, { type: "commit", oid: commit }),
    enabled: !!picked,
    staleTime: Infinity,
    retry: false,
  });
  const patch = picked ? (read.data ?? "") : shown.patch;
  const all = useMemo(() => parsePatch(patch), [patch]);
  const files = useMemo(() => (hideTests ? all.filter(({ path }) => !isTestFile(path)) : all), [all, hideTests]);
  const stop = picked ? undefined : guide[at];
  const comments = stop ? [...drafts, stopNote(stop, at, t("Guide"))] : drafts;
  const problem = picked ? read.error && String(read.error) : itemOf(shown).patchError;
  let none = "No files to show.";
  if (picked) none = read.isPending ? "Loading diff…" : "This commit has no file changes.";
  return (
    <div ref={container} className="flex min-h-0 flex-1 flex-col">
      <DiffVoice container={container} />
      {problem && (
        <p role="alert" className="px-4 py-3 text-sm whitespace-pre-wrap text-danger">
          {problem}
        </p>
      )}
      <DiffReviewRoot
        key={picked?.id}
        files={files}
        view={diffLayout === "split" ? "split" : "unified"}
        onViewChange={(view) => devicePreferences.set({ diffLayout: view === "split" ? "split" : "stacked" })}
        largeDiffLines={Number.MAX_SAFE_INTEGER}
        readOnly={!!picked || !can(shown, "line_comments")}
        comments={picked ? [] : comments}
        onCommentsChange={
          picked ? undefined : (next) => setDrafts(next.filter((comment) => !comment.id.startsWith("guide-")))
        }
        author={{ name: t("You") }}
        className="min-h-0 flex-1"
      >
        <Files
          shown={shown}
          busy={busy}
          act={act}
          whole={!picked}
          none={problem ? "" : t(none)}
          scope={commits.length > 0 && <CommitMenu commits={commits} picked={picked} pick={setCommit} />}
          tests={{
            any: all.some(({ path }) => isTestFile(path)),
            hidden: all.length - files.length,
            hide: hideTests,
            setHide: setHideTests,
          }}
          stop={stop}
          walk={
            stop && (
              <div className="flex flex-none items-center gap-2 border-b border-border/60 px-4 py-1.5 text-xs">
                <Button variant="ghost" size="sm" disabled={at === 0} onClick={() => setAt(at - 1)}>
                  {t("Previous")}
                </Button>
                <span role="status" className="min-w-0 flex-1 truncate">
                  {t("Stop {at} of {count}", { at: at + 1, count: guide.length })}: {stop.path}:{stop.line}
                </span>
                <Button variant="ghost" size="sm" disabled={at + 1 === guide.length} onClick={() => setAt(at + 1)}>
                  {t("Next")}
                </Button>
                <Button variant="ghost" size="sm" onClick={leave}>
                  {t("Done")}
                </Button>
              </div>
            )
          }
        />
      </DiffReviewRoot>
    </div>
  );
}

/** How many commits the menu starts with, and adds at a time. */
const COMMITS = 10;

/** What the diff covers: every commit, or one of them, the newest first. */
function CommitMenu({
  commits,
  picked,
  pick,
}: {
  commits: ForgeEvent[];
  picked: ForgeEvent | undefined;
  pick: (oid: string) => void;
}) {
  const t = useTranslation();
  const [many, setMany] = useState(COMMITS);
  const name = picked ? picked.text : t("All commits");
  return (
    <Menu>
      <MenuTrigger
        aria-label={t("Diff scope: {scope}", { scope: name })}
        render={
          <Button
            variant="secondary"
            size="sm"
            className="h-6 min-h-6 max-w-64 min-w-0 shrink-[999] gap-1 rounded-md px-2 text-xs"
          >
            <span className={cn("truncate", picked && "hidden @xl:inline")}>{name}</span>
            {picked && <span className="truncate font-mono @xl:hidden">{picked.id.slice(0, 7)}</span>}
            <Icon name="chevron-down" className="size-3.5 flex-none opacity-70" />
          </Button>
        }
      />
      <MenuContent align="start" className="max-w-[min(28rem,calc(100vw-2rem))]">
        <MenuRadioGroup value={picked?.id ?? "all"} onValueChange={(id) => pick(id === "all" ? "" : id)}>
          <MenuRadioItem value="all" closeOnSelect>
            {t("All commits")}
          </MenuRadioItem>
          {commits.slice(0, many).map(({ id, text }) => (
            <MenuRadioItem key={id} value={id} closeOnSelect>
              <span className="flex min-w-0 flex-1 items-center gap-2" title={text}>
                <span className="min-w-0 truncate">{text}</span>
                <span className="ml-auto flex-none font-mono text-xs text-muted">{id.slice(0, 7)}</span>
              </span>
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
        {commits.length > many && (
          <MenuItem closeOnSelect={false} onSelect={() => setMany(many + COMMITS)}>
            <span className="text-muted">{t("Show more ({count} left)", { count: commits.length - many })}</span>
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}

const stopNote = (stop: Stop, at: number, name: string): DiffComment => ({
  id: `guide-${at}`,
  path: stop.path,
  side: "new",
  startSide: "new",
  lines: { start: stop.line, end: stop.line },
  excerpt: "",
  text: stop.note,
  createdAt: 0,
  author: { name },
  readOnly: true,
});

function stopLine(files: readonly ReviewFile[], stop: Stop | undefined): DiffSearchMatch | null {
  if (!stop) return null;
  const hunks = files.find((file) => file.path === stop.path)?.hunks ?? [];
  const hunkIndex = hunks.findIndex((hunk) => hunk.rows.some((row) => row.new === stop.line));
  if (hunkIndex < 0) return null;
  return { filePath: stop.path, hunkIndex, rowIndex: 0, lineNumber: stop.line, side: "new", text: "" };
}

function Files({
  shown,
  busy,
  act,
  whole,
  none,
  scope,
  tests,
  stop,
  walk,
}: {
  shown: ForgeItem;
  busy: boolean;
  act: Act;
  /** The whole change shows, which alone takes comments and ticks. */
  whole: boolean;
  /** What stands in the place of the files when there are none. */
  none: string;
  scope: ReactNode;
  tests: { any: boolean; hidden: number; hide: boolean; setHide: (hide: boolean) => void };
  stop: Stop | undefined;
  walk: ReactNode;
}) {
  const t = useTranslation();
  const { state, actions } = useDiffReviewSurface();
  usePreferredWrap();
  const { files } = state.review;
  const [fold, setFold] = useState({ folded: false, presses: 0 });
  const [tree, setTree] = useState(() => localStorage.getItem(TREE_KEY) === "true");
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());
  const [selected, setSelected] = useState<{ path: string } | null>(null);
  // What was just ticked shows so at once; the host's answer takes over.
  const [ticked, setTicked] = useState<{ path: string; viewed: boolean }>();
  const { changedSinceViewed } = itemOf(shown);
  const viewed = useMemo(() => {
    const paths = new Set(shown.viewed);
    if (ticked?.viewed) paths.add(ticked.path);
    if (ticked && !ticked.viewed) paths.delete(ticked.path);
    return paths;
  }, [shown.viewed, ticked]);
  const match = useMemo(() => stopLine(files, stop), [files, stop]);
  const marks = whole && can(shown, "viewed");
  const count = files.length;

  const tick = async (path: string, next: boolean) => {
    setTicked({ path, viewed: next });
    await act({ type: "viewed", path, viewed: next });
    setTicked(undefined);
  };
  const header = (file: ReviewFile, block: DiffBlock, onToggle: () => void) => (
    <DiffFileHeader file={file} expanded={block.expanded} onToggle={onToggle}>
      {marks && (
        <Viewed
          path={file.path}
          viewed={viewed.has(file.path)}
          changed={!viewed.has(file.path) && changedSinceViewed?.includes(file.path) === true}
          busy={busy}
          tick={tick}
        />
      )}
    </DiffFileHeader>
  );

  return (
    <>
      <div className="@container flex h-10 flex-none items-center justify-between gap-2 border-b border-border/60 px-4 text-xs text-muted">
        <div className="flex min-w-0 flex-1 items-center gap-2 whitespace-nowrap tabular-nums">
          {scope}
          <span>{t(count === 1 ? "{count} file" : "{count} files", { count })}</span>
          {tests.hidden > 0 && (
            <button
              type="button"
              className="hidden rounded-sm hover:text-foreground hover:underline @2xl:inline"
              onClick={() => tests.setHide(false)}
            >
              {t(tests.hidden === 1 ? "1 test file hidden" : "{count} test files hidden", { count: tests.hidden })}
            </button>
          )}
          {marks && count > 0 && (
            <span className="truncate">
              <Rolled value={files.filter(({ path }) => viewed.has(path)).length} /> / {count}{" "}
              <span className="@max-sm:hidden">{t("viewed")}</span>
            </span>
          )}
          {!whole && can(shown, "line_comments") && (
            <Hint text={t("A comment is anchored to the whole change, so switch to All commits to write one.")}>
              <span
                role="img"
                tabIndex={0}
                aria-label={t("Line comments are written from the whole change")}
                className="flex flex-none rounded-sm"
              >
                <Icon name="message-square-off" className="size-3.5" />
              </span>
            </Hint>
          )}
        </div>
        <div className="flex flex-none items-center gap-1">
          <Tool
            icon="pilcrow"
            label={t(state.hideWhitespace ? "Show whitespace changes" : "Hide whitespace changes")}
            aria-pressed={state.hideWhitespace}
            onClick={() => actions.setHideWhitespace(!state.hideWhitespace)}
          />
          <LayoutSwitch />
          <WrapTool />
          <Tool
            icon={fold.folded ? "chevrons-up-down" : "chevrons-down-up"}
            label={t(fold.folded ? "Expand all files" : "Collapse all files")}
            disabled={count === 0}
            onClick={() => setFold({ folded: !fold.folded, presses: fold.presses + 1 })}
          />
          {tests.any && (
            <Tool
              icon="flask-conical"
              label={t(tests.hide ? "Show test files" : "Hide test files")}
              aria-pressed={tests.hide}
              onClick={() => tests.setHide(!tests.hide)}
            />
          )}
          <Tool
            icon="list-tree"
            label={t(tree ? "Hide file tree" : "Show file tree")}
            aria-pressed={tree}
            onClick={() => {
              setTree(!tree);
              localStorage.setItem(TREE_KEY, String(!tree));
            }}
          />
        </div>
      </div>
      {walk}
      <DiffReviewBody className="relative overflow-hidden pt-2">
        {count > 0 ? (
          <LargeDiffFiles
            key={fold.presses}
            collapsed={fold.folded}
            folded={whole ? viewed : NONE_VIEWED}
            header={header}
            match={match}
            selected={selected}
          />
        ) : (
          <p className="flex min-w-0 flex-1 items-center justify-center p-5 text-xs text-muted">{none}</p>
        )}
        {tree && (
          <ExplorerColumn
            label={t("Changed files")}
            resize={t("Resize changed files")}
            widthKey="ade.diff.fileTreeWidth"
            part={0.4}
          >
            <div className="flex h-full flex-col">
              <FilesHeader files={files} closed={closed} onClosed={setClosed} />
              <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-1.5">
                <DiffFileTree
                  files={files}
                  active={state.activeFile}
                  onSelect={(file) => {
                    actions.selectFile(file.id);
                    setSelected({ path: file.path });
                  }}
                  closed={closed}
                  onClosed={setClosed}
                />
              </div>
            </div>
          </ExplorerColumn>
        )}
      </DiffReviewBody>
    </>
  );
}

function Viewed({
  path,
  viewed,
  changed,
  busy,
  tick,
}: {
  path: string;
  viewed: boolean;
  changed: boolean;
  busy: boolean;
  tick: (path: string, viewed: boolean) => Promise<void>;
}) {
  const t = useTranslation();
  const name = t(changed ? "Changed" : "Viewed");
  return (
    <label className="ml-1.5 flex h-8 w-18 flex-none cursor-pointer items-center gap-1.5 text-[10px] leading-4 text-muted select-none [&>div]:-mx-1.75 [&>div]:flex-none">
      <Checkbox
        aria-label={`${name}: ${path}`}
        checked={viewed}
        disabled={busy}
        onCheckedChange={(next) => void tick(path, next)}
      />
      {changed ? (
        <Hint text={t("This file has been pushed to since you marked it viewed.")}>
          <span className="text-warning">{name}</span>
        </Hint>
      ) : (
        <span>{name}</span>
      )}
    </label>
  );
}
