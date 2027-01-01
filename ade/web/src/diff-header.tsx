// What stands over a diff: what it compares, how it is drawn, and the menu of what is asked for less often.
import { Button, buttonClass } from "@rokartur/ui/button";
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
import { motionTokens } from "@rokartur/ui/motion";
import { cn } from "cn";
import { motion, useReducedMotion } from "motion/react";
import { useId, useRef, type ComponentProps, type ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titledKey } from "./key-title";
import { label, parse } from "./keys";
import type { CheckoutInfo, DiffScope, EvalBuilderMode, ReviewSnapshot } from "./review-ipc";
import { checkoutName, plural, sameScope, scopeName } from "./review-model";

type Props = {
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
  onIgnoreWhitespace: (ignore: boolean) => void;
  tests?: { hidden: boolean; count: number; toggle: () => void };
  tree: boolean;
  onTree: () => void;
  more: MoreProps;
};
type MoreProps = {
  onFind: () => void;
  markWhitespace: boolean;
  onMarkWhitespace: () => void;
  /** Undefined where the agent of the thread cannot review what is shown. */
  review?: { disabled: boolean; run: () => void };
  evalDisabled: boolean;
  onEval: (mode: EvalBuilderMode) => void;
  finish?: { disabled: boolean; run: (merge: boolean) => void };
};

export function DiffHeader({ snapshot, scope, onScope, checkouts, checkout, onCheckout, more, ...props }: Props) {
  const t = useTranslation();
  const thumb = useId();
  const { state, actions } = useDiffReviewSurface();
  const { summary, files } = state.review;
  const many = checkouts.length > 1;
  // Under 520 px, or 470 px with one name, what the toolbar can do without gives its room to the names.
  const wide = many || scope.kind === "branch" ? "@max-[520px]/diff-review:hidden" : "@max-[470px]/diff-review:hidden";
  const split = state.layout === "split";
  const wrapped = state.wrap || split;
  return (
    <div
      data-slot="diff-review-toolbar"
      className="mb-3 flex h-7 flex-none items-center justify-between gap-2 px-4 text-xs"
    >
      <div className="@container/names flex min-w-0 flex-1 items-center gap-3">
        <ScopeMenu
          scope={scope}
          snapshot={snapshot}
          onScope={onScope}
          className={scope.kind === "branch" && !many ? "flex-none" : undefined}
        />
        {scope.kind === "commit" && <span className="flex-none font-mono text-muted">{scope.sha.slice(0, 7)}</span>}
        {many && <CheckoutMenu checkouts={checkouts} checkout={checkout} onCheckout={onCheckout} />}
        {scope.kind === "branch" && <Compared against={scope.against} snapshot={snapshot} onScope={onScope} />}
      </div>
      <div className="flex flex-none items-center gap-0.5">
        {files.length > 0 && (
          <span className={cn("mr-1 flex flex-none gap-1 font-mono text-2xs tabular-nums", wide)}>
            <span className="text-success">+{summary.added.toLocaleString()}</span>
            <span className="text-danger">−{summary.removed.toLocaleString()}</span>
          </span>
        )}
        <Tool
          icon="refresh-cw"
          label={props.loading ? "Refreshing diff" : "Refresh diff"}
          title={props.loading ? undefined : titledKey("Refresh diff", "mod+shift+r")}
          disabled={props.loading}
          onClick={props.onRefresh}
        />
        {files.length > 0 && (
          <Tool
            icon={props.folded ? "chevrons-up-down" : "chevrons-down-up"}
            label={props.folded ? "Expand all files" : "Collapse all files"}
            onClick={() => props.onFold(!props.folded)}
          />
        )}
        <div
          role="group"
          aria-label={t("Diff layout")}
          className={cn("track flex flex-none gap-0.5 rounded-control p-0.5", wide)}
        >
          <LayoutButton
            icon="rows-2"
            label="Stacked diff view"
            thumb={thumb}
            pressed={!split}
            onClick={() => actions.setLayout("unified")}
          />
          <LayoutButton
            icon="columns-2"
            label="Split diff view"
            thumb={thumb}
            pressed={split}
            disabled={!state.splitFits}
            title={state.splitFits ? "Split diff view" : "Split needs more room"}
            onClick={() => actions.setLayout("split")}
          />
        </div>
        <Tool
          icon="wrap-text"
          label={wrapped ? "Disable diff line wrapping" : "Enable diff line wrapping"}
          aria-pressed={wrapped}
          disabled={split}
          onClick={() => actions.setWrap(!state.wrap)}
        />
        <Tool
          icon="pilcrow"
          label={props.ignoreWhitespace ? "Show whitespace changes" : t("Hide whitespace changes")}
          aria-pressed={props.ignoreWhitespace}
          onClick={() => props.onIgnoreWhitespace(!props.ignoreWhitespace)}
        />
        {props.tests && (
          <Tool
            icon="flask-conical"
            label="Hide test files"
            title={
              props.tests.hidden
                ? t("Show {label}", { label: plural(props.tests.count, "hidden test file") })
                : "Hide test files"
            }
            aria-pressed={props.tests.hidden}
            onClick={props.tests.toggle}
          />
        )}
        <Tool
          icon="list-tree"
          label={props.tree ? "Hide file tree" : "Show file tree"}
          aria-pressed={props.tree}
          onClick={props.onTree}
        />
        <More {...more} />
      </div>
    </div>
  );
}

function Tool({ icon, label, ...props }: ComponentProps<typeof Button> & { icon: IconName; label: string }) {
  return (
    <Button variant="ghost" size="icon-sm" aria-label={label} title={label} {...props}>
      <Icon name={icon} className="size-3.5" />
    </Button>
  );
}

function LayoutButton({
  icon,
  label,
  pressed,
  thumb,
  ...props
}: ComponentProps<"button"> & { icon: "rows-2" | "columns-2"; label: string; pressed: boolean; thumb: string }) {
  const reduced = useReducedMotion();
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      {...props}
      className="relative isolate flex size-6 items-center justify-center rounded-md text-muted transition-colors enabled:hover:text-foreground disabled:opacity-50 aria-pressed:text-foreground"
    >
      {pressed && (
        <motion.span
          aria-hidden
          layoutId={thumb}
          layoutDependency={pressed}
          transition={reduced ? { duration: 0 } : motionTokens.spring.snappy}
          className="thumb absolute inset-0 -z-1"
        />
      )}
      <Icon name={icon} className="size-3.5" />
    </button>
  );
}

function NameTrigger({ className, children, ...props }: ComponentProps<typeof MenuTrigger> & { children: ReactNode }) {
  return (
    <MenuTrigger
      {...props}
      className={cn(
        "flex h-6 min-w-14 items-center gap-1.5 rounded-md px-2 text-xs font-medium hover:bg-hover aria-expanded:bg-selected",
        className,
      )}
    >
      <span className="min-w-0 truncate">{children}</span>
      <Icon name="chevron-down" className="size-3.5 flex-none opacity-70" />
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
  className,
}: Pick<Props, "scope" | "snapshot" | "onScope"> & { className?: string }) {
  const t = useTranslation();
  const choice = (next: DiffScope, children: ReactNode, key?: string | number) => (
    <Choice key={key} chosen={sameScope(scope, next)} onSelect={() => onScope(next)}>
      {children}
    </Choice>
  );
  const name = t(scopeName(scope, snapshot.commits));
  return (
    <Menu>
      <NameTrigger aria-label={t("Diff scope: {name}", { name })} className={cn("bg-selected", className)}>
        {name}
      </NameTrigger>
      <MenuContent align="start">
        {choice({ kind: "branch", against: scope.kind === "branch" ? scope.against : null }, t("Changes"))}
        {choice({ kind: "uncommitted" }, "Uncommitted")}
        {choice({ kind: "unstaged" }, "Unstaged")}
        {choice({ kind: "staged" }, "Staged")}
        {choice({ kind: "turn", turn_index: null }, "Latest turn")}
        {choice({ kind: "session" }, "This thread")}
        <MenuSub>
          <MenuSubTrigger disabled={!snapshot.turns.length}>Turn</MenuSubTrigger>
          <MenuSubContent className="max-h-80 max-w-96">
            {snapshot.turns.map(({ index, prompt }) =>
              choice(
                { kind: "turn", turn_index: index },
                <span className="min-w-0 truncate">{`Turn ${index + 1}${prompt ? ` · ${prompt}` : ""}`}</span>,
                index,
              ),
            )}
          </MenuSubContent>
        </MenuSub>
        <MenuSub>
          <MenuSubTrigger disabled={!snapshot.commits.length}>Commits</MenuSubTrigger>
          <MenuSubContent className="max-h-80 w-96">
            {snapshot.commits.map(({ sha, short_sha, subject }) =>
              choice(
                { kind: "commit", sha },
                <>
                  <span className="min-w-0 flex-1 truncate">{subject}</span>
                  <span className="flex-none pl-1 font-mono text-xs text-muted">{short_sha}</span>
                </>,
                sha,
              ),
            )}
          </MenuSubContent>
        </MenuSub>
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
  const base = against ?? (snapshot.start_from || "Start commit");
  const choice = (next: string | null, name: string) => (
    <Choice key={next} chosen={(against ?? null) === next} onSelect={() => onScope({ kind: "branch", against: next })}>
      <span className="min-w-0 truncate">{name}</span>
    </Choice>
  );
  return (
    <div className="flex min-w-0 items-center gap-2 overflow-hidden text-muted">
      <span className="flex min-w-0 items-center gap-2 @max-[320px]/names:hidden">
        <span className="max-w-48 min-w-12 truncate" title={`${head} → ${base}`}>
          {head}
        </span>
        <Icon name="arrow-right" className="size-3.5 flex-none opacity-70" />
      </span>
      <Menu>
        <NameTrigger
          aria-label={t("Change comparison target. Currently {base}", { base })}
          className="max-w-48 min-w-9 text-muted hover:text-foreground"
        >
          {base}
        </NameTrigger>
        <MenuContent align="start" className="max-h-80 w-72">
          {choice(null, t("Automatic"))}
          {snapshot.refs.map((name) => choice(name, name))}
        </MenuContent>
      </Menu>
    </div>
  );
}

function CheckoutMenu({ checkouts, checkout, onCheckout }: Pick<Props, "checkouts" | "checkout" | "onCheckout">) {
  const t = useTranslation();
  const own = checkouts.find(({ path, is_current }) => (checkout === null ? is_current : path === checkout));
  const name = own?.repo_name ?? "Checkout";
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

function More({ onFind, markWhitespace, onMarkWhitespace, review, evalDisabled, onEval, finish }: MoreProps) {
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
        className={cn(
          buttonClass({ variant: "ghost", size: "icon-sm" }),
          "flex-none aria-expanded:bg-selected aria-expanded:text-foreground",
        )}
      >
        <Icon name="ellipsis" className="size-3.5" />
      </MenuTrigger>
      <MenuContent
        align="end"
        finalFocus={() => {
          const found = finds.current;
          finds.current = false;
          return found
            ? trigger.current?.closest("[data-diff-review]")?.querySelector<HTMLElement>("[data-diff-find]")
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
          Find in diff
          <MenuShortcut>{label(parse("mod+f")!)}</MenuShortcut>
        </MenuItem>
        <MenuCheckboxItem value="mark" checked={markWhitespace} onCheckedChange={onMarkWhitespace}>
          Mark tabs and trailing whitespace
        </MenuCheckboxItem>
        <MenuSeparator />
        {review && (
          <MenuItem disabled={review.disabled} onSelect={review.run}>
            <Icon name="wand-sparkles" className="size-4" />
            Review changes
          </MenuItem>
        )}
        <MenuSub>
          <MenuSubTrigger disabled={evalDisabled}>
            <Icon name="wand-sparkles" className="size-4" />
            Eval Builder
          </MenuSubTrigger>
          <MenuSubContent>
            <MenuItem onSelect={() => onEval("code-review")}>Run /eval-builder (code review)</MenuItem>
            <MenuItem onSelect={() => onEval("reviewer")}>Run /eval-builder reviewer (auto-mode)</MenuItem>
          </MenuSubContent>
        </MenuSub>
        {finish && (
          <>
            <MenuSeparator />
            <MenuItem disabled={finish.disabled} onSelect={() => finish.run(true)}>
              <Icon name="git-merge" className="size-4" />
              Merge worktree
            </MenuItem>
            <MenuItem variant="danger" disabled={finish.disabled} onSelect={() => finish.run(false)}>
              <Icon name="delete" className="size-4" />
              Discard worktree
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}
