// What stands over a diff: what it compares, how it is drawn, and the menu of what is asked for less often.
import { useDiffReviewSurface } from "@rokartur/ui/diff-review";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuShortcut,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useRef, type ComponentProps, type ReactNode } from "react";
import { relativeTime } from "./diagnostics-model";
import { BasePicker } from "./diff-base-picker";
import "./diff-body.css";
import { commitUrl } from "./diff-refs";
import { DiffStat } from "./diff-stat";
import { forgeRepo } from "./forge-ipc";
import { GlyphButton } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { titledKey } from "./key-title";
import { label, parse } from "./keys";
import type { CheckoutInfo, DiffScope, EvalBuilderMode, ReviewSnapshot } from "./review-ipc";
import { checkoutName, sameScope, scopeName } from "./review-model";
import { SlidingFill } from "./sliding-fill";

type Props = {
  session: string;
  snapshot: ReviewSnapshot;
  scope: DiffScope;
  onScope: (scope: DiffScope) => void;
  checkouts: CheckoutInfo[];
  checkout: string | null;
  onCheckout: (path: string) => void;
  loading: boolean;
  onRefresh: () => void;
  folded: boolean;
  onFold: (folded: boolean) => void;
  ignoreWhitespace: boolean;
  /** Undefined where every line has to show. */
  onIgnoreWhitespace?: (ignore: boolean) => void;
  tests?: { hidden: boolean; count: number; toggle: () => void };
  tree: boolean;
  onTree: () => void;
  more: MoreProps;
};
type MoreProps = {
  onFind: () => void;
  markWhitespace: boolean;
  onMarkWhitespace: () => void;
  /** Undefined where nothing can be committed. */
  commit?: { shown: boolean; toggle: () => void };
  /** Undefined where the agent of the thread cannot review what is shown. */
  review?: { disabled: boolean; run: () => void };
  evalDisabled: boolean;
  onEval: (mode: EvalBuilderMode) => void;
  finish?: { disabled: boolean; run: (merge: boolean) => void };
};

export function DiffHeader({
  session,
  snapshot,
  scope,
  onScope,
  checkouts,
  checkout,
  onCheckout,
  more,
  ...props
}: Props) {
  const t = useTranslation();
  const { state } = useDiffReviewSurface();
  const { summary, files } = state.review;
  const repo = useQuery({
    queryKey: ["forge-repo", session],
    queryFn: () => forgeRepo({ session }),
    staleTime: 60_000,
    retry: false,
  });
  const urlOf = (sha: string) => commitUrl(repo.data, sha);
  const open = (url: string) => void openLink(session, url);
  const shown = scope.kind === "commit" ? urlOf(scope.sha) : undefined;
  const many = checkouts.length > 1;
  // Under 520 px what the toolbar can do without gives its room to the names.
  const wide = (many || scope.kind === "branch") && "@max-[520px]/diff-review:hidden";
  return (
    <div
      data-slot="diff-review-toolbar"
      className="mb-3 flex h-7 flex-none items-center justify-between gap-2 px-2 text-xs"
    >
      <div className="@container/names flex min-w-0 flex-1 items-center gap-3">
        <ScopeMenu
          scope={scope}
          snapshot={snapshot}
          onScope={onScope}
          urlOf={urlOf}
          open={open}
          className={scope.kind === "commit" || many ? undefined : "flex-none"}
        />
        {scope.kind === "commit" &&
          (shown ? (
            <button
              type="button"
              title={shown}
              onClick={() => open(shown)}
              className="flex-none font-mono text-muted underline underline-offset-4"
            >
              {scope.sha.slice(0, 7)}
            </button>
          ) : (
            <span className="flex-none font-mono text-muted">{scope.sha.slice(0, 7)}</span>
          ))}
        {many && <CheckoutMenu checkouts={checkouts} checkout={checkout} onCheckout={onCheckout} />}
        {scope.kind === "branch" && <Compared against={scope.against} snapshot={snapshot} onScope={onScope} />}
      </div>
      <div className="flex flex-none items-center gap-0.5">
        {files.length > 0 && (
          <DiffStat
            added={summary.added}
            removed={summary.removed}
            className={cn("mr-1 @max-[400px]/diff-review:hidden", wide)}
          />
        )}
        <Tool
          icon="refresh-cw"
          label={t(props.loading ? "Refreshing diff" : "Refresh diff")}
          title={props.loading ? undefined : titledKey(t("Refresh diff"), "mod+shift+r")}
          disabled={props.loading}
          onClick={props.onRefresh}
        />
        {files.length > 0 && (
          <Tool
            icon={props.folded ? "chevrons-up-down" : "chevrons-down-up"}
            label={t(props.folded ? "Expand all files" : "Collapse all files")}
            onClick={() => props.onFold(!props.folded)}
          />
        )}
        <LayoutSwitch className={wide || undefined} />
        <WrapTool />
        <Tool
          icon="pilcrow"
          label={t(props.ignoreWhitespace ? "Show whitespace changes" : "Hide whitespace changes")}
          aria-pressed={props.ignoreWhitespace}
          disabled={!props.onIgnoreWhitespace}
          onClick={() => props.onIgnoreWhitespace?.(!props.ignoreWhitespace)}
        />
        {props.tests && (
          <Tool
            icon="flask-conical"
            label={t("Hide test files")}
            title={
              props.tests.hidden
                ? props.tests.count === 1
                  ? t("Show 1 hidden test file")
                  : t("Show {count} hidden test files", { count: props.tests.count })
                : t("Hide test files")
            }
            aria-pressed={props.tests.hidden}
            onClick={props.tests.toggle}
          />
        )}
        <Tool
          icon="list-tree"
          label={t(props.tree ? "Hide file tree" : "Show file tree")}
          aria-pressed={props.tree}
          onClick={props.onTree}
        />
        <More {...more} />
      </div>
    </div>
  );
}

export function Tool(props: ComponentProps<typeof GlyphButton>) {
  return (
    <GlyphButton
      {...props}
      className="size-7 min-h-7! rounded-md text-muted hover:text-foreground aria-pressed:bg-foreground/4 aria-pressed:text-foreground"
    />
  );
}

export function LayoutSwitch({ className }: { className?: string }) {
  const t = useTranslation();
  const { state, actions } = useDiffReviewSurface();
  const split = state.layout === "split";
  return (
    <div role="group" aria-label={t("Diff layout")} className={cn("segments", className)}>
      <SlidingFill of={split ? "columns-2" : "rows-2"} />
      <LayoutButton
        icon="rows-2"
        label={t("Stacked diff view")}
        pressed={!split}
        onClick={() => actions.setLayout("unified")}
      />
      <LayoutButton
        icon="columns-2"
        label={t("Split diff view")}
        pressed={split}
        onClick={() => actions.setLayout("split")}
      />
    </div>
  );
}

export function WrapTool() {
  const t = useTranslation();
  const { state, actions } = useDiffReviewSurface();
  return (
    <Tool
      icon="wrap-text"
      label={t(state.wrap ? "Disable diff line wrapping" : "Enable diff line wrapping")}
      aria-pressed={state.wrap}
      onClick={() => actions.setWrap(!state.wrap)}
    />
  );
}

function LayoutButton({
  icon,
  label,
  pressed,
  ...props
}: ComponentProps<"button"> & { icon: "rows-2" | "columns-2"; label: string; pressed: boolean }) {
  return (
    <button data-key={icon} type="button" aria-label={label} title={label} aria-pressed={pressed} {...props}>
      <Icon name={icon} className="size-3.5" />
    </button>
  );
}

const NAME =
  "flex h-6 min-w-14 items-center gap-1.5 rounded-control px-2 text-xs font-medium hover:bg-foreground/4 aria-expanded:bg-foreground/4";

function NameTrigger({ className, children, ...props }: ComponentProps<typeof MenuTrigger> & { children: ReactNode }) {
  return (
    <MenuTrigger {...props} className={cn(NAME, className)}>
      <span className="min-w-0 truncate">{children}</span>
      <Icon name="chevron-down" className="-mx-0.5 size-3.5 flex-none opacity-70" />
    </MenuTrigger>
  );
}

function Choice({ chosen, onSelect, children }: { chosen: boolean; onSelect: () => void; children: ReactNode }) {
  return (
    <MenuItem role="menuitemradio" aria-checked={chosen} onSelect={onSelect}>
      {children}
      <Icon name="check" className={cn("ml-auto size-4 flex-none", !chosen && "invisible")} />
    </MenuItem>
  );
}

function ScopeMenu({
  scope,
  snapshot,
  onScope,
  urlOf,
  open,
  className,
}: Pick<Props, "scope" | "snapshot" | "onScope"> & {
  urlOf: (sha: string) => string | undefined;
  open: (url: string) => void;
  className?: string;
}) {
  const t = useTranslation();
  const locale = useLocale();
  const choice = (next: DiffScope, children: ReactNode, key?: string | number) => (
    <Choice key={key} chosen={sameScope(scope, next)} onSelect={() => onScope(next)}>
      {children}
    </Choice>
  );
  const name = t(scopeName(scope, snapshot.commits));
  return (
    <Menu>
      <NameTrigger aria-label={t("Diff scope: {name}", { name })} className={cn("bg-foreground/3", className)}>
        {name}
      </NameTrigger>
      <MenuContent align="start">
        {choice({ kind: "branch", against: scope.kind === "branch" ? scope.against : null }, t("Changes"))}
        {choice({ kind: "uncommitted" }, t("Uncommitted"))}
        {snapshot.turns.length > 0 && choice({ kind: "turn", turn_index: null }, t("Latest turn"))}
        {snapshot.turns.length > 0 && (
          <MenuSub>
            <MenuSubTrigger>{t("Turn")}</MenuSubTrigger>
            <MenuSubContent className="max-h-80 max-w-96">
              {snapshot.turns.toReversed().map(({ index, prompt, at }) =>
                choice(
                  { kind: "turn", turn_index: index },
                  <>
                    <span className="flex-none">{t("Turn {number}", { number: index + 1 })}</span>
                    <span className="min-w-0 flex-1 truncate text-xs text-muted">{prompt}</span>
                    {!!at && (
                      <span className="flex-none text-xs text-muted tabular-nums">{locale.time(new Date(at))}</span>
                    )}
                  </>,
                  index,
                ),
              )}
            </MenuSubContent>
          </MenuSub>
        )}
        <MenuSub>
          <MenuSubTrigger>{t("Commits")}</MenuSubTrigger>
          <MenuSubContent className="max-h-80 w-96">
            {snapshot.commits.map(({ sha, short_sha, subject, committed_at }) => {
              const url = urlOf(sha);
              const chosen = scope.kind === "commit" && scope.sha === sha;
              return (
                <div key={sha} className={cn("flex items-center rounded-md", chosen && "bg-foreground/8")}>
                  <MenuItem
                    role="menuitemradio"
                    aria-checked={chosen}
                    title={subject}
                    // The commit already shown leads back to all of them.
                    onSelect={() => onScope(chosen ? { kind: "branch", against: null } : { kind: "commit", sha })}
                    className="min-w-0 flex-1 gap-3"
                  >
                    <span className="min-w-0 flex-1 truncate">{subject}</span>
                    <span className="flex-none text-xs text-muted tabular-nums">
                      {relativeTime(Date.now() - Date.parse(committed_at), t).label}
                    </span>
                  </MenuItem>
                  {url ? (
                    <MenuItem
                      aria-label={t("Open commit {sha}", { sha: short_sha })}
                      onSelect={() => open(url)}
                      className="flex-none font-mono text-xs text-muted underline underline-offset-4"
                    >
                      {short_sha}
                    </MenuItem>
                  ) : (
                    <span className="flex-none px-2 font-mono text-xs text-muted">{short_sha}</span>
                  )}
                </div>
              );
            })}
            {snapshot.commits.length === 0 && <MenuItem disabled>{t("No commits on this branch.")}</MenuItem>}
          </MenuSubContent>
        </MenuSub>
        <MenuSeparator />
        {choice({ kind: "unstaged" }, t("Unstaged"))}
        {choice({ kind: "staged" }, t("Staged"))}
        {choice({ kind: "session" }, t("This thread"))}
      </MenuContent>
    </Menu>
  );
}

/** "feature -> main", whose second name chooses another base. */
function Compared({
  against,
  snapshot,
  onScope,
}: Pick<Props, "snapshot" | "onScope"> & { against: string | null | undefined }) {
  const t = useTranslation();
  const head = snapshot.branch || "HEAD";
  const base = against ?? (snapshot.start_from || t("Start commit"));
  return (
    <div className="flex min-w-0 items-center gap-2 overflow-hidden text-muted @max-[150px]/names:hidden">
      <span className="flex min-w-0 items-center gap-2 @max-[320px]/names:hidden">
        <span className="max-w-48 min-w-12 truncate" title={`${head} → ${base}`}>
          {head}
        </span>
        <Icon name="arrow-right" className="size-3.5 flex-none opacity-70" />
      </span>
      <span aria-hidden className="hidden @max-[320px]/names:inline" title={`${head} → ${base}`}>
        {t("vs")}
      </span>
      <BasePicker
        against={against ?? null}
        refs={snapshot.refs}
        onPick={(next) => onScope({ kind: "branch", against: next })}
        label={t("Change comparison target. Currently {base}", { base })}
        className={cn(NAME, "max-w-48 min-w-9 text-muted hover:text-foreground")}
      >
        <span className="min-w-0 truncate">{base}</span>
        <Icon name="chevron-down" className="-mx-0.5 size-3.5 flex-none opacity-70" />
      </BasePicker>
    </div>
  );
}

function CheckoutMenu({ checkouts, checkout, onCheckout }: Pick<Props, "checkouts" | "checkout" | "onCheckout">) {
  const t = useTranslation();
  const own = checkouts.find(({ path, is_current }) => (checkout === null ? is_current : path === checkout));
  const name = own?.repo_name ?? t("Checkout");
  return (
    <Menu>
      <NameTrigger aria-label={t("Repository: {name}", { name })} className="max-w-48 text-muted hover:text-foreground">
        {name}
      </NameTrigger>
      <MenuContent align="start" className="max-h-80">
        {checkouts.map((entry) => (
          <Choice key={entry.path} chosen={entry === own} onSelect={() => onCheckout(entry.path)}>
            {checkoutName(entry)}
          </Choice>
        ))}
      </MenuContent>
    </Menu>
  );
}

function More({ onFind, markWhitespace, onMarkWhitespace, commit, review, evalDisabled, onEval, finish }: MoreProps) {
  const t = useTranslation();
  const trigger = useRef<HTMLButtonElement>(null);
  // The find bar takes the keyboard, which the menu would otherwise give back to its button.
  const finds = useRef(false);
  return (
    <Menu>
      <MenuTrigger
        ref={trigger}
        aria-label={t("More diff actions")}
        title={t("More diff actions")}
        className="flex h-7 w-4.5 flex-none items-center justify-center rounded-md text-muted hover:bg-foreground/4 hover:text-foreground aria-expanded:bg-foreground/4"
      >
        <Icon name="ellipsis" className="size-3.5" />
      </MenuTrigger>
      <MenuContent
        align="end"
        finalFocus={() => {
          const found = finds.current;
          finds.current = false;
          return found
            ? trigger.current?.closest("[data-diff-review]")?.querySelector<HTMLElement>(".find-bar input")
            : trigger.current;
        }}
      >
        <MenuItem
          onSelect={() => {
            finds.current = true;
            onFind();
          }}
        >
          <Icon name="search" className="size-4" />
          {t("Find in diff")}
          <MenuShortcut>{label(parse("mod+f")!)}</MenuShortcut>
        </MenuItem>
        <MenuCheckboxItem value="mark" checked={markWhitespace} onCheckedChange={onMarkWhitespace}>
          {t("Mark tabs and trailing whitespace")}
        </MenuCheckboxItem>
        {commit && (
          <MenuItem onSelect={commit.toggle}>
            <Icon name="git-commit-horizontal" className="size-4" />
            {t(commit.shown ? "Hide commit form" : "Commit changes…")}
          </MenuItem>
        )}
        <MenuSeparator />
        {review && (
          <MenuItem disabled={review.disabled} onSelect={review.run}>
            <Icon name="wand-sparkles" className="size-4" />
            {t("Review changes")}
          </MenuItem>
        )}
        <MenuSub>
          <MenuSubTrigger disabled={evalDisabled}>
            <Icon name="wand-sparkles" className="size-4" />
            Eval Builder
          </MenuSubTrigger>
          <MenuSubContent>
            <MenuItem onSelect={() => onEval("code-review")}>{t("Run /eval-builder (code review)")}</MenuItem>
            <MenuItem onSelect={() => onEval("reviewer")}>{t("Run /eval-builder reviewer (auto-mode)")}</MenuItem>
          </MenuSubContent>
        </MenuSub>
        {finish && (
          <>
            <MenuSeparator />
            <MenuItem disabled={finish.disabled} onSelect={() => finish.run(true)}>
              <Icon name="git-merge" className="size-4" />
              {t("Merge worktree")}
            </MenuItem>
            <MenuItem variant="danger" disabled={finish.disabled} onSelect={() => finish.run(false)}>
              <Icon name="delete" className="size-4" />
              {t("Discard worktree")}
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}
