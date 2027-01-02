// The parts of the Account row every sign-in is drawn with: the add dialog, Antigravity, the other agents and the ACP ones.
// Adapted from T3 Code, apps/web/src/components/settings/ProviderAuthenticationSection.tsx at
// d2e6487045597eac7601be7837503b8e280b368d. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuGroup, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { cn } from "cn";
import { Children, Fragment, useState, type ReactNode } from "react";
import type { SignInMethod } from "./agent-accounts-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { CredentialField } from "./onboarding-ipc";
import { SettingsRow } from "./settings-layout";

export function AccountRow({
  busy = false,
  status,
  error,
  control,
  children,
}: {
  /** The app or the browser works; a step that waits for the user shows no spinner. */
  busy?: boolean;
  status: ReactNode;
  error?: string;
  control?: ReactNode;
  children?: ReactNode;
}) {
  const t = useTranslation();
  return (
    <SettingsRow
      title={t("Account")}
      description={
        <span role="status" className="flex items-start gap-1.5">
          {busy && (
            <Icon name="loader-circle" className="mt-0.5 size-3.5 shrink-0 animate-spin motion-reduce:animate-none" />
          )}
          <span className="min-w-0">{status}</span>
        </span>
      }
      status={
        error && (
          <span role="alert" className="break-words text-danger">
            {error}
          </span>
        )
      }
      control={control}
    >
      {/* A list of nothing but `false` would still draw the space below the row. */}
      {Children.toArray(children).length > 0 && children}
    </SettingsRow>
  );
}

function MethodItems({
  label,
  methods,
  pick,
}: {
  label: string;
  methods: readonly SignInMethod[];
  pick: (id: string) => void;
}) {
  const t = useTranslation();
  return (
    <MenuGroup>
      <MenuLabel>{label}</MenuLabel>
      {methods.map((method) => (
        <MenuItem key={method.id} className="h-auto py-1.5" onClick={() => pick(method.id)}>
          <span className="min-w-0">
            {t(method.name)}
            {method.description && (
              <span className="block text-xs text-pretty text-secondary">{t(method.description)}</span>
            )}
          </span>
        </MenuItem>
      ))}
    </MenuGroup>
  );
}

/** Starts a sign-in, asking how first when there are several ways. */
export function StartSignIn({
  label,
  methods = [],
  disabled = false,
  focus = false,
  onStart,
}: {
  label: string;
  methods?: readonly SignInMethod[];
  disabled?: boolean;
  focus?: boolean;
  onStart: (method?: string) => void;
}) {
  const t = useTranslation();
  if (methods.length < 2)
    return (
      <Button type="button" size="sm" autoFocus={focus} disabled={disabled} onClick={() => onStart(methods[0]?.id)}>
        {label}
      </Button>
    );
  return (
    <Menu>
      <MenuTrigger autoFocus={focus} disabled={disabled} className={buttonClass({ size: "sm" })}>
        {label}
        <Icon name="chevron-down" className="size-3.5" />
      </MenuTrigger>
      <MenuContent align="end" className="max-w-72">
        <MethodItems label={t("Sign in with")} methods={methods} pick={onStart} />
      </MenuContent>
    </Menu>
  );
}

/** Switches or signs out of the account that is signed in. */
export function ManageAccount({
  methods = [],
  disabled = false,
  onSwitch,
  onKey,
  onSignOut,
}: {
  methods?: readonly SignInMethod[];
  disabled?: boolean;
  onSwitch?: (method?: string) => void;
  onKey?: () => void;
  onSignOut?: () => void;
}) {
  const t = useTranslation();
  return (
    <Menu>
      <MenuTrigger
        disabled={disabled}
        aria-label={t("Manage account")}
        className={buttonClass({ variant: "secondary", size: "sm" })}
      >
        {t("Manage")}
        <Icon name="chevron-down" className="size-3.5" />
      </MenuTrigger>
      <MenuContent align="end" className="max-w-72">
        {onSwitch &&
          (methods.length > 1 ? (
            <MethodItems label={t("Switch account")} methods={methods} pick={onSwitch} />
          ) : (
            <MenuItem onClick={() => onSwitch()}>{t("Switch account")}</MenuItem>
          ))}
        {onKey && <MenuItem onClick={onKey}>{t("Use API key")}</MenuItem>}
        {onSignOut && (
          <>
            {onSwitch && <MenuSeparator />}
            <MenuItem variant="danger" onClick={onSignOut}>
              {t("Sign out")}
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

/** What a running sign-in can do: open its page, copy the link for another browser, or stop. */
export function RunningSignIn({
  url,
  open,
  cancel,
  fail,
}: {
  /** Absent until there is a page, and while the user fills in a form instead. */
  url?: string;
  open: () => Promise<unknown>;
  cancel: () => void;
  fail: (error: string) => void;
}) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <>
      {url && (
        <>
          <Button
            type="button"
            size="sm"
            autoFocus
            onClick={() =>
              void open().then(
                () => fail(""),
                () => fail(t("Could not open the sign-in page. Copy the link and open it in your browser.")),
              )
            }
          >
            {t("Open sign-in page")}
            <Icon name="external-link" className="size-3.5" />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={copied ? t("Copied") : t("Copy sign-in link")}
            title={t("Copy sign-in link")}
            onClick={() =>
              void navigator.clipboard.writeText(url).then(
                () => setCopied(true),
                () => fail(t("Could not copy the sign-in link.")),
              )
            }
          >
            <Icon name={copied ? "check" : "copy"} className="size-4" />
          </Button>
        </>
      )}
      <Button type="button" size="sm" variant="ghost" aria-label={t("Cancel sign-in")} onClick={cancel}>
        {t("Cancel")}
      </Button>
    </>
  );
}

/** `text` with `node` in its only place. */
function place(text: string, node: ReactNode) {
  return text.split(/\{\w+\}/).map((part, index) => (
    <Fragment key={index}>
      {index > 0 && node}
      {part}
    </Fragment>
  ));
}

export function DeviceCode({ code }: { code: string }) {
  const t = useTranslation();
  return (
    <p className="py-2 text-sm text-secondary">
      {place(
        t("Enter code {code} in your browser."),
        <code className="font-mono text-foreground select-all">{code}</code>,
      )}
    </p>
  );
}

/** Whether a sign-in may be kept in a plain file, where the computer has no keychain. */
export function PlainFileChoice({
  name,
  disabled,
  onChoose,
}: {
  name: string;
  disabled: boolean;
  onChoose: (allow: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <div className="grid gap-2 py-2 text-sm text-secondary">
      <p>
        {t(
          "{name} found no system keychain on this computer. It can save your sign-in in a file there without encryption. Anyone who can read your files could use it.",
          { name },
        )}
      </p>
      <div className="flex flex-wrap items-center gap-2">
        <Button type="button" size="sm" variant="secondary" disabled={disabled} onClick={() => onChoose(true)}>
          {t("Save without encryption")}
        </Button>
        <Button type="button" size="sm" variant="ghost" disabled={disabled} onClick={() => onChoose(false)}>
          {t("Don't save")}
        </Button>
      </div>
    </div>
  );
}

/** Who is signed in. The address stays blurred until it is clicked, for a shared screen. */
export function SignedInAs({ email }: { email: string }) {
  const t = useTranslation();
  const [shown, show] = useState(false);
  return place(
    t("Signed in as {name}"),
    <button
      type="button"
      aria-label={t("Toggle account email visibility")}
      title={shown ? t("Click to hide email") : t("Click to reveal email")}
      className={cn("rounded-sm font-mono text-xs hover:text-foreground", !shown && "blur-xs select-none")}
      onClick={() => show(!shown)}
    >
      {email}
    </button>,
  );
}

/** What a sign-in asks for: a code or an address to paste, or credentials. */
export function SignInForm({
  fields,
  action,
  primary = false,
  loading = false,
  takes,
  onSend,
}: {
  fields: readonly CredentialField[];
  action: string;
  primary?: boolean;
  loading?: boolean;
  /** Whether a typed value can be right; half of a code would end the sign-in. */
  takes?: (value: string) => boolean;
  onSend: (values: { name: string; value: string }[]) => void;
}) {
  const [typed, type] = useState<Record<string, string>>({});
  const values = fields.map(({ name }) => ({ name, value: typed[name]?.trim() ?? "" }));
  const ready = values.every(({ value }) => (takes ? takes(value) : value !== ""));
  return (
    <form
      className="grid gap-2 py-2"
      autoComplete="off"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready && !loading) onSend(values);
      }}
    >
      {fields.map(({ name, label, secret }) => (
        <Input
          key={name}
          label={label}
          type={secret ? "password" : "text"}
          autoComplete="off"
          spellCheck={false}
          maxLength={16_384}
          value={typed[name] ?? ""}
          disabled={loading}
          onChange={(event) => type({ ...typed, [name]: event.target.value })}
        />
      ))}
      <Button
        type="submit"
        size="sm"
        variant={primary ? "primary" : "secondary"}
        className="w-fit"
        loading={loading}
        disabled={!ready}
      >
        {action}
      </Button>
    </form>
  );
}
