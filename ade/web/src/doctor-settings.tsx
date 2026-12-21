// Settings → Diagnostics → Database: the doctor in the window. T3 Code's Settings has a Database section that offers to
// reclaim space, or gives the command to run on that machine (DatabaseStorageNotice). This one shows the whole check
// of Agent's store: what it holds, what is wrong, the repairs the running store allows, and the command for the ones
// that need Agent closed. The account check runs the Agent CLI's `agent doctor`, and only when asked: it reaches every
// provider an account is saved for.
import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Fragment, useState } from "react";
import {
  DOCTOR_KEY,
  doctorAccounts,
  doctorInspect,
  doctorRepair,
  type AccountsReport,
  type Repair,
  type RepairId,
  type RepairOutcome,
  type Report,
} from "./doctor-ipc";
import {
  ALL_PROVIDERS,
  SEVERITY,
  accountsCommand,
  accountsDetail,
  accountsState,
  descriptionLines,
  destructive,
  errorText,
  providerChoices,
  providerOf,
  repairGroups,
  sortedFindings,
  storeLine,
  storeState,
} from "./doctor-model";
import { useTranslation } from "./internationalization";
import { ConfirmDialog, GroupNote, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import "./tool-settings.css";

/** What the section shows: the last check, the last repair, the last account check, and what is under way. */
export interface DoctorState {
  readonly report: Report | null;
  readonly checking: boolean;
  readonly checkError: string | null;
  readonly outcome: RepairOutcome | null;
  readonly repairError: string | null;
  readonly accounts: AccountsReport | null;
  readonly accountsRunning: boolean;
  readonly accountsError: string | null;
}

export interface DoctorActions {
  readonly check: () => void;
  /** Runs one repair; resolves once the store was checked again or the repair failed. */
  readonly repair: (id: RepairId) => Promise<void>;
  /** Resolves whether the text reached the clipboard. */
  readonly copy: (text: string) => Promise<boolean>;
  readonly checkAccounts: (provider: string | undefined) => void;
}

/** The section wired to the app: it checks the store when it first shows, and again only when asked. */
export function DoctorSettings() {
  const client = useQueryClient();
  const report = useQuery({ queryKey: DOCTOR_KEY, queryFn: doctorInspect, staleTime: Infinity, retry: false });
  const [outcome, setOutcome] = useState<RepairOutcome | null>(null);
  const [repairError, setRepairError] = useState<string | null>(null);
  const accounts = useMutation({ mutationFn: (provider: string | undefined) => doctorAccounts(provider) });
  const actions: DoctorActions = {
    check: () => {
      setOutcome(null);
      setRepairError(null);
      void report.refetch();
    },
    repair: async (id) => {
      setRepairError(null);
      try {
        const done = await doctorRepair([id]);
        setOutcome(done);
        client.setQueryData(DOCTOR_KEY, done.report);
      } catch (error) {
        setRepairError(errorText(error));
      }
    },
    copy: (text) =>
      navigator.clipboard.writeText(text).then(
        () => true,
        () => false,
      ),
    checkAccounts: (provider) => accounts.mutate(provider),
  };
  return (
    <DoctorSettingsView
      state={{
        report: report.data ?? null,
        checking: report.isFetching,
        checkError: report.error ? errorText(report.error) : null,
        outcome,
        repairError,
        accounts: accounts.data ?? null,
        accountsRunning: accounts.isPending,
        accountsError: accounts.error ? errorText(accounts.error) : null,
      }}
      actions={actions}
    />
  );
}

export function DoctorSettingsView({ state, actions }: { state: DoctorState; actions: DoctorActions }) {
  const t = useTranslation();
  const [confirming, setConfirming] = useState<Repair | null>(null);
  const { report } = state;
  return (
    <>
      <ToolSection
        id="doctor-database"
        title={t("Database")}
        description={t(
          "Agent's store: the index of projects and sessions, each session's transcript, and the copies kept next to them. The check only reads it.",
        )}
        action={
          <Button variant="ghost" size="sm" loading={state.checking} onClick={actions.check}>
            {t("Check again")}
          </Button>
        }
      >
        {state.checkError && <GroupNote tone="warning">{state.checkError}</GroupNote>}
        {report ? (
          <StoreRows report={report} />
        ) : (
          !state.checkError && <GroupNote>{t("Checking the store…")}</GroupNote>
        )}
      </ToolSection>
      {report?.exists && (
        <RepairRows
          report={report}
          outcome={state.outcome}
          error={state.repairError}
          copy={actions.copy}
          ask={setConfirming}
        />
      )}
      <AccountRows
        providers={report?.providers ?? []}
        result={state.accounts}
        running={state.accountsRunning}
        error={state.accountsError}
        check={actions.checkAccounts}
      />
      {confirming && (
        <ConfirmDialog
          title={t("Run {repair}?", { repair: confirming.title })}
          description={descriptionLines(confirming.description).join(" ")}
          confirmLabel={t("Run repair")}
          danger={destructive(confirming)}
          onConfirm={async () => {
            await actions.repair(confirming.id);
            return true;
          }}
          onClose={() => setConfirming(null)}
        />
      )}
    </>
  );
}

function StoreRows({ report }: { report: Report }) {
  const t = useTranslation();
  if (!report.exists) {
    return <GroupNote>{t("No Agent store in {root} yet. Nothing to check.", { root: report.root })}</GroupNote>;
  }
  const state = storeState(report);
  const findings = sortedFindings(report.findings);
  return (
    <>
      <ToolRow
        label={t("Store")}
        title={
          <>
            {t("Store")}
            <StateBadge label={t(state.label)} tone={state.tone} />
          </>
        }
        description={storeLine(report)}
        status={<Mono>{report.root}</Mono>}
      />
      {findings.length > 0 && (
        <ToolRow title={t("Findings")}>
          <ul aria-label={t("Findings")} className="mt-3 flex flex-col gap-2">
            {findings.map((finding, at) => (
              <li key={`${finding.kind}-${at}`} className="flex items-start gap-2 text-xs leading-[18px]">
                <StateBadge label={t(SEVERITY[finding.severity].label)} tone={SEVERITY[finding.severity].tone} />
                <span className="min-w-0 select-text break-words">{finding.message}</span>
              </li>
            ))}
          </ul>
        </ToolRow>
      )}
    </>
  );
}

function RepairRows({
  report,
  outcome,
  error,
  copy,
  ask,
}: {
  report: Report;
  outcome: RepairOutcome | null;
  error: string | null;
  copy: (text: string) => Promise<boolean>;
  ask: (repair: Repair) => void;
}) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  const groups = repairGroups(report);
  const copyCommand = async () => {
    if (!(await copy(report.command))) return;
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };
  return (
    <ToolSection
      id="doctor-repairs"
      title={t("Repairs")}
      description={t(
        "Each repair copies what it changes first. Repairs of index.log run only while Agent is closed, from a terminal.",
      )}
    >
      {error && <GroupNote tone="warning">{error}</GroupNote>}
      {outcome && <Outcome outcome={outcome} />}
      {report.repairs.length === 0 && <GroupNote>{t("Nothing to repair.")}</GroupNote>}
      {groups.window.map((repair) => (
        <ToolRow
          key={repair.id}
          title={
            <>
              {repair.title}
              {repair.recommended && <StateBadge label={t("Recommended")} tone="info" />}
            </>
          }
          label={repair.title}
          description={<Lines text={repair.description} />}
          control={
            <Button
              variant={repair.recommended ? "primary" : "secondary"}
              size="sm"
              aria-label={t("Run {repair}", { repair: repair.title })}
              onClick={() => ask(repair)}
            >
              {t("Run")}
            </Button>
          }
        />
      ))}
      {groups.closed.map((repair) => (
        <ToolRow
          key={repair.id}
          title={
            <>
              {repair.title}
              {repair.recommended && <StateBadge label={t("Recommended")} tone="info" />}
              <StateBadge label={t("Needs Agent closed")} tone="neutral" />
            </>
          }
          label={repair.title}
          description={<Lines text={repair.description} />}
          status={
            <>
              {t("Quit Agent, then run in a terminal:")} <Mono>{report.command}</Mono>
            </>
          }
          control={
            <Button
              variant="secondary"
              size="sm"
              aria-label={t("Copy the command for {repair}", { repair: repair.title })}
              onClick={() => void copyCommand()}
            >
              {copied ? t("Copied") : t("Copy command")}
            </Button>
          }
        />
      ))}
    </ToolSection>
  );
}

/** Text the terminal prints over indented lines, a line each. */
function Lines({ text }: { text: string }) {
  return descriptionLines(text).map((line, at) => (
    <Fragment key={at}>
      {at > 0 && <br />}
      {line}
    </Fragment>
  ));
}

/** What the last repair did, line by line as `Agent doctor` prints it, and why it stopped if it did. */
function Outcome({ outcome }: { outcome: RepairOutcome }) {
  const t = useTranslation();
  return (
    <div role="status" aria-label={t("Last repair")} className="flex flex-col">
      {outcome.lines.length > 0 && (
        <div className="tool-settings-note flex flex-col gap-1 select-text">
          {outcome.lines.map((line, at) => (
            <span key={at}>{line}</span>
          ))}
        </div>
      )}
      {outcome.error && <GroupNote tone="warning">{outcome.error}</GroupNote>}
    </div>
  );
}

function AccountRows({
  providers,
  result,
  running,
  error,
  check,
}: {
  providers: readonly string[];
  result: AccountsReport | null;
  running: boolean;
  error: string | null;
  check: (provider: string | undefined) => void;
}) {
  const t = useTranslation();
  const [choice, setChoice] = useState(ALL_PROVIDERS);
  const choices = providerChoices(providers).map((option) =>
    option.value === ALL_PROVIDERS ? { ...option, label: t(option.label) } : option,
  );
  const state = result && accountsState(result);
  return (
    <ToolSection
      id="doctor-accounts"
      title={t("Accounts")}
      description={t(
        "Runs agent doctor from the Agent CLI: each saved account is checked and answers in one line. It runs only when you ask.",
      )}
    >
      <ToolRow
        title={t("Saved accounts")}
        description={result && state ? accountsDetail(result) : t("Not checked yet.")}
        status={
          result &&
          state && (
            <>
              <StateBadge label={t(state.label)} tone={state.tone} /> <Mono>{accountsCommand(result)}</Mono>
            </>
          )
        }
        control={
          <>
            {providers.length > 0 && (
              <SelectRoot
                label={t("Provider")}
                options={choices}
                value={choice}
                placeholder={t("Provider")}
                onValueChange={setChoice}
              >
                <SelectControl>
                  <SelectTrigger aria-label={t("Provider")} className="w-44" />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            )}
            <Button variant="secondary" size="sm" loading={running} onClick={() => check(providerOf(choice))}>
              {t("Check accounts")}
            </Button>
          </>
        }
      >
        {error && <p className="mt-3 text-xs text-secondary">{error}</p>}
        {result && result.lines.length > 0 && (
          <ul aria-label={t("Account results")} className="mt-3 flex flex-col gap-2">
            {result.lines.map((line) => (
              <li key={line.account} className="flex items-start gap-2 text-xs leading-[18px]">
                <StateBadge
                  label={line.state === "ok" ? "OK" : "FAIL"}
                  tone={line.state === "ok" ? "success" : "danger"}
                />
                <Mono>{line.account}</Mono>
                <span className="min-w-0 select-text break-words">{line.detail}</span>
              </li>
            ))}
          </ul>
        )}
      </ToolRow>
    </ToolSection>
  );
}
