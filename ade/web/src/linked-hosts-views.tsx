// The parts of Settings → Environments that are about links, each drawn from what it is given: the switch, the
// computers this one links to with their routes, names and pull request sharing, the computers linked to it, the
// invitations that wait, the forms that link and invite, "Link several…", load balancing and an agent's request to
// link a computer. `linked-hosts-settings.tsx` holds their state and calls the app. What another
// computer sent (its name, its routes' answers) is drawn as text, never as markup.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useId, useState } from "react";
import { ChoiceSelect } from "./choice-select";
import { since, until } from "./client-access-model";
import { pairingLink } from "./desktop-prompt-link";
import { DialogFooter } from "./dialog-footer";
import { DetailsButton, EnvironmentRow, RowMenu, StatusDot } from "./environment-row";
import { useTranslation } from "./internationalization";
import type {
  Access,
  AccessOption,
  BatchReport,
  InboundView,
  InvitationTicket,
  InvitationView,
  LinkView,
  LinkedHostsView,
  Placement,
  Pr,
  RequestView,
} from "./linked-hosts-ipc";
import {
  ACCESS_NOTE,
  PR_NOTE,
  PR_OPTIONS,
  WEIGHTS,
  accessOptions,
  accessTitle,
  addressProblem,
  ended,
  foldWeight,
  inboundStatus,
  invitationLeft,
  linkStatus,
  looksLikeCode,
  outcomeText,
  outcomeTone,
  prSharing,
  prSummary,
  requestOutcome,
  requestTitle,
  weightSummary,
  weightTitle,
} from "./linked-hosts-model";
import { PanelText } from "./panel-text";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { WorkRow } from "./work-row";

function Problem({ text }: { text: string }) {
  return text ? (
    <p role="alert" className="text-sm break-words text-danger">
      {text}
    </p>
  ) : null;
}

/** The switch, what it does, and why it cannot be turned on when the policy keeps it off. */
export function LinkedSwitch({
  view,
  busy,
  onToggle,
}: {
  view: LinkedHostsView;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <SettingsRow
      title={t("Linked environments")}
      description={t(
        "Lets agents here launch, message and wait on threads on other computers running Agent, each within the access you give the link. Off, this computer reaches no linked computer and answers none; the links stay.",
      )}
      status={
        view.locked ? (
          <PanelText text={view.locked} session="" />
        ) : (
          view.enabled &&
          !view.sharing.on &&
          t(
            "Client access is off here, so no other computer can link to this one. This computer can still link to others.",
          )
        )
      }
      control={
        <Switch
          aria-label={t("Linked environments")}
          checked={view.enabled}
          disabled={busy || !!view.locked}
          onCheckedChange={(enabled) => onToggle(enabled)}
        />
      }
    />
  );
}

/** The access picker: each access with what it allows, and what every access keeps from an agent. Native radio
 * buttons, so the arrow keys move between them. */
export function AccessPicker({
  legend,
  options,
  value,
  busy,
  onChange,
}: {
  legend: string;
  options: readonly AccessOption[];
  value: Access;
  busy: boolean;
  onChange: (access: Access) => void;
}) {
  const t = useTranslation();
  const group = useId();
  return (
    <fieldset className="grid gap-2" disabled={busy}>
      <legend className="mb-2 text-sm font-medium">{legend}</legend>
      <div className="flex flex-col gap-1">
        {accessOptions(options).map((option) => (
          <label
            key={option.access}
            className={`flex cursor-pointer items-start gap-2 rounded-panel border px-3 py-2 press ${value === option.access ? "border-accent-ink bg-accent-subtle" : "border-border hover:bg-hover"}`}
          >
            <input
              type="radio"
              name={group}
              value={option.access}
              checked={value === option.access}
              className="mt-0.5 size-4 shrink-0 appearance-none rounded-full border border-foreground/55 bg-background transition-[border-width,border-color] checked:border-[5px] checked:border-control-on checked:bg-control-glyph"
              onChange={() => onChange(option.access)}
            />
            <span className="flex min-w-0 flex-col">
              <span className="text-sm font-medium">{t(option.title)}</span>
              <span className="text-xs text-secondary">{t(option.description)}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="text-xs text-secondary">{t(ACCESS_NOTE)}</p>
    </fieldset>
  );
}

/** Pull request sharing, as a select: Off, Read PRs, Read and act. */
export function PrSelect({
  label,
  value,
  busy,
  onChange,
}: {
  label: string;
  value: Pr;
  busy: boolean;
  onChange: (pr: Pr) => void;
}) {
  const t = useTranslation();
  return (
    <ChoiceSelect
      label={label}
      value={value}
      disabled={busy}
      options={PR_OPTIONS.map((option) => ({ value: option.value, label: t(option.label) }))}
      onChange={onChange}
    />
  );
}

/** A computer this one links to: its name and icon, how it stands, its routes, pull request sharing and what can be
 * done with it. */
export function LinkRow({
  link,
  view,
  busy,
  route,
  routeError,
  startsOpen = false,
  onRouteText,
  onAddRoute,
  onRemoveRoute,
  onMoveRoute,
  onPr,
  onDescribe,
  onSessions,
  onRelink,
  onForget,
}: {
  link: LinkView;
  view: LinkedHostsView;
  busy: boolean;
  /** The address being typed for a new route. */
  route: string;
  routeError: string;
  /** The details show at once: under the map. */
  startsOpen?: boolean;
  onRouteText: (text: string) => void;
  onAddRoute: () => void;
  onRemoveRoute: (origin: string) => void;
  onMoveRoute: (origin: string, by: -1 | 1) => void;
  onPr: (pr: Pr) => void;
  onDescribe: () => void;
  onSessions: () => void;
  onRelink: () => void;
  onForget: () => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(startsOpen);
  const status = linkStatus(link, t);
  const gone = ended(link);
  // A change of this computer's own settings waits only for a managed policy; what reaches the computer needs linked
  // environments on. Forgetting needs neither: a link can always be ended.
  const locked = busy || !!view.locked;
  const off = busy || !view.enabled;
  const hint = route.trim() ? addressProblem(route) : "";
  const sharing = prSharing(link, t);
  const history = [
    t("Linked {when}", { when: since(link.created, view.now, t) }),
    link.reached && t("Last reached {when}", { when: since(link.reached, view.now, t) }),
    link.started && t("Threads started there: {count}", { count: link.started }),
    link.busy && t("{count} working", { count: link.busy }),
    !gone && t("ends {when} unless used", { when: until(link.expires, view.now, t) }),
  ].filter(Boolean);
  return (
    <EnvironmentRow
      icon={link.icon}
      fallback="desktop"
      label={link.label}
      tone={status.tone}
      subtitle={
        <>
          <span className="flex items-center gap-1">
            <span className="truncate">
              {[t(accessTitle(link.access)), status.label, link.often_offline && t("Often offline")]
                .filter(Boolean)
                .join(" · ")}
            </span>
            {" · "}
            <DetailsButton
              open={open}
              label={t("Details")}
              name={t("Details of {name}", { name: link.label })}
              onToggle={() => setOpen(!open)}
            />
          </span>
          {!open && <span className="block truncate">{link.routes.map((each) => each.origin).join(", ")}</span>}
        </>
      }
      detail={
        open && (
          <div className="grid gap-3 pt-2 text-xs">
            <div className="grid gap-1 text-muted">
              {status.text !== status.label && (
                <p className={status.tone === "danger" ? "text-danger" : ""}>{status.text}</p>
              )}
              {link.own_label && link.own_label !== link.label && (
                <p>{t("It calls itself {name}.", { name: link.own_label })}</p>
              )}
              <p>{history.join(" · ")}</p>
            </div>
            <div className="grid gap-1">
              <h4 className="font-medium">{t("Routes")}</h4>
              <ol aria-label={t("Routes to {name}", { name: link.label })} className="grid gap-1">
                {link.routes.map((each, at) => (
                  <li key={each.origin} className="flex items-center gap-2">
                    <code className="min-w-0 break-all select-all">{each.origin}</code>
                    {each.in_use && (
                      <span className="flex items-center gap-1.5 text-muted">
                        <StatusDot tone="success" />
                        {t("In use")}
                      </span>
                    )}
                    {each.refused && (
                      <span
                        className="flex items-center gap-1.5 text-danger"
                        title={t("That computer refused the link's key at this address.")}
                      >
                        <StatusDot tone="danger" />
                        {t("Refused")}
                      </span>
                    )}
                    {link.routes.length > 1 && (
                      <span className="ml-auto">
                        <RowMenu
                          label={t("Manage {name}", { name: each.origin })}
                          actions={[
                            {
                              label: t("Move up"),
                              run: () => onMoveRoute(each.origin, -1),
                              disabled: locked || at === 0,
                            },
                            {
                              label: t("Move down"),
                              run: () => onMoveRoute(each.origin, 1),
                              disabled: locked || at === link.routes.length - 1,
                            },
                            {
                              label: t("Remove"),
                              run: () => onRemoveRoute(each.origin),
                              disabled: locked,
                              danger: true,
                            },
                          ]}
                        />
                      </span>
                    )}
                  </li>
                ))}
              </ol>
              {!gone && (
                <form
                  className="flex flex-wrap items-start gap-2 pt-1"
                  onSubmit={(event) => {
                    event.preventDefault();
                    if (route.trim() && !hint) onAddRoute();
                  }}
                >
                  <Input
                    label={t("Another address of {name}", { name: link.label })}
                    hideLabel
                    className="min-w-56 flex-1"
                    placeholder="https://its-other-name.example.ts.net"
                    value={route}
                    disabled={off}
                    error={routeError || (hint && t(hint)) || undefined}
                    onChange={(event) => onRouteText(event.target.value)}
                  />
                  <Button type="submit" size="sm" variant="secondary" disabled={off || !route.trim() || !!hint}>
                    {t("Add route")}
                  </Button>
                </form>
              )}
              <p className="text-muted">
                {t(
                  "Each look tries every route at once and uses the first that answers as {name}. A route that does not answer is passed over.",
                  { name: link.label },
                )}
              </p>
            </div>
            {!gone && (
              <PrRow
                name={link.label}
                value={link.pr}
                busy={locked}
                note={sharing.text}
                warning={sharing.tone === "warning"}
                onChange={onPr}
              />
            )}
          </div>
        )
      }
    >
      {gone && (
        <Button size="sm" variant="secondary" disabled={off} onClick={onRelink}>
          {t("Link again")}
        </Button>
      )}
      <RowMenu
        label={t("Manage {name}", { name: link.label })}
        actions={[
          !gone && { label: t("Threads"), run: onSessions, disabled: off },
          { label: t("Rename"), run: onDescribe, disabled: locked },
          { label: t("Forget"), run: onForget, disabled: busy, danger: true },
        ]}
      />
    </EnvironmentRow>
  );
}

/** Pull request sharing with one computer. */
function PrRow({
  name,
  value,
  busy,
  note,
  warning = false,
  onChange,
}: {
  name: string;
  value: Pr;
  busy: boolean;
  note?: string;
  warning?: boolean;
  onChange: (pr: Pr) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-2">
      <span className="font-medium">{t("Pull requests")}</span>
      <PrSelect label={t("Pull request sharing with {name}", { name })} value={value} busy={busy} onChange={onChange} />
      {note && <span className={warning ? "text-warning" : "text-muted"}>{note}</span>}
    </div>
  );
}

/** A computer linked to this one: what it may do here, when it was used, its pull request sharing, and Revoke. */
export function InboundRow({
  inbound,
  view,
  busy,
  startsOpen = false,
  onPr,
  onWithdraw,
  onRevoke,
}: {
  inbound: InboundView;
  view: LinkedHostsView;
  busy: boolean;
  startsOpen?: boolean;
  onPr: (pr: Pr) => void;
  onWithdraw: () => void;
  onRevoke: () => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(startsOpen);
  const locked = busy || !!view.locked;
  return (
    <EnvironmentRow
      icon=""
      fallback="laptop"
      label={inbound.label}
      subtitle={
        <span className="flex items-center gap-1">
          <span className="truncate">
            {t("Links to this computer")} · {inboundStatus(inbound, view.now, t)}
          </span>
          {" · "}
          <DetailsButton
            open={open}
            label={t("Details")}
            name={t("Details of {name}", { name: inbound.label })}
            onToggle={() => setOpen(!open)}
          />
        </span>
      }
      detail={
        open && (
          <div className="grid gap-2 pt-2 text-xs">
            <PrRow name={inbound.label} value={inbound.pr} busy={locked} onChange={onPr} />
            {inbound.settings && <p className="text-muted">{t("May change this computer's settings")}</p>}
          </div>
        )
      }
    >
      <RowMenu
        label={t("Manage {name}", { name: inbound.label })}
        actions={[
          // It is allowed again only with a new pairing code.
          inbound.settings && {
            label: t("Stop it from changing settings"),
            run: onWithdraw,
            disabled: locked,
          },
          { label: t("Revoke"), run: onRevoke, disabled: busy, danger: true },
        ]}
      />
    </EnvironmentRow>
  );
}

/** An invitation that waits for its computer. Its code is not here: it was shown once, as it was made. */
export function InvitationRow({
  invitation,
  view,
  busy,
  onCancel,
}: {
  invitation: InvitationView;
  view: LinkedHostsView;
  busy: boolean;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const name = invitation.label || t("Pairing code");
  return (
    <EnvironmentRow
      icon=""
      fallback="laptop"
      label={name}
      tone="info"
      subtitle={[t("Waiting"), t(accessTitle(invitation.access)), invitationLeft(invitation, view.now, t)].join(" · ")}
    >
      <Button size="sm" variant="ghost" disabled={busy} aria-label={t("Cancel {name}", { name })} onClick={onCancel}>
        {t("Cancel")}
      </Button>
    </EnvironmentRow>
  );
}

/** What linking a computer asks: its address, a pairing code made on it, what agents here may do there, pull
 * request sharing, and whether to link it back. */
export type LinkDraft = {
  address: string;
  code: string;
  access: Access;
  pr: Pr;
  back: boolean;
  backAccess: Access;
  /** The computer's name, when it is known before it answers: an agent's request, or a link made again. */
  name: string;
};

export function LinkForm({
  view,
  draft,
  busy,
  error,
  onDraft,
  onSubmit,
  onCancel,
}: {
  view: LinkedHostsView;
  draft: LinkDraft;
  busy: boolean;
  error: string;
  onDraft: (draft: LinkDraft) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const target = draft.name.trim() || t("that computer");
  const source = view.name || t("this computer");
  const addressHint = addressProblem(draft.address);
  const codeHint = draft.code.trim() && !looksLikeCode(draft.code) ? t("A pairing code is 12 letters and digits.") : "";
  const again = view.links.some((link) => !!draft.name && link.label === draft.name && !ended(link));
  const ready = !!draft.address.trim() && !!draft.code.trim() && !addressHint;
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (ready) onSubmit();
      }}
    >
      <Input
        label={t("Address")}
        autoFocus={!draft.address}
        placeholder="https://build-box.example.ts.net"
        description={t(
          "Where that computer's client access answers: its Tailscale HTTPS name, or another address you route to it.",
        )}
        spellCheck={false}
        autoComplete="off"
        value={draft.address}
        disabled={busy}
        error={(addressHint && t(addressHint)) || undefined}
        onChange={(event) => onDraft({ ...draft, address: event.target.value })}
      />
      <Input
        label={t("Pairing code")}
        autoFocus={!!draft.address}
        placeholder={t("Paste the code")}
        description={t(
          "Make one on {name}: Settings → Environments → Linked environments → Invite. It works once, for five minutes.",
          { name: target },
        )}
        spellCheck={false}
        autoComplete="off"
        value={draft.code}
        disabled={busy}
        error={codeHint || undefined}
        onChange={(event) => onDraft({ ...draft, code: event.target.value })}
      />
      {again && (
        <p className="text-sm text-secondary">
          {t("Already linked. Linking again renews it with the access you pick.")}
        </p>
      )}
      <AccessPicker
        legend={t("What agents here may do there")}
        options={view.accesses}
        value={draft.access}
        busy={busy}
        onChange={(access) => onDraft({ ...draft, access })}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect
          label={t("Pull request sharing")}
          value={draft.pr}
          busy={busy}
          onChange={(pr) => onDraft({ ...draft, pr })}
        />
      </label>
      <div className="grid gap-2">
        <Checkbox
          label={t("Also link {target} back to {source}", { target, source })}
          description={t(
            "Agents on {target} can then work on {source} too. It needs client access on here, and more than read only for this link.",
            { target, source },
          )}
          checked={draft.back}
          disabled={busy || !view.sharing.on || draft.access === "read-only"}
          onCheckedChange={(back) => onDraft({ ...draft, back })}
        />
        {draft.back && (
          <AccessPicker
            legend={t("What agents on {name} may do here", { name: target })}
            options={view.accesses}
            value={draft.backAccess}
            busy={busy}
            onChange={(backAccess) => onDraft({ ...draft, backAccess })}
          />
        )}
      </div>
      <Problem text={error} />
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !ready}>
          {busy ? t("Linking…") : t("Link")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** What an invitation asks: who it is for, what agents there may do here, pull request sharing, and whether this
 * computer's settings may be changed from there. */
export type InviteDraft = { label: string; access: Access; pr: Pr; settings: boolean };

export function InviteForm({
  view,
  draft,
  busy,
  error,
  onDraft,
  onSubmit,
  onCancel,
}: {
  view: LinkedHostsView;
  draft: InviteDraft;
  busy: boolean;
  error: string;
  onDraft: (draft: InviteDraft) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <Input
        label={t("Computer (optional)")}
        placeholder={t("e.g. Laptop")}
        autoFocus
        maxLength={64}
        value={draft.label}
        disabled={busy}
        onChange={(event) => onDraft({ ...draft, label: event.target.value })}
      />
      <AccessPicker
        legend={t("What agents there may do here, at most")}
        options={view.accesses}
        value={draft.access}
        busy={busy}
        onChange={(access) => onDraft({ ...draft, access })}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect
          label={t("Pull request sharing")}
          value={draft.pr}
          busy={busy}
          onChange={(pr) => onDraft({ ...draft, pr })}
        />
      </label>
      <Checkbox
        label={t("May change this computer's settings")}
        description={t(
          "From its own Settings, no further than the access above. Only full access may see or change scripts, and change environment variables and MCP servers. What looks like a secret is masked, but keep secrets out of scripts.",
        )}
        checked={draft.settings}
        disabled={busy}
        onCheckedChange={(settings) => onDraft({ ...draft, settings })}
      />
      <p className="text-sm text-secondary">
        {t(
          "The code links one computer, once, within five minutes. The link appears under Clients in Sharing & access, where you can revoke it too.",
        )}
      </p>
      <Problem text={error} />
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? t("Creating…") : t("Create code")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** An invitation's code as it was made: shown here once, for the owner to type on the other computer. */
export function InvitationCode({
  ticket,
  view,
  copied,
  onCopy,
  onDone,
}: {
  ticket: InvitationTicket;
  view: LinkedHostsView;
  /** What was copied last; empty for nothing. */
  copied: string;
  onCopy: (text: string) => void;
  onDone: () => void;
}) {
  const t = useTranslation();
  const waiting = view.invitations.some((invitation) => invitation.id === ticket.id) && view.now < ticket.expires;
  const done = (
    <DialogFooter>
      <Button variant="primary" onClick={onDone}>
        {t("Done")}
      </Button>
    </DialogFooter>
  );
  if (!waiting) {
    return (
      <div className="grid gap-4">
        <p role="status" className="text-sm">
          {view.now < ticket.expires
            ? t("A computer used this code and is linked. The code no longer works.")
            : t("This code has expired. Create a new one.")}
        </p>
        {done}
      </div>
    );
  }
  return (
    <div className="grid gap-4">
      <p className="text-sm text-secondary">
        {t(
          "On the other computer, open Settings → Environments → Linked environments → Link, and enter this computer's address and the code. It links one computer, once, and expires {when}. Anyone who has it within that time can link: share it only with your own computer.",
          { when: until(ticket.expires, view.now, t) },
        )}
      </p>
      <div className="grid gap-1">
        <span className="text-sm font-medium">{t("Pairing code")}</span>
        <code className="text-lg tracking-widest select-all">{ticket.code}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy(ticket.code)}>
            {copied === ticket.code ? t("Copied") : t("Copy code")}
          </Button>
        </div>
      </div>
      <div className="grid gap-1">
        <span className="text-sm font-medium">{t("This computer's addresses")}</span>
        {ticket.addresses.length ? (
          <ul className="grid gap-1">
            {ticket.addresses.map((address) => {
              const link = pairingLink(address, ticket.code);
              return (
                <li key={address} className="flex flex-wrap items-center gap-2">
                  <code className="text-xs break-all select-all">{address}</code>
                  <Button
                    size="sm"
                    variant="ghost"
                    title={t("Open it on the other computer: its Agent links to this one.")}
                    onClick={() => onCopy(link)}
                  >
                    {copied === link ? t("Copied") : t("Copy pairing link")}
                  </Button>
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="text-sm text-secondary">
            {t(
              "No address: add one on Sharing & access, such as this computer's Tailscale HTTPS name, so another computer can reach it.",
            )}
          </p>
        )}
      </div>
      <p className="text-xs text-secondary">
        {[
          t("At most {access}", { access: t(accessTitle(ticket.access)) }),
          `${t("Pull requests")}: ${t(PR_OPTIONS.find((option) => option.value === ticket.pr)?.label ?? "Off")}`,
          ticket.settings ? t("May change this computer's settings") : t("May not change this computer's settings"),
        ].join(" · ")}
      </p>
      {done}
    </div>
  );
}

/** "Link several…": one computer a line, its address and a pairing code made on it, and what each line did. */
export function LinkSeveralForm({
  view,
  text,
  access,
  pr,
  busy,
  error,
  report,
  onText,
  onAccess,
  onPr,
  onSubmit,
  onCancel,
}: {
  view: LinkedHostsView;
  text: string;
  access: Access;
  pr: Pr;
  busy: boolean;
  error: string;
  report: BatchReport | null;
  onText: (text: string) => void;
  onAccess: (access: Access) => void;
  onPr: (pr: Pr) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (text.trim()) onSubmit();
      }}
    >
      <Textarea
        label={t("Computers")}
        description={t(
          "One a line: its address, a space, then a pairing code made on it. A computer already linked stays as it is.",
        )}
        rows={5}
        spellCheck={false}
        autoComplete="off"
        placeholder={"https://build-box.example.ts.net ABCD-EFGH-JKMN\nhttps://gpu.example.ts.net PQRS-TUVW-XY23"}
        value={text}
        disabled={busy}
        onChange={(event) => onText(event.target.value)}
      />
      <AccessPicker
        legend={t("What agents here may do there")}
        options={view.accesses}
        value={access}
        busy={busy}
        onChange={onAccess}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect label={t("Pull request sharing")} value={pr} busy={busy} onChange={onPr} />
      </label>
      {report && (
        <div className="grid gap-2">
          <p role="status" className="text-sm">
            {report.summary}
          </p>
          <ul aria-label={t("What each line did")} className="grid gap-1">
            {report.reports.map((line) => (
              <li key={line.line} className="flex flex-wrap items-center gap-2 text-sm">
                <span className="text-xs text-secondary">{t("Line {line}", { line: line.line })}</span>
                <code className="min-w-0 flex-1 text-xs break-all">{line.origin || "—"}</code>
                <Badge tone={outcomeTone(line.outcome)} size="sm">
                  {t(outcomeText(line.outcome))}
                </Badge>
                {line.message && <span className="w-full text-xs text-secondary">{line.message}</span>}
              </li>
            ))}
          </ul>
        </div>
      )}
      <Problem text={error} />
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          {report ? t("Done") : t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !text.trim()}>
          {busy ? t("Linking…") : t("Link")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** Load balancing with linked computers: the switch, each computer's weight, and where the next session would start.
 * Its names differ from the environments' own "Load balancing" on the same page. */
export function Balancing({
  view,
  placement,
  busy,
  onToggle,
  onWeigh,
}: {
  view: LinkedHostsView;
  placement: Placement | null;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  onWeigh: (id: string, weight: number) => void;
}) {
  const t = useTranslation();
  const locked = busy || !!view.locked;
  const rows = [
    { id: "local", label: t("This computer"), weight: view.local_weight, busy: view.local_busy, note: "" },
    ...view.links
      .filter((link) => !ended(link))
      .map((link) => ({
        id: link.id,
        label: link.label,
        weight: link.weight,
        busy: link.busy,
        note:
          link.access === "read-only"
            ? t("Read only: a thread never starts there.")
            : link.often_offline
              ? t("Often offline: picked only when no other computer can take the thread.")
              : "",
      })),
  ];
  const skipped = placement?.considered.filter((each) => each.skipped) ?? [];
  return (
    <SettingsSection id="linked-load-balancing" title={t("Load balancing with linked computers")}>
      <SettingsGroup>
        <SettingsRow
          title={t("Load balancing with linked computers")}
          description={t(
            "New threads start on the computer with the least work for its weight: this one, or a linked computer whose link may start threads.",
          )}
          status={
            view.balancing &&
            (placement
              ? [
                  t("The next thread would start on {name}", {
                    name: rows.find((row) => row.id === placement.id)?.label ?? t("This computer"),
                  }),
                  placement.reason,
                ]
                  .filter(Boolean)
                  .join(": ")
              : weightSummary(view, t))
          }
          control={
            <Switch
              aria-label={t("Load balancing with linked computers")}
              checked={view.balancing}
              disabled={locked || !view.enabled}
              onCheckedChange={(enabled) => onToggle(enabled)}
            />
          }
        />
        {view.balancing &&
          rows.map((row) => {
            const passed = skipped.find((each) => each.id === row.id);
            return (
              <SettingsRow
                key={row.id}
                title={row.label}
                description={[
                  row.busy ? t("{count} working", { count: row.busy }) : t("idle"),
                  row.note,
                  passed && `${passed.skipped} (${t(weightTitle(passed.weight))})`,
                ]
                  .filter(Boolean)
                  .join(" · ")}
                control={
                  <ChoiceSelect
                    label={t("Weight of {name}", { name: row.label })}
                    value={String(foldWeight(row.weight))}
                    disabled={locked}
                    options={WEIGHTS.map((weight) => ({ value: String(weight.value), label: t(weight.label) }))}
                    onChange={(weight) => onWeigh(row.id, Number(weight))}
                  />
                }
              />
            );
          })}
      </SettingsGroup>
    </SettingsSection>
  );
}

/** Pull request sharing over every link, and what it allows. */
export function PrSharingRow({ view }: { view: LinkedHostsView }) {
  const t = useTranslation();
  return <SettingsRow title={t("Pull request sharing")} description={t(PR_NOTE)} status={prSummary(view, t)} />;
}

/** An agent's request to link a computer: what it asked and why, and the owner's two answers. The agent never sees a
 * code: the owner links here, or declines. */
export function RequestCard({
  request,
  busy,
  error,
  reviewable = true,
  onReview,
  onDecline,
}: {
  request: RequestView;
  busy: boolean;
  error: string;
  /** A computer can be linked now: linked environments are on. Declining needs nothing. */
  reviewable?: boolean;
  onReview: () => void;
  onDecline: () => void;
}) {
  const t = useTranslation();
  if (request.state !== "pending")
    return <WorkRow icon={request.state === "linked" ? "check" : "minus"} label={requestOutcome(request, t)} />;
  const title = requestTitle(request, t);
  return (
    <div
      role="group"
      aria-label={title}
      className="flex min-w-0 flex-col gap-3 rounded-panel border border-border/60 bg-surface p-4"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-sm font-medium">{title}</p>
        {request.reason.trim() && <p className="text-sm text-secondary">{request.reason}</p>}
        <p className="text-xs text-secondary">
          {request.address && <span className="break-all">{request.address} · </span>}
          {t("Suggested access: {access}", { access: t(accessTitle(request.access)) })}
        </p>
      </div>
      <Problem text={error} />
      <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
        {!reviewable && (
          <span className="min-w-0 flex-1 text-xs text-secondary">
            {t("Linked environments are off here: turn them on to link a computer.")}
          </span>
        )}
        <Button
          size="sm"
          variant="ghost"
          className="pointer-fine:min-h-6! px-2 text-xs"
          disabled={busy}
          onClick={onDecline}
        >
          {t("Decline")}
        </Button>
        <Button
          size="sm"
          className="pointer-fine:min-h-6! px-2 text-xs"
          disabled={busy || !reviewable}
          onClick={onReview}
        >
          {t("Review link…")}
        </Button>
      </div>
    </div>
  );
}

/** How the owner answers a request in its dialog: with a link this computer has, or by linking a computer now. */
export function RequestForm({
  view,
  request,
  existing,
  draft,
  busy,
  error,
  onExisting,
  onDraft,
  onSubmit,
  onCancel,
}: {
  view: LinkedHostsView;
  request: RequestView;
  /** The link picked to answer with, or "" to link a computer now. */
  existing: string;
  draft: LinkDraft;
  busy: boolean;
  error: string;
  onExisting: (link: string) => void;
  onDraft: (draft: LinkDraft) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const usable = view.links.filter((link) => !ended(link));
  return (
    <div className="grid gap-4">
      {request.reason.trim() && <p className="text-sm text-secondary">{request.reason}</p>}
      {usable.length > 0 && (
        <div className="flex flex-wrap items-center gap-2 text-sm">
          <span>{t("Answer with")}</span>
          <ChoiceSelect
            label={t("Answer with")}
            value={existing}
            disabled={busy}
            options={[
              { value: "", label: t("A new link") },
              ...usable.map((link) => ({ value: link.id, label: `${link.label} (${t(accessTitle(link.access))})` })),
            ]}
            onChange={onExisting}
          />
        </div>
      )}
      {existing ? (
        <div className="grid gap-4">
          <p className="text-sm text-secondary">
            {t("The agent gets the link as it is, with the access you gave it, and never more than its own mode.")}
          </p>
          <Problem text={error} />
          <DialogFooter>
            <Button variant="secondary" disabled={busy} onClick={onCancel}>
              {t("Cancel")}
            </Button>
            <Button variant="primary" disabled={busy} onClick={onSubmit}>
              {busy ? t("Linking…") : t("Use this link")}
            </Button>
          </DialogFooter>
        </div>
      ) : (
        <LinkForm
          view={view}
          draft={draft}
          busy={busy}
          error={error}
          onDraft={onDraft}
          onSubmit={onSubmit}
          onCancel={onCancel}
        />
      )}
    </div>
  );
}
