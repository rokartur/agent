// Add provider: what to add, its details, then the sign-in of a subscription. Settings → Providers, the model picker,
// `/login` and the welcome page open it.
// Adapted from T3 Code, apps/web/src/components/settings/AddProviderInstanceDialog.tsx, AcpRegistrySearchStep.tsx,
// ProviderAuthenticationSection.tsx and apps/web/src/components/ui/wizard.tsx at
// d2e6487045597eac7601be7837503b8e280b368d. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { ACCOUNTS_KEY, deviceAccounts } from "./agent-accounts";
import {
  accountRow,
  choiceKey,
  choiceProvider,
  draftProblems,
  filled,
  isAdded,
  keyProvider,
  subscriptionOf,
  SUBSCRIPTIONS,
  type Choice,
  type Draft,
  type Start,
} from "./agent-accounts-model";
import type { AccountLoginPage, DeviceAccounts } from "./bindings";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink, sessionAction } from "./ipc";
import { composing } from "./keys";
import { searchRegistry, useRegistryChange, type Release } from "./provider-registry";
import { commandLines, KEEPS_SIGN_IN_OPEN, type ProvidersView } from "./providers";
import { providerChange, providersView } from "./providers-ipc";
import { AdvancedSettings, SettingsGroup, SettingsRow } from "./settings-layout";
import { ProviderMark } from "./usage-mark";

interface AddProviderProps {
  start?: Start;
  /** The thread whose agent reads the accounts again once one is added. */
  session?: string;
  /** Opens at the search of more agents instead of the tiles. */
  searching?: boolean;
  /** Told the row Settings → Providers lists the new provider under. */
  onAdded?: (row: string) => void;
  close: () => void;
}

export default function AddProviderDialog(props: AddProviderProps) {
  const t = useTranslation();
  const view = useQuery({ queryKey: ["providers"], queryFn: providersView });
  const agent = view.data?.providers.find((entry) => entry.id === "agent-serve");
  const locked = !!view.data && (view.data.providers_locked || view.data.agents_locked);
  const takesAccounts = !!agent && agent.enabled && agent.path !== null && !locked;
  const saved = useQuery({
    queryKey: ACCOUNTS_KEY,
    queryFn: () => deviceAccounts(null),
    retry: false,
    enabled: takesAccounts,
  });
  const error = view.error ?? saved.error;
  if (view.data && (!takesAccounts || saved.data))
    return <Wizard {...props} view={view.data} saved={takesAccounts ? saved.data : undefined} />;
  return (
    <Dialog open onOpenChange={(shown) => !shown && props.close()}>
      <DialogPopup className="w-[48rem] max-w-[94vw]">
        <DialogHeader title={t("Add provider")} />
        <DialogBody>
          <p role={error ? "alert" : "status"}>{error ? String(error) : t("Reading providers…")}</p>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function Wizard({
  start,
  session,
  searching,
  onAdded,
  close,
  view,
  saved,
}: AddProviderProps & { view: ProvidersView; saved: DeviceAccounts | undefined }) {
  const t = useTranslation();
  const client = useQueryClient();
  const install = useRegistryChange();
  const formId = useId();
  const accounts = saved?.accounts ?? [];
  const tiles: Choice[] = saved
    ? [
        ...SUBSCRIPTIONS.map(({ provider }): Choice => ({ kind: "subscription", provider })),
        ...saved.methods.map((login): Choice => ({ kind: "pool", login })),
        { kind: "key" },
      ]
    : [];
  const takesAgents = !view.providers_locked && view.providers.every((entry) => entry.offered !== false);
  const [step, setStep] = useState(() => {
    if (!start) return 0;
    return start.again !== undefined && start.choice.kind === "subscription" ? 2 : 1;
  });
  const [choice, choose] = useState<Choice>(
    () => start?.choice ?? tiles.find((tile) => !isAdded(accounts, tile)) ?? tiles[0] ?? { kind: "command" },
  );
  // The tile Back returns to after an agent was opened from the list below the tiles.
  const [tile, setTile] = useState(choice);
  const [drafts, setDrafts] = useState<Record<string, Draft>>(() =>
    start?.draft ? { [choiceKey(choice)]: start.draft } : {},
  );
  const [attempted, setAttempted] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, fail] = useState("");
  const root = useRef<HTMLDivElement>(null);
  const form = useRef<HTMLFormElement>(null);
  const name = useRef<HTMLInputElement>(null);
  // Closing does not stop a save on its way, so its result then goes to a notice.
  const closed = useRef(false);

  const key = choiceKey(choice);
  const again = start?.again;
  const draft = drafts[key] ?? {};
  const fields = again === undefined ? filled(choice, draft, accounts) : { ...filled(choice, draft, []), name: again };
  const problems = draftProblems(choice, fields, accounts, again);
  const shown = attempted ? problems : {};
  const edit = (patch: Draft) => {
    fail("");
    setDrafts((all) => ({ ...all, [key]: { ...all[key], ...patch } }));
  };
  const title = choiceName(choice, t);

  const first = () => {
    if (step === 1) return name.current;
    const more = searching ? root.current?.querySelector<HTMLElement>("[role=searchbox]") : null;
    return more ?? root.current?.querySelector<HTMLElement>("input:checked") ?? null;
  };
  // Before the step is painted, never a frame later: a key pasted at once would land in the field of the last step.
  useLayoutEffect(() => {
    if (step !== 1) return;
    name.current?.focus();
    name.current?.select();
  }, [step, key]);

  const details = (next: Choice) => {
    if (choiceKey(next) !== key) setAttempted(false);
    fail("");
    choose(next);
    setStep(1);
  };
  const back = () => {
    if (!saving) setStep(0);
  };
  const leave = () => {
    closed.current = true;
    close();
  };
  /** Every place that lists providers reads them again, the open thread's agent too. */
  const added = async (row: string) => {
    void client.invalidateQueries({ queryKey: ACCOUNTS_KEY });
    void client.invalidateQueries({ queryKey: ["providers"] });
    onAdded?.(row);
    if (!session) return;
    try {
      await sessionAction(session, "command", "/account --sync");
    } catch {
      notify({
        type: "error",
        title: t("The session could not reload accounts. Reopen the session to use the changes."),
      });
    }
  };
  /** Saves what the form names and answers with its row. */
  const save = async () => {
    const [named, secret] = [fields.name.trim(), fields.secret.trim()];
    if (choice.kind === "agent") {
      const { id, version, verified } = choice.release;
      const executable = fields.program.trim();
      const row = await install.mutateAsync({
        action: "install",
        id,
        version,
        auto: verified && !executable && fields.auto,
        executable,
      });
      return row ?? id;
    }
    if (choice.kind === "command") {
      const command = commandLines(fields.program, fields.args);
      client.setQueryData(["providers"], await providerChange({ type: "add_custom", name: named, command }));
      return `custom:${named}`;
    }
    const replace = again !== undefined;
    if (choice.kind === "pool") {
      const { plugin, name: method } = choice.login;
      const server = fields.server.trim();
      await deviceAccounts({ type: "login", plugin, method, server, name: named, token: secret, replace });
    } else await deviceAccounts({ type: "key", provider: fields.provider, name: named, key: secret, replace });
    return accountRow(fields.provider);
  };
  const submit = async () => {
    if (saving) return;
    if (Object.keys(problems).length > 0) {
      setAttempted(true);
      requestAnimationFrame(() => form.current?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus());
      return;
    }
    if (choice.kind === "subscription") {
      setStep(2);
      return;
    }
    const named = fields.name.trim();
    setSaving(true);
    fail("");
    try {
      const row = await save();
      notify({ type: "success", title: t("{provider} added", { provider: named }) });
      void added(row);
      if (!closed.current) leave();
    } catch (cause) {
      if (closed.current)
        notify({
          type: "error",
          title: t("Could not add {provider}", { provider: named }),
          description: String(cause),
        });
      else fail(String(cause));
      setSaving(false);
    }
  };

  const field = (
    id: "name" | "server" | "secret" | "program",
    label: string,
    more: { description?: string; secret?: boolean; placeholder?: string; fixed?: boolean } = {},
  ) => (
    <SettingsRow
      title={label}
      description={more.description}
      statusId={`${formId}-${id}-problem`}
      status={
        shown[id] && (
          <span role="alert" className="text-danger">
            {t(shown[id])}
          </span>
        )
      }
      control={
        <div className="w-full @min-[32rem]/settings-row:w-56">
          <Input
            ref={id === "name" ? name : undefined}
            label={label}
            hideLabel
            type={more.secret ? "password" : "text"}
            value={fields[id]}
            disabled={more.fixed}
            placeholder={more.placeholder}
            aria-invalid={!!shown[id]}
            aria-describedby={shown[id] ? `${formId}-${id}-problem` : undefined}
            autoComplete={more.secret ? "new-password" : "off"}
            spellCheck={false}
            onChange={(event) => edit({ [id]: event.target.value })}
          />
        </div>
      }
    />
  );

  return (
    <Dialog
      open
      onOpenChange={(open, change) => {
        if (!open && !(step === 2 && KEEPS_SIGN_IN_OPEN.has(change.reason))) leave();
      }}
    >
      <DialogPopup initialFocus={first} className="w-[48rem] max-w-[94vw]">
        <div ref={root}>
          <DialogHeader
            className="border-b-0 pb-3"
            title={step === 2 ? t("Sign in to {name}", { name: title }) : t("Add provider")}
            description={step === 2 ? undefined : t("Add an account or configure a provider on this device.")}
          />
          {step === 2 && choice.kind === "subscription" ? (
            <SignIn
              provider={choice.provider}
              name={fields.name.trim()}
              again={again !== undefined}
              onKey={
                saved?.keys.includes(choice.provider) && again === undefined
                  ? () => {
                      setDrafts((all) => ({ ...all, key: { ...all.key, provider: choice.provider } }));
                      details({ kind: "key" });
                    }
                  : undefined
              }
              onSignedIn={() => void added(accountRow(choice.provider))}
              onBack={again === undefined ? () => setStep(1) : undefined}
              close={leave}
            />
          ) : (
            <>
              {again === undefined && (
                <Steps
                  current={step}
                  picked={title}
                  disabled={(index) => saving || (index === 1 && tiles.length === 0 && step === 0)}
                  go={(index) => {
                    if (index === step) return;
                    if (index === 0) back();
                    else details(tile);
                  }}
                />
              )}
              <Panel>
                {step === 0 ? (
                  <div className="grid grid-cols-1 gap-6">
                    {tiles.length > 0 && (
                      <form
                        id={formId}
                        onSubmit={(event) => {
                          event.preventDefault();
                          details(tile);
                        }}
                      >
                        <fieldset aria-label={t("Provider")} className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                          {tiles.map((option) => (
                            <Tile
                              key={choiceKey(option)}
                              choice={option}
                              checked={choiceKey(option) === choiceKey(tile)}
                              added={isAdded(accounts, option)}
                              pick={() => setTile(option)}
                            />
                          ))}
                        </fieldset>
                      </form>
                    )}
                    {takesAgents && <MoreAgents view={view} choose={details} />}
                    {tiles.length === 0 && !takesAgents && <p>{t("A policy manages the providers on this device.")}</p>}
                  </div>
                ) : (
                  <form
                    key={key}
                    id={formId}
                    ref={form}
                    noValidate
                    autoComplete="off"
                    className="grid grid-cols-1 gap-4"
                    onSubmit={(event) => {
                      event.preventDefault();
                      void submit();
                    }}
                  >
                    {choice.kind === "agent" && <AgentHead release={choice.release} />}
                    <SettingsGroup>
                      {choice.kind === "key" && (
                        <SettingsRow
                          title={t("Provider")}
                          control={
                            <SelectRoot
                              label={t("Provider")}
                              options={(saved?.keys ?? []).map((id) => ({ value: id, label: keyProvider(id) }))}
                              value={fields.provider}
                              onValueChange={(provider) => edit({ provider, name: undefined })}
                            >
                              <SelectControl disabled={again !== undefined}>
                                <SelectTrigger aria-label={t("Provider")} className="w-56 gap-1 px-2" />
                                <SelectPopup />
                              </SelectControl>
                            </SelectRoot>
                          }
                        />
                      )}
                      {choice.kind !== "agent" &&
                        field("name", t("Name"), { placeholder: t("e.g. Work"), fixed: again !== undefined })}
                      {choice.kind === "pool" && field("server", t("Server"))}
                      {choice.kind === "pool" && field("secret", t("Device token"), { secret: true })}
                      {choice.kind === "key" &&
                        field("secret", t("API key"), {
                          secret: true,
                          description: t(
                            "Kept on this device in ~/.agents/accounts.json, which only you can read. This page never shows it again.",
                          ),
                        })}
                      {choice.kind === "command" &&
                        field("program", t("Command"), {
                          description: t("A program on PATH or its full path. It runs without a shell."),
                        })}
                      {choice.kind === "command" && (
                        <SettingsRow
                          title={t("Arguments")}
                          description={t("One argument a line, as written: nothing is quoted or expanded.")}
                          control={
                            <div className="w-full @min-[32rem]/settings-row:w-56">
                              <Textarea
                                label={t("Arguments")}
                                hideLabel
                                rows={3}
                                value={fields.args}
                                placeholder="acp"
                                spellCheck={false}
                                onChange={(event) => edit({ args: event.target.value })}
                              />
                            </div>
                          }
                        />
                      )}
                      {choice.kind === "agent" && !choice.release.verified && field("program", ...overrideOf(t))}
                      {choice.kind === "agent" && choice.release.verified && (
                        <SettingsRow
                          title={t("Automatic updates")}
                          description={t("Installs verified updates when the provider's status is refreshed.")}
                          control={
                            <Switch
                              aria-label={t("Automatic updates")}
                              checked={fields.auto}
                              disabled={fields.program.trim() !== ""}
                              onCheckedChange={(auto) => edit({ auto })}
                            />
                          }
                        />
                      )}
                    </SettingsGroup>
                    {choice.kind === "agent" && choice.release.verified && (
                      <div>
                        <AdvancedSettings targetIds={[]}>{field("program", ...overrideOf(t))}</AdvancedSettings>
                      </div>
                    )}
                  </form>
                )}
              </Panel>
              {error && (
                <p role="alert" className="px-4 pt-3 text-sm text-danger">
                  {error}
                </p>
              )}
              <Footer>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  disabled={saving}
                  onClick={step === 0 || again !== undefined ? leave : back}
                >
                  {step === 0 || again !== undefined ? t("Cancel") : t("Back")}
                </Button>
                {(step === 1 || tiles.length > 0) && (
                  <Button key={step} type="submit" form={formId} size="sm" loading={saving}>
                    {step === 0 ? t("Next") : again === undefined ? t("Add provider") : t("Save")}
                  </Button>
                )}
              </Footer>
            </>
          )}
        </div>
      </DialogPopup>
    </Dialog>
  );
}

type Translate = ReturnType<typeof useTranslation>;

const overrideOf = (t: Translate): [string, { description: string }] => [
  t("Executable"),
  { description: t("The full path of a program you already have. Agent never removes this file.") },
];

function choiceName(choice: Choice, t: Translate) {
  if (choice.kind === "subscription") return subscriptionOf(choice.provider)!.name;
  if (choice.kind === "pool") return choice.login.name;
  if (choice.kind === "agent") return choice.release.name;
  return choice.kind === "key" ? t("API key") : t("Local command");
}

function Footer({ children }: { children: ReactNode }) {
  return <div className="flex justify-end gap-2 px-4 py-3">{children}</div>;
}

/** The step's content, whose height moves to the next one's. */
function Panel({ children }: { children: ReactNode }) {
  const content = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState<number>();
  useLayoutEffect(() => {
    const element = content.current!;
    const measure = () => setHeight(element.offsetHeight);
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(element);
    return () => watch.disconnect();
  }, []);
  return (
    <div className="border-y border-border/50 bg-surface-muted/40">
      <div
        style={{ height }}
        className="max-h-[calc(100dvh-16rem)] overflow-x-hidden overflow-y-auto transition-[height] duration-200 ease-out motion-reduce:transition-none"
      >
        <div ref={content} className="px-4 py-5 text-sm">
          {children}
        </div>
      </div>
    </div>
  );
}

function Steps({
  current,
  picked,
  disabled,
  go,
}: {
  current: number;
  /** What the first step chose, shown once it is behind. */
  picked: string;
  disabled: (step: number) => boolean;
  go: (step: number) => void;
}) {
  const t = useTranslation();
  return (
    <ol
      aria-label={t("Setup progress")}
      className="mx-4 mb-4 grid grid-cols-2 gap-1 rounded-xl bg-surface-muted p-1 ring-1 ring-foreground/5"
    >
      {[t("Provider"), t("Details")].map((step, index) => (
        <li key={step} className="min-w-0">
          <button
            type="button"
            disabled={disabled(index)}
            aria-current={index === current ? "step" : undefined}
            onClick={() => go(index)}
            className="flex w-full min-w-0 items-center gap-2 rounded-lg px-2.5 py-2 text-left text-secondary outline-none hover:bg-surface focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-inset disabled:hover:bg-transparent aria-[current=step]:bg-surface aria-[current=step]:text-foreground aria-[current=step]:shadow-xs aria-[current=step]:ring-1 aria-[current=step]:ring-foreground/5 aria-[current=step]:ring-inset"
          >
            <span
              aria-hidden
              className={cn(
                "grid size-5 shrink-0 place-items-center rounded-full text-sm font-medium ring-1",
                index < current && "bg-accent text-accent-foreground ring-accent",
                index === current && "bg-accent/10 text-accent ring-accent/30",
                index > current && "bg-surface text-secondary ring-foreground/10",
              )}
            >
              {index < current ? <Icon name="check" className="size-3.5" /> : index + 1}
            </span>
            <span className="min-w-0 truncate text-sm font-medium">
              {step}
              {index < current && `: ${picked}`}
            </span>
          </button>
        </li>
      ))}
    </ol>
  );
}

function Tile({
  choice,
  checked,
  added,
  pick,
}: {
  choice: Choice;
  checked: boolean;
  added: boolean;
  pick: () => void;
}) {
  const t = useTranslation();
  const mark = choiceProvider(choice, {});
  return (
    <label className="relative flex min-h-11 cursor-pointer items-center gap-3 rounded-lg bg-surface px-3 py-2 ring-1 ring-foreground/5 hover:bg-foreground/[0.04] has-checked:bg-accent/8 has-checked:ring-2 has-checked:ring-accent has-checked:ring-inset has-focus-visible:ring-2 has-focus-visible:ring-accent has-focus-visible:ring-inset dark:has-checked:bg-accent/15">
      <input type="radio" name="provider" className="sr-only" checked={checked} onChange={pick} />
      {choice.kind === "key" ? (
        <Icon name="key-round" className="size-4" />
      ) : (
        <ProviderMark provider={mark!} className="size-4 flex-none text-[10px]" />
      )}
      <span className="min-w-0 flex-1 truncate text-sm font-medium">{choiceName(choice, t)}</span>
      {added && <span className="text-xs text-secondary">{t("Added")}</span>}
      {checked && (
        <span
          aria-hidden
          className="grid size-5 shrink-0 place-items-center rounded-full bg-accent text-accent-foreground"
        >
          <Icon name="check" className="size-3.5" />
        </span>
      )}
    </label>
  );
}

/** The agents of the ACP Registry, and the way to one that is not in it. */
function MoreAgents({ view, choose }: { view: ProvidersView; choose: (choice: Choice) => void }) {
  const t = useTranslation();
  const [term, setTerm] = useState("");
  const listed = useQuery({
    queryKey: ["acp-registry"],
    queryFn: () => searchRegistry(""),
    retry: false,
    staleTime: 60_000,
  });
  const wanted = term.trim().toLowerCase();
  const rows = listed.data?.filter((entry) =>
    [entry.id, entry.name, entry.description].join(" ").toLowerCase().includes(wanted),
  );
  const added = new Set(view.providers.flatMap(({ command }) => (command[0] === "ade-acp-registry" ? command[1] : [])));
  return (
    <section aria-label={t("More agents")} className="grid grid-cols-1 gap-3">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <h3 className="text-sm font-medium">{t("More agents")}</h3>
          <p className="mt-0.5 text-xs text-secondary">
            {t("Agents from the ACP Registry, an open list of coding agents.")}
          </p>
        </div>
        <Button type="button" size="sm" variant="secondary" onClick={() => choose({ kind: "command" })}>
          {t("Set up manually")}
        </Button>
      </div>
      <Input
        role="searchbox"
        label={t("Search ACP Registry")}
        hideLabel
        placeholder={t("Search agents…")}
        value={term}
        spellCheck={false}
        onChange={(event) => setTerm(event.target.value)}
        onKeyDown={(event) => {
          if (event.key !== "Escape" || !term || composing(event.nativeEvent)) return;
          event.stopPropagation();
          setTerm("");
        }}
      />
      {listed.error && (
        <div role="alert" className="flex items-center justify-between gap-3 text-danger">
          {String(listed.error)}
          <Button type="button" size="sm" variant="secondary" onClick={() => void listed.refetch()}>
            {t("Try again")}
          </Button>
        </div>
      )}
      {listed.isPending && (
        <p role="status" className="grid min-h-28 place-items-center text-secondary">
          {t("Loading agents…")}
        </p>
      )}
      {rows?.length === 0 && (
        <div role="status" className="grid min-h-28 place-content-center rounded-2xl border border-dashed text-center">
          <p className="font-medium">{t("No compatible agents found")}</p>
          <p className="mt-1 text-xs text-secondary">{t("Try a broader search.")}</p>
        </div>
      )}
      <div>
        {rows?.map((release) => (
          <article key={release.id} className="flex min-w-0 items-center gap-3 py-2.5">
            <Icon name="bot" className="size-6 flex-none text-secondary" />
            <div className="min-w-0 flex-1">
              <h4 className="truncate text-sm font-medium">{release.name}</h4>
              <p className="mt-0.5 truncate text-xs text-secondary">{release.description}</p>
            </div>
            {added.has(release.id) ? (
              <span className="px-2 text-xs text-secondary">{t("Added")}</span>
            ) : (
              <Button
                type="button"
                size="sm"
                variant="secondary"
                aria-label={t("Choose {name}", { name: release.name })}
                onClick={() => choose({ kind: "agent", release })}
              >
                {t("Choose")}
              </Button>
            )}
          </article>
        ))}
      </div>
    </section>
  );
}

function AgentHead({ release }: { release: Release }) {
  const t = useTranslation();
  return (
    <div className="grid gap-2">
      <div className="flex items-center justify-between gap-3">
        <div className="min-w-0">
          <p className="truncate text-sm font-medium">{release.name}</p>
          <p className="mt-0.5 text-xs text-secondary">{t("Version {version}", { version: release.version })}</p>
        </div>
        {release.repository && (
          <Button
            type="button"
            size="sm"
            variant="secondary"
            onClick={() =>
              void openLink("", release.repository).catch((cause) => notify({ type: "error", title: String(cause) }))
            }
          >
            {t("Source")}
            <Icon name="external-link" className="size-3.5" />
          </Button>
        )}
      </div>
      <p className="text-xs break-words text-secondary">
        {t("Third-party code runs with your account permissions. Review the source and license before installing.")}{" "}
        {release.license || t("License not listed")}
        {". "}
        {release.verified
          ? t("The download is checked against its SHA-256.")
          : t("There is no verified download for this system.")}
      </p>
    </div>
  );
}

/** Signs a subscription in. The CLI saves the account at the end, so leaving before that adds nothing. */
function SignIn({
  provider,
  name,
  again,
  onKey,
  onSignedIn,
  onBack,
  close,
}: {
  provider: string;
  name: string;
  again: boolean;
  /** Absent where the provider takes no API key. */
  onKey?: () => void;
  onSignedIn: () => void;
  onBack?: () => void;
  close: () => void;
}) {
  const t = useTranslation();
  const pastes = provider === "anthropic";
  const [phase, setPhase] = useState<"idle" | "starting" | "waiting" | "verifying" | "done">("idle");
  const [page, setPage] = useState<AccountLoginPage>();
  const [code, setCode] = useState("");
  const [error, fail] = useState("");
  const [copied, setCopied] = useState(false);
  /** The sign-in on its way; unset once it ended or the dialog closed. */
  const flow = useRef<string>(undefined);
  const active = phase === "starting" || phase === "waiting" || phase === "verifying";

  const cancel = () => {
    if (flow.current) void invoke("account_login_cancel", { id: flow.current });
    flow.current = undefined;
    setPhase("idle");
    setPage(undefined);
    setCode("");
  };
  useEffect(
    () => () => {
      if (flow.current) void invoke("account_login_cancel", { id: flow.current });
      flow.current = undefined;
    },
    [],
  );
  const run = async (id: string, work: () => Promise<unknown>) => {
    fail("");
    try {
      await work();
    } catch (cause) {
      if (flow.current !== id) return;
      cancel();
      fail(String(cause));
    }
  };
  const finish = async (id: string, pasted: string | null) => {
    await invoke("account_login_finish", { id, code: pasted });
    flow.current = undefined;
    setPage(undefined);
    setPhase("done");
    onSignedIn();
  };
  const start = () => {
    const id = crypto.randomUUID();
    flow.current = id;
    setPhase("starting");
    void run(id, async () => {
      const next = await invoke<AccountLoginPage>("account_login_start", { id, provider, name, replace: again });
      // Closed meanwhile: that cancel can have come before there was a sign-in to end.
      if (flow.current !== id) return invoke("account_login_cancel", { id });
      setCopied(false);
      setPage(next);
      setPhase("waiting");
      if (!pastes) await finish(id, null);
    });
  };
  const status = {
    idle: onKey ? t("Sign in, or use an API key.") : t("Not signed in"),
    starting: t("Starting sign-in…"),
    waiting: t("Waiting for you to finish in your browser…"),
    verifying: t("Checking your account…"),
    done: t("Signed in as {name}", { name }),
  };

  return (
    <>
      <Panel>
        <div className="min-h-60">
          <SettingsRow
            title={t("Account")}
            description={
              <span role="status" className="flex items-start gap-1.5">
                {active && (
                  <Icon
                    name="loader-circle"
                    className="mt-0.5 size-3.5 shrink-0 animate-spin motion-reduce:animate-none"
                  />
                )}
                {status[phase]}
              </span>
            }
            status={
              error && (
                <span role="alert" className="text-danger">
                  {error}
                </span>
              )
            }
            control={
              active ? (
                <>
                  {page && (
                    <>
                      <Button
                        type="button"
                        size="sm"
                        autoFocus
                        onClick={() =>
                          void invoke("account_login_open", { id: flow.current }).catch(() =>
                            fail(t("Could not open the sign-in page. Copy the link and open it in your browser.")),
                          )
                        }
                      >
                        {t("Open sign-in page")}
                        <Icon name="external-link" className="size-3.5" />
                      </Button>
                      <button
                        type="button"
                        aria-label={copied ? t("Copied") : t("Copy sign-in link")}
                        title={t("Copy sign-in link")}
                        className="grid size-7 shrink-0 place-items-center rounded-md text-secondary hover:bg-foreground/[0.06] hover:text-foreground"
                        onClick={() =>
                          void navigator.clipboard.writeText(page.url).then(
                            () => setCopied(true),
                            () => fail(t("Could not copy the sign-in link.")),
                          )
                        }
                      >
                        <Icon name={copied ? "check" : "copy"} className="size-4" />
                      </button>
                    </>
                  )}
                  <Button type="button" size="sm" variant="ghost" aria-label={t("Cancel sign-in")} onClick={cancel}>
                    {t("Cancel")}
                  </Button>
                </>
              ) : phase === "idle" ? (
                <>
                  {onKey && (
                    <Button type="button" size="sm" variant="secondary" onClick={onKey}>
                      {t("Use API key")}
                    </Button>
                  )}
                  <Button type="button" size="sm" autoFocus onClick={start}>
                    {error ? t("Retry sign-in") : t("Sign in")}
                  </Button>
                </>
              ) : undefined
            }
          >
            {phase === "waiting" && page?.code && (
              <p className="py-2 text-sm text-secondary">
                {t("Enter this code in your browser:")}{" "}
                <code className="font-mono text-foreground select-all">{page.code}</code>
              </p>
            )}
            {page && pastes && (
              <form
                className="grid gap-2 py-2"
                autoComplete="off"
                onSubmit={(event) => {
                  event.preventDefault();
                  const id = flow.current;
                  if (!id || phase !== "waiting" || !code.includes("#")) return;
                  setPhase("verifying");
                  void run(id, () => finish(id, code.trim()));
                }}
              >
                <Input
                  label={t("Paste the code")}
                  type="password"
                  autoComplete="off"
                  value={code}
                  spellCheck={false}
                  disabled={phase === "verifying"}
                  onChange={(event) => setCode(event.target.value)}
                />
                {/* Claude's page shows code#state; half of it would end the sign-in. */}
                <Button
                  type="submit"
                  size="sm"
                  variant="secondary"
                  className="w-fit"
                  loading={phase === "verifying"}
                  disabled={!code.includes("#")}
                >
                  {t("Continue")}
                </Button>
              </form>
            )}
          </SettingsRow>
        </div>
      </Panel>
      <Footer>
        {phase === "done" ? (
          <Button type="button" size="sm" autoFocus onClick={close}>
            {t("Done")}
          </Button>
        ) : (
          <Button type="button" size="sm" variant="ghost" disabled={active} onClick={onBack ?? close}>
            {onBack ? t("Back") : t("Cancel")}
          </Button>
        )}
      </Footer>
    </>
  );
}
