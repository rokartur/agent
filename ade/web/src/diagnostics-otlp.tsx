// The OpenTelemetry export form at the end of the Diagnostics page: one address a signal, saved in this device's
// settings and used from the next start. Nothing is exported until the user types an address here or sets one in the
// environment, and Test posts one empty export to the address shown. Adapted from T3 Code,
// apps/web/src/components/settings/TelemetryExportSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useId, useRef, useState } from "react";
import { DiagnosticsIcon } from "./diagnostics-icons";
import {
  checkOtlp,
  errorText,
  OTLP_KEY,
  saveOtlp,
  useOtlpState,
  type OtlpSignal,
  type OtlpSignalState,
  type OtlpState,
} from "./diagnostics-ipc";
import { endpointStatus, isHttpUrl, OTLP_SIGNALS, runningOverride, type EndpointCheck } from "./diagnostics-model";
import { EmptyRows } from "./diagnostics-parts";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsSection } from "./settings-layout";

/** The id the settings search and links land on. */
export const TELEMETRY_EXPORT_ID = "telemetry-export";

type Checks = Partial<Record<OtlpSignal, EndpointCheck>>;

const signalState = (state: OtlpState, signal: OtlpSignal): OtlpSignalState =>
  state.signals.find((entry) => entry.signal === signal) ?? {
    signal,
    saved: "",
    running: null,
    source: "off",
    variable: null,
    restart_needed: false,
  };

export function TelemetryExportSettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useOtlpState();
  if (state.data === null) {
    return (
      <SettingsSection id={TELEMETRY_EXPORT_ID} title={t("OpenTelemetry export")}>
        <SettingsGroup>
          {state.error ? (
            <p role="alert" className="px-4 py-4 text-xs text-danger sm:px-5">
              {state.error}
            </p>
          ) : (
            <EmptyRows label={t("Loading export settings...")} />
          )}
        </SettingsGroup>
      </SettingsSection>
    );
  }
  return <TelemetryExportForm state={state.data} onSaved={(next) => client.setQueryData(OTLP_KEY, next)} />;
}

export function TelemetryExportForm({ state, onSaved }: { state: OtlpState; onSaved: (next: OtlpState) => void }) {
  const t = useTranslation();
  const formId = useId();
  const [draft, setDraft] = useState<Partial<Record<OtlpSignal, string>>>({});
  const [saving, setSaving] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const locked = state.locked !== null;
  const value = (signal: OtlpSignal) => draft[signal] ?? signalState(state, signal).saved;
  /** The address a signal's row stands for: what the environment decided, else what the field holds. */
  const shown = (signal: OtlpSignal) => {
    const override = runningOverride(signalState(state, signal), t);
    return override ? override.url : value(signal).trim();
  };
  const [checks, setChecks] = useState<Checks>(() =>
    Object.fromEntries(
      OTLP_SIGNALS.flatMap(({ signal }) => {
        const url = shown(signal);
        return isHttpUrl(url) ? [[signal, { url, result: null }]] : [];
      }),
    ),
  );
  const changedSignals = OTLP_SIGNALS.filter(({ signal }) => value(signal).trim() !== signalState(state, signal).saved);
  const changed = changedSignals.length > 0;

  const sendCheck = async (signal: OtlpSignal, attempt: EndpointCheck) => {
    // An address the environment set is known here without its credentials, so the app tests the one it runs with.
    const typed = runningOverride(signalState(state, signal), t) ? undefined : attempt.url;
    let result: EndpointCheck["result"] = null;
    try {
      result = await checkOtlp(signal, typed);
    } catch (error) {
      setFailure(errorText(error));
    }
    setChecks((previous) => {
      if (previous[signal] !== attempt) return previous;
      const next = { ...previous };
      if (result) next[signal] = { url: attempt.url, result };
      else delete next[signal];
      return next;
    });
  };
  const checkEndpoint = (signal: OtlpSignal, url: string) => {
    if (!isHttpUrl(url)) return;
    const attempt: EndpointCheck = { url, result: null };
    setFailure(null);
    setChecks((previous) => ({ ...previous, [signal]: attempt }));
    void sendCheck(signal, attempt);
  };
  // The addresses already in use are tested once when the form opens, as its rows say "Checking…".
  const opened = useRef(false);
  useEffect(() => {
    if (opened.current) return;
    opened.current = true;
    for (const { signal } of OTLP_SIGNALS) {
      const check = checks[signal];
      if (check?.result === null) void sendCheck(signal, check);
    }
  });

  const save = async () => {
    if (saving || !changed) return;
    setSaving(true);
    setMessage(null);
    setFailure(null);
    try {
      onSaved(await saveOtlp(Object.fromEntries(changedSignals.map(({ signal }) => [signal, value(signal).trim()]))));
      setDraft({});
      setMessage(t("Saved. Restart Agent to apply."));
    } catch (error) {
      setFailure(errorText(error));
    } finally {
      setSaving(false);
    }
  };

  return (
    <SettingsSection id={TELEMETRY_EXPORT_ID} title={t("OpenTelemetry export")}>
      <SettingsGroup>
        <form
          className="grid gap-4 px-4 py-4 sm:px-5"
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <p className="text-xs text-muted">
            {t(
              "Send traces, metrics, and logs to an OTLP HTTP receiver. Restart Agent to apply. Environment variables override these settings.",
            )}
          </p>
          {state.disabled ? <Note tone="warning">{state.disabled}</Note> : null}
          {state.locked ? (
            <Note>
              {t("{path} sets the export addresses, so they cannot be changed here.", { path: state.locked })}
            </Note>
          ) : null}
          {state.warnings.map((warning) => (
            <Note key={warning} tone="warning">
              {warning}
            </Note>
          ))}
          {OTLP_SIGNALS.map(({ signal, label }) => {
            const entry = signalState(state, signal);
            const override = runningOverride(entry, t);
            const url = shown(signal);
            const check = endpointStatus(url, checks[signal], t);
            const status = override ? { label: `${override.label} · ${check.label}`, dot: check.dot } : check;
            const outcome = checks[signal]?.url === url ? checks[signal]?.result : null;
            const id = `${formId}-${signal}`;
            return (
              <div key={signal} className="grid gap-1.5" data-signal={signal}>
                <div className="flex items-center justify-between gap-3">
                  <div className="flex items-center gap-1.5">
                    <span aria-hidden className={cn("size-1.5 shrink-0 rounded-full", status.dot)} />
                    <span
                      aria-hidden
                      className="text-sm font-medium text-foreground"
                      onClick={() => document.getElementById(id)?.focus()}
                    >
                      {t(label)}
                    </span>
                  </div>
                  <span
                    role="status"
                    className="text-xs text-muted"
                    title={outcome?.result === "unreachable" ? outcome.message : undefined}
                  >
                    {status.label}
                  </span>
                </div>
                <div className="flex gap-2">
                  <div className="min-w-0 flex-1">
                    <Input
                      id={id}
                      label={t(label)}
                      hideLabel
                      type="url"
                      pattern="[Hh][Tt][Tt][Pp][Ss]?://.*"
                      title={t("Enter an HTTP or HTTPS endpoint, or leave empty to disable export.")}
                      placeholder={`http://localhost:4318/v1/${signal}`}
                      autoComplete="off"
                      spellCheck={false}
                      value={value(signal)}
                      disabled={saving || locked}
                      onChange={(event) => {
                        const next = event.target.value;
                        setDraft((previous) => {
                          const updated = { ...previous, [signal]: next };
                          if (next.trim() === entry.saved) delete updated[signal];
                          return updated;
                        });
                        setMessage(null);
                        setFailure(null);
                      }}
                    />
                  </div>
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    aria-label={t("Test {signal} endpoint", { signal })}
                    disabled={!isHttpUrl(url) || (checks[signal]?.url === url && checks[signal]?.result === null)}
                    onClick={() => checkEndpoint(signal, url)}
                  >
                    {t("Test")}
                  </Button>
                </div>
                {entry.restart_needed || override?.variable ? (
                  <p className="break-all text-xs text-muted">
                    {override?.variable ? (
                      <>
                        {entry.running ? t("Running: {url} from", { url: entry.running }) : t("Running: Disabled from")}{" "}
                        <code className="font-mono">{override.variable}</code>
                      </>
                    ) : entry.running ? (
                      t("Running: {url}", { url: entry.running })
                    ) : (
                      t("Running: Disabled")
                    )}
                  </p>
                ) : null}
              </div>
            );
          })}
          {failure ? (
            <p role="alert" className="flex items-start gap-2 text-xs text-danger">
              <DiagnosticsIcon name="triangle-alert" className="mt-px size-3.5" />
              <span className="min-w-0 wrap-anywhere">{failure}</span>
            </p>
          ) : null}
          <div className="flex items-center justify-between gap-3">
            <p role="status" className="text-xs text-muted">
              {message}
            </p>
            <div className="flex shrink-0 gap-2">
              <Button
                type="button"
                size="sm"
                variant="ghost"
                disabled={!changed || saving}
                onClick={() => {
                  setDraft({});
                  setMessage(null);
                  setFailure(null);
                  for (const { signal } of OTLP_SIGNALS) {
                    const entry = signalState(state, signal);
                    if (runningOverride(entry, t)) continue;
                    if (checks[signal]?.url !== entry.saved) checkEndpoint(signal, entry.saved);
                  }
                }}
              >
                {t("Discard")}
              </Button>
              <Button type="submit" size="sm" variant="primary" disabled={!changed || locked} loading={saving}>
                {saving ? t("Saving…") : t("Save")}
              </Button>
            </div>
          </div>
        </form>
      </SettingsGroup>
    </SettingsSection>
  );
}

function Note({ tone, children }: { tone?: "warning"; children: string }) {
  return <p className={cn("text-xs wrap-anywhere", tone === "warning" ? "text-warning" : "text-muted")}>{children}</p>;
}
