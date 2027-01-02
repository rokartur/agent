// The Summary tab of a pull request: its reviewers and labels, the description, the checks with their logs and what was
// said, in sections that fold. Ported from T3 Code (PullRequestSummaryTab.tsx at 60c5cdd4). Copyright (c) 2026 T3 Tools
// Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { useEditDraft, usePrivateTo } from "./forge-drafts";
import {
  forgeCi,
  forgeStack,
  type ForgeCheck,
  type ForgeItem,
  type ForgeRow,
  type ForgeScope,
  type ForgeStackOutcome,
} from "./forge-ipc";
import { checksSummary, isWeb } from "./forge-model";
import { can, itemOf, outcome, passing, type Outcome } from "./forge-panel-model";
import {
  Face,
  GlyphButton,
  LabelChip,
  LineField,
  MetaRow,
  OutcomeIcon,
  pictureOf,
  Removable,
  Section,
  StaleEdit,
  type Act,
  type Shown,
} from "./forge-panel-parts";
import { Body, ConfirmBar, useConfirmed } from "./forge-parts";
import { CommentsSection } from "./forge-talk";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

export function Summary({ bots, ...props }: Shown & { bots: ReactNode }) {
  const [checksOpen, setChecksOpen] = useState(false);
  const t = useTranslation();
  return (
    <div className="flex min-h-0 flex-1 flex-col overflow-y-auto pb-12">
      <Meta {...props} bots={bots} />
      <Description {...props} />
      <Section title={t("Checks")} open={checksOpen} onOpenChange={setChecksOpen}>
        <Checks {...props} />
      </Section>
      <CommentsSection {...props} />
    </div>
  );
}

/** Reviewers, labels and bots, each with its editor behind a button. */
function Meta({ bots, ...props }: Shown & { bots: ReactNode }) {
  const { shown, busy, act } = props;
  const t = useTranslation();
  const item = itemOf(shown);
  const logins = (list: { login?: string }[]) => list.map((each) => each.login ?? "").filter(Boolean);
  const asked = logins(item.reviewRequests ?? []);
  const people = [...new Set([...asked, ...logins((item.reviews ?? []).map((review) => review.author ?? {}))])].sort();
  return (
    <div className="flex flex-col gap-1 px-4 pt-3 pb-1">
      <MetaRow icon="users" label={t("Reviewers")}>
        {people.map((login) => (
          <Face
            key={login}
            login={login}
            size={18}
            picture={pictureOf(props, login)}
            role="img"
            aria-hidden={false}
            aria-label={login}
            title={login}
          />
        ))}
        {people.length === 0 && t("None")}
        {can(shown, "reviewers") && (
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
        )}
      </MetaRow>
      <LabelsRow {...props} />
      {bots}
    </div>
  );
}

export function LabelsRow({ shown, busy, act }: Shown) {
  const t = useTranslation();
  const labels = itemOf(shown).labels ?? [];
  return (
    <MetaRow icon="tag" label={t("Labels")}>
      {labels.map((label) => (
        <LabelChip
          key={label.name}
          name={label.name}
          color={label.color}
          className="inline-flex h-4.5 max-w-48 text-xs"
        />
      ))}
      {labels.length === 0 && t("None")}
      {can(shown, "labels") && (
        <Editor icon="tag" label={t("Edit labels")}>
          <Removable
            label="Labels"
            none="none"
            names={labels.map((label) => label.name)}
            busy={busy}
            remove={(name) => act({ type: "remove_label", name })}
          />
          <LineField
            label={t("Label")}
            action={t("Add")}
            busy={busy}
            send={(name, taken) => act({ type: "add_label", name }, taken)}
          />
        </Editor>
      )}
    </MetaRow>
  );
}

export function Editor({ icon, label, children }: { icon: IconName; label: string; children: ReactNode }) {
  return (
    <Popover>
      <PopoverTrigger render={<GlyphButton icon={icon} label={label} />} />
      <PopoverContent className="flex w-70 flex-col gap-2 p-3">{children}</PopoverContent>
    </Popover>
  );
}

export function Description({ session, page, shown, busy, act }: Shown) {
  const t = useTranslation();
  const [open, setOpen] = useState(true);
  const text = itemOf(shown).body ?? "";
  const written = useEditDraft(page, "body", text, usePrivateTo(session));
  const edits = can(shown, "edit");
  const edit = () => {
    written.begin();
    setOpen(true);
  };
  return (
    <Section
      title={t("Description")}
      open={open}
      onOpenChange={setOpen}
      end={
        edits &&
        written.draft === undefined && <GlyphButton icon="pencil" label={t("Edit description")} onClick={edit} />
      }
    >
      {written.draft !== undefined ? (
        <BodyEditor {...written} draft={written.draft} busy={busy} act={act} />
      ) : text ? (
        <Body session={session} text={text} />
      ) : (
        <p className="text-sm text-muted italic">{t("No description provided.")}</p>
      )}
    </Section>
  );
}

function BodyEditor({
  draft,
  stale,
  begin,
  change,
  close,
  busy,
  act,
}: Omit<ReturnType<typeof useEditDraft>, "draft"> & { draft: string; busy: boolean; act: Act }) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-2">
      {stale && <StaleEdit load={begin} />}
      <Textarea label={t("Description")} rows={8} value={draft} onChange={(event) => change(event.target.value)} />
      <span className="flex gap-2">
        <Button variant="secondary" disabled={busy} onClick={() => void act({ type: "set_body", body: draft }, close)}>
          {t("Save")}
        </Button>
        <Button variant="ghost" onClick={close}>
          {t("Cancel")}
        </Button>
      </span>
    </div>
  );
}

const outcomesOf = (shown: ForgeItem) => shown.checks.map((_, at) => outcome(shown, at));

export const HEADINGS = {
  Failed: "Some checks were not successful",
  Running: "Some checks haven't completed yet",
  Passed: "All checks have passed",
} as const;

/** "9 of 10 passing" beside the tabs, which opens the checks over what is read. */
export function ChecksLine(props: Shown) {
  const { shown } = props;
  const t = useTranslation();
  const [side, setSide] = useState<"top" | "bottom">("bottom");
  const outcomes = outcomesOf(shown);
  const checks = shown.checks.map((check, at) => ({ ...check, outcome: outcomes[at]! }));
  if (outcomes.length === 0) return null;
  const worst = outcomes.includes("Failed") ? "Failed" : outcomes.includes("Running") ? "Running" : "Passed";
  const words = passing(outcomes, t);
  return (
    <Popover>
      <PopoverTrigger
        aria-label={checksSummary(shown.checks)}
        className="flex min-w-0 items-center gap-1 rounded-sm text-xs text-muted tabular-nums hover:text-foreground"
        onClick={(event) => {
          const { top, bottom } = event.currentTarget.getBoundingClientRect();
          setSide(top > window.innerHeight - bottom ? "top" : "bottom");
        }}
      >
        <OutcomeIcon outcome={worst} />
        <span className="min-w-0 truncate">{words}</span>
      </PopoverTrigger>
      <PopoverContent align="end" side={side} className="max-h-96 w-80 max-w-(--available-width) overflow-y-auto p-4">
        <p className="text-sm font-medium">{t(HEADINGS[worst])}</p>
        <p className="mt-2 mb-2 text-xs text-muted">{words}</p>
        <ChecksList session={props.session} checks={checks} />
      </PopoverContent>
    </Popover>
  );
}

const SETTLED = ["Passed", "Skipped"];

/** The checks as short lines, those still in the way first and the settled ones behind a button. */
export function ChecksList({
  session,
  checks,
}: {
  session: string;
  checks: (Pick<ForgeCheck, "name" | "url"> & { outcome: Outcome })[];
}) {
  const t = useTranslation();
  const [all, showAll] = useState(false);
  const placed = checks.map((check, place) => ({ ...check, place }));
  const waiting = ["Failed", "Running"].flatMap((wanted) => placed.filter((check) => check.outcome === wanted));
  const settled = placed.filter((check) => SETTLED.includes(check.outcome));
  const folds = waiting.length > 0 && settled.length > 0;
  return (
    <>
      <ul aria-label={t("Checks")} className="flex flex-col gap-1 text-xs">
        {[...waiting, ...(all || !folds ? settled : [])].map((check) => (
          <li key={check.place} className="flex items-center gap-2">
            <OutcomeIcon outcome={check.outcome} />
            <span className="min-w-0 flex-1 truncate" title={check.name}>
              {check.name}
            </span>
            <span className="flex-none text-muted">{t(check.outcome)}</span>
            {isWeb(check.url) && (
              <button
                type="button"
                aria-label={`${t("Details")}: ${check.name}`}
                className="flex-none text-accent hover:underline"
                onClick={() => void openLink(session, check.url)}
              >
                {t("Details")}
              </button>
            )}
          </li>
        ))}
      </ul>
      {folds && (
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={all}
          className="mt-1 h-6 min-h-6 px-2 text-xs"
          onClick={() => showAll(!all)}
        >
          {t(all ? "Show less" : "Show all")}
        </Button>
      )}
    </>
  );
}

/** The checks; one that ran on the host's CI shows its failed log and runs again from here. */
function Checks({ session, scope, number, shown }: Shown) {
  const t = useTranslation();
  const [log, setLog] = useState<{ name: string; text: string }>();
  const [busy, setBusy] = useState(false);
  const ci = async (name: string, action: Parameters<typeof forgeCi>[2]) => {
    setBusy(true);
    const text = await forgeCi(scope, number, action).catch(String);
    setLog({ name, text });
    setBusy(false);
  };
  const outcomes = outcomesOf(shown);
  const { checksError } = itemOf(shown);
  if (checksError) return <p className="text-xs whitespace-pre-wrap text-danger">{checksError}</p>;
  if (outcomes.length === 0) return <p className="text-xs text-muted">{t("No checks reported.")}</p>;
  return (
    <div className="-mx-2">
      <ul aria-label={t("Checks")} className="flex flex-col text-xs">
        {shown.checks.map((check, at) => {
          const failed = outcomes[at] === "Failed";
          const act = (label: string, action: Parameters<typeof forgeCi>[2]) => (
            <Button variant="ghost" size="xs" disabled={busy} onClick={() => void ci(check.name, action)}>
              {t(label)}
            </Button>
          );
          return (
            <li
              key={at}
              className="flex min-h-9 items-center gap-2 rounded-control px-2 transition-colors hover:bg-hover"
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
          className="mt-2 max-h-80 w-full overflow-auto rounded-control bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap"
        >
          {log.text}
        </pre>
      )}
    </div>
  );
}

/** The layer's place in its stack, the way to the other layers, and Merge stack and Rebase stack. */
export function StackMenu({
  scope,
  number,
  rows,
  open,
  refresh,
}: {
  scope: ForgeScope;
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
      (token) => forgeStack(scope, number, action, token),
      async (done) => {
        setOutcome(done);
        await refresh();
      },
    );
  return (
    <Popover>
      <PopoverTrigger
        render={
          <Button variant="ghost" size="xs" className="flex-none">
            <Icon name="layers" className="size-3.5" />
            {`${stack.indexOf(number) + 1}/${stack.length}`}
          </Button>
        }
      />
      <PopoverContent className="w-90 max-w-(--available-width)">
        <div className="flex flex-col gap-2 text-sm">
          <ol aria-label={t("Stack")} className="-mx-1 flex flex-col">
            {stack.map((layer) => {
              const row = rows.find((each) => each.number === layer);
              const result = outcome?.layers.find((each) => each.number === layer);
              return (
                <li key={layer} aria-current={layer === number ? "true" : undefined}>
                  <button type="button" className="text-left" onClick={() => open(layer)}>
                    {t("#{number} {title} onto {base}", {
                      number: layer,
                      title: row?.title ?? "",
                      base: row?.base ?? "",
                    })}
                  </button>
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
