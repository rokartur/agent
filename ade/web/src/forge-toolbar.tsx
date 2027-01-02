// The controls over a list of pull requests or issues: the search, the order with the grouping, the filters, the host
// and the refresh. After T3 Code's PullRequestListFilters.tsx, IssueListFilterPickers.tsx and
// PullRequestCompactFilterMenu.tsx at 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { cn } from "cn";
import { useState, type ReactNode, type Ref } from "react";
import type { IconName } from "../icons";
import type { ForgeKind } from "./forge-ipc";
import type { Place } from "./forge-list";
import { filterCount, type Filters, type Grouping, type Listed, type Sort } from "./forge-list-model";
import { Hint } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";

type Option<Value extends string> = {
  value: Value;
  label: string;
  icon: IconName;
  /** A project's own mark in place of `icon`; its name is not translated. */
  mark?: ReactNode;
  unavailable?: string;
};
type Change = (change: Partial<Filters>) => void;

const STATES: Option<string>[] = [
  { value: "all", label: "All", icon: "layers" },
  { value: "open", label: "Open|state", icon: "git-pull-request" },
  { value: "closed", label: "Closed", icon: "circle-x" },
  { value: "merged", label: "Merged", icon: "git-merge" },
];
const ISSUE_STATES: Option<string>[] = [
  { value: "open", label: "Open|state", icon: "circle-dot" },
  { value: "closed", label: "Closed", icon: "circle-check" },
  { value: "all", label: "All", icon: "layers" },
];
export const statesOf = (kind: ForgeKind) => (kind === "issues" ? ISSUE_STATES : STATES);
const INVOLVEMENTS: Option<Filters["involvement"]>[] = [
  { value: "all", label: "All", icon: "layers" },
  { value: "reviewing", label: "Reviewing", icon: "eye" },
  { value: "authored", label: "Authored", icon: "pencil" },
];
const ISSUE_INVOLVEMENTS: Option<Filters["involvement"]>[] = [
  { value: "all", label: "Everyone", icon: "users" },
  { value: "assigned", label: "Assigned to me", icon: "user-check" },
  { value: "authored", label: "Opened by me", icon: "pencil" },
  { value: "mentioned", label: "Mentioning me", icon: "message-circle" },
];
/** Whose items a list can show: the last one of each kind only GitHub answers. */
export function involvementsOf(kind: ForgeKind, github: boolean) {
  const all = kind === "issues" ? ISSUE_INVOLVEMENTS : INVOLVEMENTS;
  return github ? all : all.filter(({ value }) => value !== "reviewing" && value !== "mentioned");
}
const SORTS: Option<Sort>[] = [
  { value: "ready", label: "Merge readiness", icon: "list-todo" },
  { value: "blocked", label: "Blocked on me", icon: "user" },
  { value: "updated", label: "Recently updated", icon: "clock" },
  { value: "newest", label: "Newest shown", icon: "sort-descending" },
  { value: "oldest", label: "Oldest shown", icon: "sort-ascending" },
  { value: "largest", label: "Largest shown", icon: "maximize" },
  { value: "smallest", label: "Smallest shown", icon: "minimize" },
  { value: "title", label: "Title", icon: "a-large-small" },
];
const ISSUE_SORTS: Sort[] = ["updated", "newest", "oldest", "title"];
const GROUPINGS: Option<Grouping>[] = [
  { value: "involvement", label: "Involvement", icon: "users" },
  { value: "review", label: "Review status", icon: "eye" },
  { value: "author", label: "Author", icon: "user" },
  { value: "none", label: "No groups", icon: "layers" },
];
const DRAFTS: Option<Filters["draft"]>[] = [
  { value: "", label: "All", icon: "layers" },
  { value: "only", label: "Drafts only", icon: "git-pull-request-draft" },
  { value: "hide", label: "Hide drafts", icon: "eye-off" },
];
const REVIEWS: Option<Filters["review"]>[] = [
  { value: "", label: "All", icon: "layers" },
  { value: "approved", label: "Approved", icon: "circle-check" },
  { value: "changes", label: "Changes requested", icon: "circle-x" },
  { value: "required", label: "Review required", icon: "circle" },
  { value: "none", label: "No reviews", icon: "ban" },
];
const CHECKS: Option<Filters["checks"]>[] = [
  { value: "", label: "All", icon: "layers" },
  { value: "passing", label: "Passing", icon: "circle-check" },
  { value: "failing", label: "Failing", icon: "circle-x" },
];

/** The search: Enter asks the hosts, a pasted link is taken at once, Escape empties it before it does anything else. */
export function SearchBox({
  kind,
  value,
  busy,
  change,
  submit,
  ref,
}: {
  kind: ForgeKind;
  value: string;
  busy: boolean;
  change: (text: string) => void;
  /** `pasted` is a text that only counts when it is a link. */
  submit: (text: string, pasted: boolean) => void;
  ref?: Ref<HTMLInputElement>;
}) {
  const t = useTranslation();
  const pulls = kind === "pull_requests";
  return (
    <div className="relative min-w-0">
      <Icon
        name={busy ? "loader-circle" : "search"}
        className={cn(
          "pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-secondary",
          busy && "animate-spin motion-reduce:animate-none",
        )}
      />
      <Input
        ref={ref}
        role="searchbox"
        label={t(pulls ? "Search pull requests" : "Search issues")}
        hideLabel
        placeholder={t(pulls ? "Search pull requests, or label:bug" : "Search issues")}
        value={value}
        className="h-8.5 ps-8"
        onChange={(event) => {
          change(event.target.value);
          if (event.nativeEvent instanceof InputEvent && event.nativeEvent.inputType === "insertFromPaste")
            submit(event.target.value, true);
        }}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") submit(event.currentTarget.value, false);
          if (event.key !== "Escape" || !value) return;
          event.preventDefault();
          event.stopPropagation();
          change("");
        }}
      />
    </div>
  );
}

const TRIGGER = buttonClass({ variant: "secondary" });

export function SortMenu({ kind, filters, change }: { kind: ForgeKind; filters: Filters; change: Change }) {
  const t = useTranslation();
  const pulls = kind === "pull_requests";
  const sorts = pulls ? SORTS : SORTS.filter(({ value }) => ISSUE_SORTS.includes(value));
  return (
    <Menu>
      <MenuTrigger className={TRIGGER} aria-label={t("Sort: {value}", { value: t(labelOf(SORTS, filters.sort)) })}>
        <Icon name="arrow-down-up" className="-mx-0.5 size-4 text-muted" />
        {t("Sort")}
      </MenuTrigger>
      <MenuContent>
        <Choices options={sorts} value={filters.sort} pick={(sort) => change({ sort })} />
        {pulls && (
          <>
            <MenuSeparator />
            <ChoiceSub
              label={t("Group by")}
              options={GROUPINGS}
              value={filters.grouping}
              pick={(grouping) => change({ grouping })}
            />
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

const labelOf = <Value extends string>(options: Option<Value>[], value: Value) =>
  options.find((option) => option.value === value)?.label ?? "";

export function FiltersMenu({
  kind,
  filters,
  change,
  rows,
  projects: folders,
  everyProject,
  github,
}: {
  kind: ForgeKind;
  filters: Filters;
  change: Change;
  rows: Listed[];
  projects: { dir: string; name: string; unavailable?: string }[];
  /** What the list reads while no project is chosen. */
  everyProject: string;
  github: boolean;
}) {
  const t = useTranslation();
  const [prefs] = useSidebarPrefs();
  const pulls = kind === "pull_requests";
  const count = filterCount(filters);
  const projects: Option<string>[] = [
    { value: "", label: everyProject, icon: "folder-git-2" },
    ...folders.map(({ dir, name, unavailable }): Option<string> => ({
      value: dir,
      label: name,
      icon: "folder",
      mark: <ProjectMark label={name} icon={prefs.projectIcons[dir]} className="size-3.5" />,
      unavailable,
    })),
  ];
  return (
    <Menu>
      <MenuTrigger className={TRIGGER}>
        <Icon name="funnel" className="-mx-0.5 size-4 text-muted" />
        {t("Filters")}
        {count > 0 && (
          <span className="rounded-full bg-surface-muted px-1.5 text-xs text-muted tabular-nums">{count}</span>
        )}
      </MenuTrigger>
      <MenuContent align="end">
        <ChoiceSub
          label={t("State")}
          options={statesOf(kind)}
          value={filters.state}
          pick={(state) => change({ state })}
        />
        <ChoiceSub
          label={t("Involvement")}
          options={involvementsOf(kind, github)}
          value={filters.involvement}
          pick={(involvement) => change({ involvement })}
        />
        <MenuSeparator />
        <PersonSub
          label={t("Author")}
          search={t("Search authors")}
          none={t("No authors found")}
          logins={rows.map((row) => row.author)}
          value={filters.author}
          pick={(author) => change({ author })}
        />
        {!pulls && (
          <PersonSub
            label={t("Assignee")}
            search={t("Search people")}
            none={t("No people found")}
            logins={rows.flatMap((row) => row.assignees)}
            value={filters.assignee}
            pick={(assignee) => change({ assignee })}
          />
        )}
        <LabelSub rows={rows} chosen={filters.labels} pick={(labels) => change({ labels })} />
        {pulls && (
          <>
            <ChoiceSub label={t("Draft")} options={DRAFTS} value={filters.draft} pick={(draft) => change({ draft })} />
            <ChoiceSub
              label={t("Review")}
              options={REVIEWS}
              value={filters.review}
              pick={(review) => change({ review })}
            />
            <ChoiceSub
              label={t("Checks")}
              options={CHECKS}
              value={filters.checks}
              pick={(checks) => change({ checks })}
            />
          </>
        )}
        {folders.length > 1 && (
          <>
            <MenuSeparator />
            <ChoiceSub
              label={t("Project")}
              options={projects}
              value={filters.project}
              pick={(project) => change({ project })}
            />
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

function Choices<Value extends string>({
  options,
  value,
  pick,
}: {
  options: Option<Value>[];
  value: Value;
  pick: (value: Value) => void;
}) {
  const t = useTranslation();
  return (
    <MenuRadioGroup value={value} onValueChange={(next) => pick(next as Value)}>
      {options.map((option) => (
        <MenuRadioItem key={option.value} value={option.value} disabled={!!option.unavailable}>
          <OptionMark option={option} />
          <span className="min-w-0 flex-1 truncate" title={option.unavailable}>
            {option.mark ? option.label : t(option.label)}
          </span>
          {option.unavailable && <span className="flex-none">· {t("Unavailable")}</span>}
        </MenuRadioItem>
      ))}
    </MenuRadioGroup>
  );
}

function OptionMark<Value extends string>({ option }: { option: Option<Value> }) {
  return option.mark ?? <Icon name={option.icon} className="size-3.5 flex-none text-muted" />;
}

/** A row of the menu that says what is chosen, and opens the choices. */
function ChoiceSub<Value extends string>({
  label,
  options,
  value,
  pick,
}: {
  label: string;
  options: Option<Value>[];
  value: Value;
  pick: (value: Value) => void;
}) {
  const t = useTranslation();
  const chosen = options.find((option) => option.value === value) ?? options[0]!;
  return (
    <SubMenu mark={<OptionMark option={chosen} />} label={label} value={chosen.mark ? chosen.label : t(chosen.label)}>
      <MenuGroup>
        <MenuLabel>{label}</MenuLabel>
        <Choices options={options} value={value} pick={pick} />
      </MenuGroup>
    </SubMenu>
  );
}

function SubMenu({
  mark,
  label,
  value,
  children,
}: {
  mark: ReactNode;
  label: string;
  value: string;
  children: ReactNode;
}) {
  return (
    <MenuSub>
      <MenuSubTrigger>
        {mark}
        <span className="flex-1">{label}</span>
        <span className="max-w-32 min-w-0 truncate pl-4 text-xs text-muted">{value}</span>
      </MenuSubTrigger>
      <MenuSubContent className="max-w-80">{children}</MenuSubContent>
    </MenuSub>
  );
}

function counted(names: string[]) {
  const counts = new Map<string, number>();
  for (const name of names) if (name) counts.set(name, (counts.get(name) ?? 0) + 1);
  return [...counts].sort(([a, one], [b, other]) => other - one || a.localeCompare(b));
}

function MenuSearch({ label, value, change }: { label: string; value: string; change: (text: string) => void }) {
  return (
    <div className="p-1">
      <Input
        label={label}
        hideLabel
        placeholder={label}
        value={value}
        onChange={(event) => change(event.target.value)}
        onKeyDown={(event) => {
          // The menu moves by letters and arrows; these leave the field.
          if (!["ArrowDown", "Escape", "Tab"].includes(event.key)) event.stopPropagation();
        }}
      />
    </div>
  );
}

const found = (names: [string, number][], text: string) =>
  names.filter(([name]) => name.toLowerCase().includes(text.trim().toLowerCase()));

function PersonSub({
  label,
  search,
  none,
  logins,
  value,
  pick,
}: {
  label: string;
  search: string;
  none: string;
  logins: string[];
  value: string;
  pick: (login: string) => void;
}) {
  const t = useTranslation();
  const anyone = t("Anyone");
  const [text, setText] = useState("");
  const all = counted(value ? [...logins, value] : logins);
  const people = found(all, text);
  return (
    <SubMenu mark={<Icon name="user" className="size-3.5 text-muted" />} label={label} value={value || anyone}>
      <MenuSearch label={search} value={text} change={setText} />
      <MenuRadioGroup value={value} onValueChange={(login) => pick(login)}>
        {!text && (
          <MenuRadioItem value="">
            <Icon name="layers" className="size-3.5 text-muted" />
            {anyone}
          </MenuRadioItem>
        )}
        {people.map(([login]) => (
          <MenuRadioItem key={login} value={login}>
            <Icon name="user" className="size-3.5 text-muted" />
            <span className="min-w-0 truncate">{login}</span>
          </MenuRadioItem>
        ))}
      </MenuRadioGroup>
      {text && people.length === 0 && <p className="px-2.5 py-2 text-sm text-muted">{none}</p>}
    </SubMenu>
  );
}

function LabelSub({ rows, chosen, pick }: { rows: Listed[]; chosen: string[]; pick: (labels: string[]) => void }) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const all = counted(rows.flatMap((row) => row.labels));
  const gone = chosen.filter((name) => !all.some(([each]) => each === name)).map((name): [string, number] => [name, 0]);
  const labels = found([...gone, ...all], text);
  return (
    <SubMenu
      mark={<Icon name="tag" className="size-3.5 text-muted" />}
      label={t("Labels")}
      value={chosen.length ? t("{n} selected", { n: chosen.length }) : t("Any")}
    >
      <MenuSearch label={t("Search labels")} value={text} change={setText} />
      {labels.map(([name, count]) => (
        <MenuCheckboxItem
          key={name}
          value={name}
          checked={chosen.includes(name)}
          onCheckedChange={(on) => pick(on ? [...chosen, name] : chosen.filter((each) => each !== name))}
        >
          <span aria-hidden className="size-2.5 flex-none rounded-full bg-muted/60" />
          <span className="min-w-0 flex-1 truncate">{name}</span>
          <span className="flex-none text-xs text-muted tabular-nums">{count}</span>
        </MenuCheckboxItem>
      ))}
      {labels.length === 0 && <p className="px-2.5 py-2 text-sm text-muted">{t("No labels found")}</p>}
    </SubMenu>
  );
}

/** One filter with a button of its own: a quiet word in the title bar, or outlined among the controls. */
export function CompactFilter<Value extends string>({
  label,
  options,
  value,
  pick,
  outlined,
}: {
  label: string;
  options: Option<Value>[];
  value: Value;
  pick: (value: Value) => void;
  outlined?: boolean;
}) {
  const t = useTranslation();
  const chosen = options.find((option) => option.value === value) ?? options[0]!;
  return (
    <Menu>
      <MenuTrigger
        aria-label={`${label}: ${t(chosen.label)}`}
        className={
          outlined ? TRIGGER : cn(buttonClass({ variant: "ghost", size: "sm" }), "min-w-0 font-medium text-muted")
        }
      >
        {outlined && <Icon name={chosen.icon} className="-mx-0.5 size-4 text-muted" />}
        <span className="truncate">{t(chosen.label)}</span>
        {!outlined && <Icon name="chevron-down" className="size-3 text-muted/70" />}
      </MenuTrigger>
      <MenuContent>
        <Choices options={options} value={value} pick={pick} />
      </MenuContent>
    </Menu>
  );
}

/** The hosts the list reads, "All" first. */
export function hostOptions(places: Place[]): Option<string>[] {
  const hosts = new Map(places.map(({ repo }) => [repo.remote!.host, repo.label]));
  const labels = [...hosts.values()];
  const shared = (label: string) => labels.filter((each) => each === label).length > 1;
  return [
    { value: "", label: "All", icon: "plug" },
    ...[...hosts].map(([host, label]): Option<string> => ({
      value: host,
      label: shared(label) ? host : label,
      icon: label === "GitHub" ? "github" : "globe",
    })),
  ];
}

export function RefreshButton({
  kind,
  busy,
  refresh,
  quiet,
}: {
  kind: ForgeKind;
  busy: boolean;
  refresh: () => void;
  quiet?: boolean;
}) {
  const t = useTranslation();
  const label = t(kind === "issues" ? "Refresh issues" : "Refresh pull requests");
  return (
    <Hint text={label}>
      <Button
        variant={quiet ? "ghost" : "secondary"}
        aria-label={label}
        disabled={busy}
        className={quiet ? "size-7 min-h-7 px-0" : "size-8 px-0"}
        onClick={refresh}
      >
        <Icon
          name="refresh-cw"
          className={cn("size-4 text-muted", busy && "animate-spin motion-reduce:animate-none")}
        />
      </Button>
    </Hint>
  );
}
