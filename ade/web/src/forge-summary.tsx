// The Summary tab of a pull request: its reviewers and labels, the description, the checks with their logs and what was
// said, in sections that fold. Ported from T3 Code (PullRequestSummaryTab.tsx at 60c5cdd4). Copyright (c) 2026 T3 Tools
// Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { forgeCi, forgeStack, type ForgeItem, type ForgeRow, type ForgeStackOutcome } from "./forge-ipc";
import { checksSummary } from "./forge-model";
import { can, itemOf, outcome, passing } from "./forge-panel-model";
import {
  Face,
  GlyphButton,
  LineField,
  OutcomeIcon,
  Removable,
  Section,
  type Act,
  type Shown,
} from "./forge-panel-parts";
import { Body, ConfirmBar, useConfirmed } from "./forge-parts";
import { CommentsSection } from "./forge-talk";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

export function Summary(props: Shown & { checksOpen: boolean; openChecks: (open: boolean) => void }) {
  const { shown, checksOpen, openChecks } = props;
  const t = useTranslation();
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto pb-12">
      <Meta {...props} />
      <Description {...props} />
      {shown.checks.length > 0 && (
        <Section title={t("Checks")} open={checksOpen} onOpenChange={openChecks}>
          <Checks {...props} />
        </Section>
      )}
      <CommentsSection {...props} />
    </div>
  );
}

const LABEL = "flex w-24 flex-none items-center gap-1.5";
/** Reviewers and labels, each with its editor behind a button. */
function Meta({ shown, busy, act }: Shown) {
  const t = useTranslation();
  const item = itemOf(shown);
  const logins = (list: { login?: string }[]) => list.map((each) => each.login ?? "").filter(Boolean);
  const asked = logins(item.reviewRequests ?? []);
  const people = [...new Set([...asked, ...logins((item.reviews ?? []).map((review) => review.author ?? {}))])].sort();
  const labels = item.labels ?? [];
  return (
    <div className="flex flex-col gap-1 px-4 pt-2 pb-1 text-xs text-muted">
      <div className="flex min-h-6 items-center gap-2">
        <span className={LABEL}>
          <Icon name="users" className="size-3.5" />
          {t("Reviewers")}
        </span>
        <div role="group" aria-label={t("Reviewers")} className="flex min-w-0 flex-wrap items-center gap-1.5">
          {people.map((login) => (
            <Face key={login} login={login} size={18} role="img" aria-hidden={false} aria-label={login} title={login} />
          ))}
          {can(shown, "reviewers") ? (
            <Editor icon="user-plus" label={t("Edit reviewers")}>
              <Removable
                label="Reviewers"
                none={t("none requested")}
                names={asked}
                busy={busy}
                remove={(login) => act({ type: "remove_reviewer", login })}
              />
              <LineField
                label={t("Reviewer")}
                action={t("Add")}
                busy={busy}
                send={(login, taken) => act({ type: "add_reviewer", login }, taken)}
              />
            </Editor>
          ) : (
            people.length === 0 && t("None")
          )}
        </div>
      </div>
      <div className="flex min-h-6 items-center gap-2">
        <span className={LABEL}>
          <Icon name="tag" className="size-3.5" />
          {t("Labels")}
        </span>
        <div role="group" aria-label={t("Labels")} className="flex min-w-0 flex-wrap items-center gap-1.5">
          {labels.map((label) => (
            <Chip key={label.name} {...label} />
          ))}
          {can(shown, "labels") ? (
            <Editor icon="tag" label={t("Edit labels")}>
              <Labels shown={shown} busy={busy} act={act} />
            </Editor>
          ) : (
            labels.length === 0 && t("None")
          )}
        </div>
      </div>
    </div>
  );
}

/** A label in its own color, which the host keeps as six hex digits. */
function Chip({ name, color = "" }: { name: string; color?: string }) {
  const digits = color.replace(/^#/, "");
  const own = /^[0-9a-f]{6}$/i.test(digits) ? `#${digits}` : "var(--text-secondary)";
  return (
    <span
      className="flex-none rounded-sm px-1.25 py-px"
      style={{
        color: `color-mix(in srgb, ${own} 75%, var(--foreground))`,
        background: `color-mix(in srgb, ${own} 16%, transparent)`,
      }}
    >
      {name}
    </span>
  );
}

function Editor({ icon, label, children }: { icon: IconName; label: string; children: ReactNode }) {
  return (
    <Popover>
      <PopoverTrigger render={<GlyphButton icon={icon} label={label} />} />
      <PopoverContent className="flex w-70 flex-col gap-2 p-3">{children}</PopoverContent>
    </Popover>
  );
}

/** The labels as names that may be taken off, and the field that adds one. */
export function Labels({ shown, busy, act }: { shown: ForgeItem; busy: boolean; act: Act }) {
  const t = useTranslation();
  const may = can(shown, "labels");
  return (
    <>
      <Removable
        label="Labels"
        none="none"
        names={(itemOf(shown).labels ?? []).map((label) => label.name)}
        busy={busy}
        remove={may ? (name) => act({ type: "remove_label", name }) : undefined}
      />
      {may && (
        <LineField
          label={t("Label")}
          action={t("Add")}
          busy={busy}
          send={(name, taken) => act({ type: "add_label", name }, taken)}
        />
      )}
    </>
  );
}

function Description({ session, shown, busy, act }: Shown) {
  const t = useTranslation();
  const [open, setOpen] = useState(true);
  const [draft, setDraft] = useState<string>();
  const text = itemOf(shown).body ?? "";
  const edits = can(shown, "edit");
  if (!text && !edits) return null;
  const edit = () => {
    setDraft(text);
    setOpen(true);
  };
  return (
    <Section
      title={t("Description")}
      open={open}
      onOpenChange={setOpen}
      end={edits && draft === undefined && <GlyphButton icon="pencil" label={t("Edit description")} onClick={edit} />}
    >
      {draft !== undefined ? (
        <BodyEditor draft={draft} change={setDraft} busy={busy} act={act} />
      ) : text ? (
        <Body session={session} text={text} />
      ) : (
        <p className="text-sm text-muted">{t("No description.")}</p>
      )}
    </Section>
  );
}

export function BodyEditor({
  draft,
  change,
  busy,
  act,
}: {
  draft: string;
  change: (text: string | undefined) => void;
  busy: boolean;
  act: Act;
}) {
  const t = useTranslation();
  return (
    <div data-unsaved className="flex flex-col gap-2">
      <Textarea label={t("Description")} rows={8} value={draft} onChange={(event) => change(event.target.value)} />
      <span className="flex gap-2">
        <Button
          variant="secondary"
          disabled={busy}
          onClick={() => void act({ type: "set_body", body: draft }, () => change(undefined))}
        >
          {t("Save description")}
        </Button>
        <Button variant="ghost" onClick={() => change(undefined)}>
          {t("Cancel")}
        </Button>
      </span>
    </div>
  );
}

const outcomesOf = (shown: ForgeItem) => shown.checks.map((_, at) => outcome(shown, at));

/** "9 of 10 passing" beside the tabs, which opens the checks. */
export function ChecksLine({ shown, onClick }: { shown: ForgeItem; onClick: () => void }) {
  if (shown.checks.length === 0) return null;
  const outcomes = outcomesOf(shown);
  const worst = outcomes.includes("Failed") ? "Failed" : outcomes.includes("Running") ? "Running" : "Passed";
  const all = checksSummary(shown.checks);
  return (
    <button
      type="button"
      title={all}
      aria-label={all}
      className={cn(
        "flex min-w-0 items-center gap-1 rounded-sm text-xs tabular-nums hover:text-foreground",
        worst === "Failed" ? "text-danger" : "text-muted",
      )}
      onClick={onClick}
    >
      <OutcomeIcon outcome={worst} />
      <span className="min-w-0 truncate">{passing(outcomes)}</span>
    </button>
  );
}

/** The checks; one that ran on the host's CI shows its failed log and runs again from here. */
function Checks({ session, number, shown }: Shown) {
  const t = useTranslation();
  const [log, setLog] = useState<{ name: string; text: string }>();
  const [busy, setBusy] = useState(false);
  const ci = async (name: string, action: Parameters<typeof forgeCi>[2]) => {
    setBusy(true);
    const text = await forgeCi({ session }, number, action).catch(String);
    setLog({ name, text });
    setBusy(false);
  };
  const outcomes = outcomesOf(shown);
  return (
    <div className="-mx-2">
      <ul aria-label={t("Checks")} className="flex flex-col text-xs">
        {shown.checks.map((check, at) => {
          const failed = outcomes[at] === "Failed";
          const act = (label: string, action: Parameters<typeof forgeCi>[2]) => (
            <Button
              variant="ghost"
              size="sm"
              className="h-5 min-h-5 px-1.5 text-xs"
              disabled={busy}
              onClick={() => void ci(check.name, action)}
            >
              {t(label)}
            </Button>
          );
          return (
            <li
              key={at}
              className="flex min-h-9 items-center gap-2 rounded-md px-2 hover:bg-[color-mix(in_srgb,var(--surface-muted)_60%,transparent)]"
            >
              <OutcomeIcon outcome={outcomes[at]!} />
              {check.url ? (
                <button
                  type="button"
                  className="min-w-0 flex-1 truncate text-left hover:underline"
                  onClick={() => void openLink(session, check.url)}
                >
                  {check.name}
                </button>
              ) : (
                <span className="min-w-0 flex-1 truncate">{check.name}</span>
              )}
              {check.actions && failed && (
                <>
                  {act("Logs", { type: "logs", url: check.url })}
                  {act("Rerun failed", { type: "rerun", url: check.url, failed_only: true })}
                </>
              )}
              <span className={cn("flex-none", failed ? "text-danger" : "text-muted")}>{t(outcomes[at]!)}</span>
            </li>
          );
        })}
      </ul>
      {log && (
        <pre
          tabIndex={0}
          aria-label={t("Log of {name}", { name: log.name })}
          className="mt-2 max-h-80 w-full overflow-auto rounded-md bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap"
        >
          {log.text}
        </pre>
      )}
    </div>
  );
}

/** The layer's place in its stack, the way to the other layers, and Merge stack and Rebase stack. */
export function StackMenu({
  session,
  number,
  rows,
  open,
  refresh,
}: {
  session: string;
  number: number;
  rows: ForgeRow[];
  open: (number: number) => void;
  refresh: () => Promise<unknown>;
}) {
  const t = useTranslation();
  const state = useConfirmed();
  const [outcome, setOutcome] = useState<ForgeStackOutcome>();
  const stack = rows.find((row) => row.number === number)?.stack ?? [];
  if (stack.length < 2) return null;
  const run = (action: "merge" | "rebase") =>
    state.run(
      (token) => forgeStack({ session }, number, action, token),
      async (done) => {
        setOutcome(done);
        await refresh();
      },
    );
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button variant="ghost" size="sm" className="h-6 min-h-6 flex-none gap-1 px-1.5 text-xs">
            <Icon name="layers" className="size-3.5" />
            {`${stack.indexOf(number) + 1}/${stack.length}`}
          </Button>
        }
      />
      <PopoverContent className="w-90 max-w-(--available-width)">
        <div className="flex flex-col gap-2 text-sm">
          <ol aria-label={t("Stack")} className="flex flex-col gap-1">
            {stack.map((layer) => {
              const row = rows.find((each) => each.number === layer);
              const result = outcome?.layers.find((each) => each.number === layer);
              return (
                <li key={layer} aria-current={layer === number ? "true" : undefined}>
                  <button
                    type="button"
                    className="text-left"
                    onClick={() => open(layer)}
                  >{`#${layer} ${row?.title ?? ""} onto ${row?.base ?? ""}`}</button>
                  {result && result.result !== "waiting" && (
                    <span className="ml-2 text-xs text-secondary">{`${result.result}${result.detail ? `: ${result.detail}` : ""}`}</span>
                  )}
                </li>
              );
            })}
          </ol>
          <span className="flex gap-2">
            <Button variant="secondary" disabled={state.busy} onClick={() => void run("merge")}>
              {t("Merge stack")}
            </Button>
            <Button variant="secondary" disabled={state.busy} onClick={() => void run("rebase")}>
              {t("Rebase stack")}
            </Button>
          </span>
          <ConfirmBar state={state} />
        </div>
      </PopoverContent>
    </Popover>
  );
}
