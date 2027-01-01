// The parts of Settings → Linked environments, each drawn from what it is given: the switch, the computers this one
// links to with their routes, names and pull request sharing, the computers linked to it, the invitations that wait,
// the forms that link and invite, "Link several…", load balancing and an agent's request to link a computer.
// `linked-hosts-settings.tsx` holds their state and calls the app. What another
// computer sent (its name, its routes' answers) is drawn as text, never as markup.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { motionTokens } from "@rokartur/ui/motion";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { motion } from "motion/react";
import { useId, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { pairingLink } from "./desktop-prompt-link";
import { EnvironmentIcon } from "./environment-icons";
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
  since,
  until,
  weightSummary,
  weightTitle,
} from "./linked-hosts-model";
import { PanelText } from "./panel-text";

// A row makes room for a new one and glides over the place of one that left.
const ROW = {
  layout: "position",
  initial: { opacity: 0, y: -4 },
  animate: { opacity: 1, y: 0 },
  exit: { opacity: 0, transition: { duration: motionTokens.duration.exit } },
  transition: motionTokens.spring.smooth,
} as const;

/** A part of the page: its title, what it does, a control beside the title, and what it holds. */
export function Part({
  title,
  description,
  control,
  children,
}: {
  title: string;
  description: ReactNode;
  control?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <section aria-label={title} className="grid gap-2">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">{title}</h2>
          <p className="text-xs text-secondary">{description}</p>
        </div>
        {control}
      </div>
      {children}
    </section>
  );
}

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
    <div className="flex flex-col gap-2">
      <Switch
        label={t("Linked environments")}
        checked={view.enabled}
        disabled={busy || !!view.locked}
        onCheckedChange={(enabled) => onToggle(enabled)}
      />
      <p className="text-sm text-secondary">
        Link other computers running Agent, such as a build box, so agents here can launch, message and wait on sessions
        there, each within the access you give the link. Off, this computer reaches no linked computer and answers none;
        the links stay.
      </p>
      {view.locked && (
        <AlertRoot tone="warning">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>Linked environments are managed on this computer</AlertTitle>
            <AlertDescription>
              <PanelText text={view.locked} session="" />
            </AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {view.enabled && !view.sharing.on && (
        <p className="text-sm text-secondary">
          Client access is off here, so no other computer can link to this one. This computer can still link to others.
        </p>
      )}
    </div>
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
              className="mt-0.5 size-4 shrink-0 appearance-none rounded-full border border-border-control bg-control-surface transition-[border-width,border-color] checked:border-[5px] checked:border-control-on checked:bg-control-glyph"
              onChange={() => onChange(option.access)}
            />
            <span className="flex min-w-0 flex-col">
              <span className="text-sm font-medium">{option.title}</span>
              <span className="text-xs text-secondary">{option.description}</span>
            </span>
          </label>
        ))}
      </div>
      <p className="text-xs text-secondary">{ACCESS_NOTE}</p>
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
  return <ChoiceSelect label={label} value={value} disabled={busy} options={PR_OPTIONS} onChange={onChange} />;
}

const STATUS_BADGES: Record<LinkView["status"], string> = {
  reachable: "Reachable",
  unchecked: "Not checked",
  unreachable: "Not answering",
  failing: "Failing",
  expired: "Expired",
  revoked: "Revoked",
};

/** A computer this one links to: its name and icon, how it stands, its routes, pull request sharing and what can be
 * done with it. */
export function LinkRow({
  link,
  view,
  busy,
  route,
  routeError,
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
  const status = linkStatus(link);
  const gone = ended(link);
  // A change of this computer's own settings waits only for a managed policy; what reaches the computer needs linked
  // environments on. Forgetting needs neither: a link can always be ended.
  const locked = busy || !!view.locked;
  const off = busy || !view.enabled;
  const hint = route.trim() ? addressProblem(route) : "";
  const sharing = prSharing(link);
  return (
    <motion.li {...ROW} aria-label={link.label} className="flex flex-col gap-2 px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <EnvironmentIcon name={link.icon} fallback="desktop" />
        <span className="min-w-0 flex-1 truncate text-sm font-medium">
          {link.label}
          {link.own_label && link.own_label !== link.label && (
            <span className="ml-1 text-xs font-normal text-secondary">calls itself {link.own_label}</span>
          )}
        </span>
        <Badge tone={status.tone === "neutral" ? "neutral" : status.tone} size="sm">
          {link.status === "reachable" && link.expires_in_days !== null
            ? `Expires in ${link.expires_in_days} ${link.expires_in_days === 1 ? "day" : "days"}`
            : STATUS_BADGES[link.status]}
        </Badge>
        <Badge tone="info" size="sm" title="What agents here may do there">
          {accessTitle(link.access)}
        </Badge>
        {link.often_offline && (
          <Badge tone="neutral" size="sm" title="Picked for a new session only when no other computer can take it.">
            Often offline
          </Badge>
        )}
      </div>
      {(link.status !== "reachable" || link.expires_in_days !== null) && (
        <p className={`text-sm ${status.tone === "danger" ? "text-danger" : "text-secondary"}`}>{status.text}</p>
      )}
      <p className="text-xs text-secondary">
        Linked {since(link.created, view.now)}
        {link.reached ? ` · Last reached ${since(link.reached, view.now)}` : ""}
        {link.started ? ` · ${link.started} ${link.started === 1 ? "session" : "sessions"} started there` : ""}
        {link.busy ? ` · ${link.busy} working now` : ""}
        {!gone ? ` · Ends ${until(link.expires, view.now)} unless used` : ""}
      </p>
      <div className="grid gap-1">
        <span className="text-xs font-medium text-secondary">Routes</span>
        <ol aria-label={`Routes to ${link.label}`} className="grid gap-1">
          {link.routes.map((each, at) => (
            <li key={each.origin} className="flex flex-wrap items-center gap-2">
              <code className="min-w-0 flex-1 text-xs break-all select-all">{each.origin}</code>
              {each.in_use && (
                <Badge tone="success" size="sm">
                  In use
                </Badge>
              )}
              {each.refused && (
                <Badge tone="danger" size="sm" title="That computer refused the link's key at this address.">
                  Refused
                </Badge>
              )}
              <Button
                size="sm"
                variant="ghost"
                disabled={locked || at === 0}
                aria-label={`Try ${each.origin} sooner`}
                onClick={() => onMoveRoute(each.origin, -1)}
              >
                {t("Up")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={locked || at === link.routes.length - 1}
                aria-label={`Try ${each.origin} later`}
                onClick={() => onMoveRoute(each.origin, 1)}
              >
                {t("Down")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={locked || link.routes.length < 2}
                aria-label={t("Remove {name}", { name: each.origin })}
                onClick={() => onRemoveRoute(each.origin)}
              >
                {t("Remove")}
              </Button>
            </li>
          ))}
        </ol>
        {!gone && (
          <form
            className="flex flex-wrap items-end gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              if (route.trim() && !hint) onAddRoute();
            }}
          >
            <Input
              label={`Another address of ${link.label}`}
              hideLabel
              className="min-w-56 flex-1"
              placeholder="https://its-other-name.example.ts.net"
              value={route}
              disabled={off}
              error={routeError || hint || undefined}
              onChange={(event) => onRouteText(event.target.value)}
            />
            <Button type="submit" variant="secondary" disabled={off || !route.trim() || !!hint}>
              Add route
            </Button>
          </form>
        )}
        <p className="text-xs text-secondary">
          Each look tries every route at once and uses the first that answers as {link.label}. A route that does not
          answer is passed over.
        </p>
      </div>
      {!gone && (
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-xs font-medium text-secondary">{t("Pull requests")}</span>
          <PrSelect label={`Pull request sharing with ${link.label}`} value={link.pr} busy={locked} onChange={onPr} />
          <span className={`text-xs ${sharing.tone === "warning" ? "text-warning" : "text-secondary"}`}>
            {sharing.text}
          </span>
        </div>
      )}
      <div className="flex flex-wrap gap-2">
        {gone ? (
          <Button size="sm" variant="secondary" disabled={off} onClick={onRelink}>
            Link again
          </Button>
        ) : (
          <Button size="sm" variant="secondary" disabled={off} onClick={onSessions}>
            {t("Sessions")}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          disabled={locked}
          aria-label={t("Rename {name}", { name: link.label })}
          onClick={onDescribe}
        >
          {t("Rename")}
        </Button>
        <Button
          size="sm"
          variant="danger"
          disabled={busy}
          aria-label={t("Forget {name}", { name: link.label })}
          onClick={onForget}
        >
          Forget
        </Button>
      </div>
    </motion.li>
  );
}

/** A computer linked to this one: what it may do here, when it was used, its pull request sharing, and Revoke. */
export function InboundRow({
  inbound,
  view,
  busy,
  onPr,
  onWithdraw,
  onRevoke,
}: {
  inbound: InboundView;
  view: LinkedHostsView;
  busy: boolean;
  onPr: (pr: Pr) => void;
  onWithdraw: () => void;
  onRevoke: () => void;
}) {
  const t = useTranslation();
  const locked = busy || !!view.locked;
  return (
    <motion.li {...ROW} aria-label={inbound.label} className="flex flex-col gap-1 px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <EnvironmentIcon name="" fallback="laptop" />
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{inbound.label}</span>
        <Badge tone="info" size="sm" title="What agents there may do here">
          {accessTitle(inbound.access)}
        </Badge>
        <Button size="sm" variant="danger" disabled={busy} aria-label={`Revoke ${inbound.label}`} onClick={onRevoke}>
          Revoke
        </Button>
      </div>
      <p className="text-xs text-secondary">{inboundStatus(inbound, view.now)}</p>
      <div className="flex flex-wrap items-center gap-2">
        <span className="text-xs font-medium text-secondary">{t("Pull requests")}</span>
        <PrSelect
          label={`Pull request sharing with ${inbound.label}`}
          value={inbound.pr}
          busy={locked}
          onChange={onPr}
        />
      </div>
      {inbound.settings && (
        <div className="flex flex-wrap items-center gap-2 text-xs text-secondary">
          <span>May change this computer's settings</span>
          <Button
            size="sm"
            variant="ghost"
            disabled={locked}
            aria-label={`Stop ${inbound.label} from changing settings`}
            title="It is allowed again only with a new pairing code."
            onClick={onWithdraw}
          >
            {t("Stop")}
          </Button>
        </div>
      )}
    </motion.li>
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
  const name = invitation.label || "Pairing code";
  return (
    <motion.li {...ROW} aria-label={name} className="flex flex-wrap items-center gap-2 px-3 py-2">
      <span className="min-w-0 flex-1 truncate text-sm font-medium">{name}</span>
      <Badge tone="info" size="sm">
        {t("Waiting")}
      </Badge>
      <Badge tone="neutral" size="sm">
        {accessTitle(invitation.access)}
      </Badge>
      <span className="text-xs text-secondary">{invitationLeft(invitation, view.now)}</span>
      <Button size="sm" variant="ghost" disabled={busy} aria-label={`Cancel ${name}`} onClick={onCancel}>
        {t("Cancel")}
      </Button>
    </motion.li>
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
  const target = draft.name.trim() || "that computer";
  const source = view.name || "this computer";
  const addressHint = addressProblem(draft.address);
  const codeHint = draft.code.trim() && !looksLikeCode(draft.code) ? "A pairing code is 12 letters and digits." : "";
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
        description="Where that computer's client access answers: its Tailscale HTTPS name, or another address you route to it."
        spellCheck={false}
        autoComplete="off"
        value={draft.address}
        disabled={busy}
        error={addressHint || undefined}
        onChange={(event) => onDraft({ ...draft, address: event.target.value })}
      />
      <Input
        label="Pairing code"
        autoFocus={!!draft.address}
        placeholder="Paste the code"
        description={`Make one on ${target}: Settings → Environments → Linked environments → Invite. It works once, for five minutes.`}
        spellCheck={false}
        autoComplete="off"
        value={draft.code}
        disabled={busy}
        error={codeHint || undefined}
        onChange={(event) => onDraft({ ...draft, code: event.target.value })}
      />
      {again && (
        <p className="text-sm text-secondary">Already linked. Linking again renews it with the access you pick.</p>
      )}
      <AccessPicker
        legend="What agents here may do there"
        options={view.accesses}
        value={draft.access}
        busy={busy}
        onChange={(access) => onDraft({ ...draft, access })}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect
          label="Pull request sharing"
          value={draft.pr}
          busy={busy}
          onChange={(pr) => onDraft({ ...draft, pr })}
        />
      </label>
      <div className="grid gap-2">
        <Checkbox
          label={`Also link ${target} back to ${source}`}
          description={`Agents on ${target} can then work on ${source} too. It needs client access on here, and more than read only for this link.`}
          checked={draft.back}
          disabled={busy || !view.sharing.on || draft.access === "read-only"}
          onCheckedChange={(back) => onDraft({ ...draft, back })}
        />
        {draft.back && (
          <AccessPicker
            legend={`What agents on ${target} may do here`}
            options={view.accesses}
            value={draft.backAccess}
            busy={busy}
            onChange={(backAccess) => onDraft({ ...draft, backAccess })}
          />
        )}
      </div>
      <Problem text={error} />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !ready}>
          {busy ? "Linking…" : t("Link")}
        </Button>
      </div>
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
        label="Computer (optional)"
        placeholder="e.g. Laptop"
        autoFocus
        maxLength={64}
        value={draft.label}
        disabled={busy}
        onChange={(event) => onDraft({ ...draft, label: event.target.value })}
      />
      <AccessPicker
        legend="What agents there may do here, at most"
        options={view.accesses}
        value={draft.access}
        busy={busy}
        onChange={(access) => onDraft({ ...draft, access })}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect
          label="Pull request sharing"
          value={draft.pr}
          busy={busy}
          onChange={(pr) => onDraft({ ...draft, pr })}
        />
      </label>
      <Checkbox
        label="May change this computer's settings"
        description="From its own Settings, no further than the access above. Only full access may see or change scripts, and change environment variables and MCP servers. What looks like a secret is masked, but keep secrets out of scripts."
        checked={draft.settings}
        disabled={busy}
        onCheckedChange={(settings) => onDraft({ ...draft, settings })}
      />
      <p className="text-sm text-secondary">
        The code links one computer, once, within five minutes. The link appears under Authorized clients in Client
        access, where you can revoke it too.
      </p>
      <Problem text={error} />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy}>
          {busy ? "Creating…" : "Create code"}
        </Button>
      </div>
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
  if (!waiting) {
    return (
      <div className="grid gap-4">
        <p role="status" className="text-sm">
          {view.now < ticket.expires
            ? "A computer used this code and is linked. The code no longer works."
            : "This code has expired. Create a new one."}
        </p>
        <div className="flex justify-end">
          <Button variant="primary" onClick={onDone}>
            {t("Done")}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="grid gap-4">
      <p className="text-sm text-secondary">
        On the other computer, open Settings → Environments → Linked environments → Link, and enter this computer's
        address and the code. It links one computer, once, and expires {until(ticket.expires, view.now)}. Anyone who has
        it within that time can link: share it only with your own computer.
      </p>
      <div className="grid gap-1">
        <span className="text-sm font-medium">Pairing code</span>
        <code className="text-lg tracking-widest select-all">{ticket.code}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy(ticket.code)}>
            {copied === ticket.code ? t("Copied") : "Copy code"}
          </Button>
        </div>
      </div>
      <div className="grid gap-1">
        <span className="text-sm font-medium">This computer's addresses</span>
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
            No address: add one under Client access, such as this computer's Tailscale HTTPS name, so another computer
            can reach it.
          </p>
        )}
      </div>
      <p className="flex flex-wrap gap-2 text-xs text-secondary">
        <span>At most {accessTitle(ticket.access)}</span>
        <span>· Pull requests: {PR_OPTIONS.find((option) => option.value === ticket.pr)?.label ?? t("Off")}</span>
        <span>
          · {ticket.settings ? "May change this computer's settings" : "May not change this computer's settings"}
        </span>
      </p>
      <div className="flex justify-end">
        <Button variant="primary" onClick={onDone}>
          {t("Done")}
        </Button>
      </div>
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
        description="One a line: its address, a space, then a pairing code made on it. A computer already linked stays as it is."
        rows={5}
        spellCheck={false}
        autoComplete="off"
        placeholder={"https://build-box.example.ts.net ABCD-EFGH-JKMN\nhttps://gpu.example.ts.net PQRS-TUVW-XY23"}
        value={text}
        disabled={busy}
        onChange={(event) => onText(event.target.value)}
      />
      <AccessPicker
        legend="What agents here may do there"
        options={view.accesses}
        value={access}
        busy={busy}
        onChange={onAccess}
      />
      <label className="flex flex-wrap items-center gap-2 text-sm">
        <span>{t("Pull requests")}</span>
        <PrSelect label="Pull request sharing" value={pr} busy={busy} onChange={onPr} />
      </label>
      {report && (
        <div className="grid gap-2">
          <p role="status" className="text-sm">
            {report.summary}
          </p>
          <ul aria-label="What each line did" className="grid gap-1">
            {report.reports.map((line) => (
              <li key={line.line} className="flex flex-wrap items-center gap-2 text-sm">
                <span className="text-xs text-secondary">{t("Line {line}", { line: line.line })}</span>
                <code className="min-w-0 flex-1 text-xs break-all">{line.origin || "—"}</code>
                <Badge tone={outcomeTone(line.outcome)} size="sm">
                  {outcomeText(line.outcome)}
                </Badge>
                {line.message && <span className="w-full text-xs text-secondary">{line.message}</span>}
              </li>
            ))}
          </ul>
        </div>
      )}
      <Problem text={error} />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={onCancel}>
          {report ? t("Done") : t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || !text.trim()}>
          {busy ? "Linking…" : t("Link")}
        </Button>
      </div>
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
            ? "Read only: a session never starts there."
            : link.often_offline
              ? "Often offline: picked only when no other computer can take the session."
              : "",
      })),
  ];
  return (
    <Part
      title="Load balancing with linked computers"
      description="New sessions start on the computer with the least work for its weight: this one, or a linked computer whose link may start sessions."
      control={
        <Switch
          aria-label="Balance load with linked computers"
          checked={view.balancing}
          disabled={locked || !view.enabled}
          onCheckedChange={(enabled) => onToggle(enabled)}
        />
      }
    >
      <p className="text-xs text-secondary">{weightSummary(view)}</p>
      {view.balancing && (
        <ul aria-label="Weights of linked computers" className="grid gap-1">
          {rows.map((row) => (
            <li key={row.id} className="flex items-center gap-2 text-sm">
              <span className="min-w-0 flex-1 truncate">
                {row.label}
                <span className="ml-1 text-xs text-secondary">
                  {row.busy ? t("{count} working", { count: row.busy }) : "idle"}
                </span>
                {row.note && <span className="block truncate text-xs text-secondary">{row.note}</span>}
              </span>
              <ChoiceSelect
                label={`${row.label} load preference`}
                value={String(foldWeight(row.weight))}
                disabled={locked}
                options={WEIGHTS.map((weight) => ({ value: String(weight.value), label: weight.label }))}
                onChange={(weight) => onWeigh(row.id, Number(weight))}
              />
            </li>
          ))}
        </ul>
      )}
      {view.balancing && placement && (
        <div className="grid gap-1 text-xs text-secondary">
          <p role="status">
            The next session would start on{" "}
            <span className="font-medium text-foreground">
              {rows.find((row) => row.id === placement.id)?.label ?? "this computer"}
            </span>
            {placement.reason ? `: ${placement.reason}` : "."}
          </p>
          {placement.considered.some((each) => each.skipped) && (
            <ul aria-label="Passed over" className="grid gap-0.5">
              {placement.considered
                .filter((each) => each.skipped)
                .map((each) => (
                  <li key={each.id}>
                    {each.name}: {each.skipped} ({weightTitle(each.weight)})
                  </li>
                ))}
            </ul>
          )}
        </div>
      )}
    </Part>
  );
}

/** Pull request sharing over every link, and what it allows. */
export function PrSharingPart({ view }: { view: LinkedHostsView }) {
  return (
    <Part title="Pull request sharing" description={PR_NOTE}>
      <p className="text-xs text-secondary">{prSummary(view)}</p>
    </Part>
  );
}

/** What forgetting a link does, for the question asked before it. */
export function forgetNote(link: Pick<LinkView, "label">): string {
  return `Forget ${link.label}? Agents here stop working there, and the link ends on ${link.label} too if it answers. If it does not, it ends there at its next call, or after it goes unused.`;
}

/** What revoking a computer's link to this one does. */
export function revokeNote(inbound: Pick<InboundView, "label">): string {
  return `Revoke ${inbound.label}? Agents there stop working here at once, and its row under Authorized clients goes too. Sessions it started here stay, as yours.`;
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
  const outcome = requestOutcome(request);
  return (
    <div
      role="group"
      aria-label={requestTitle(request)}
      className="flex min-w-0 flex-col gap-3 rounded-panel border border-border bg-surface p-3"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-sm font-medium">{requestTitle(request)}</p>
        {request.reason.trim() && <p className="text-sm text-secondary">{request.reason}</p>}
        <p className="text-xs text-secondary">
          {request.address && <span className="break-all">{request.address} · </span>}
          Suggested access: {accessTitle(request.access)}
        </p>
      </div>
      <Problem text={error} />
      {request.state === "pending" ? (
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          {!reviewable && (
            <span className="min-w-0 flex-1 text-xs text-secondary">
              Linked environments are off here: turn them on to link a computer.
            </span>
          )}
          <Button size="sm" variant="ghost" disabled={busy} onClick={onDecline}>
            {t("Decline")}
          </Button>
          <Button size="sm" variant="primary" disabled={busy || !reviewable} onClick={onReview}>
            Review link…
          </Button>
        </div>
      ) : (
        <p role="status" className="text-sm text-secondary">
          {outcome}
        </p>
      )}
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
          <span>Answer with</span>
          <ChoiceSelect
            label="Answer with"
            value={existing}
            disabled={busy}
            options={[
              { value: "", label: "A new link" },
              ...usable.map((link) => ({ value: link.id, label: `${link.label} (${accessTitle(link.access)})` })),
            ]}
            onChange={onExisting}
          />
        </div>
      )}
      {existing ? (
        <div className="grid gap-4">
          <p className="text-sm text-secondary">
            The agent gets the link as it is, with the access you gave it, and never more than its own mode.
          </p>
          <Problem text={error} />
          <div className="flex justify-end gap-2">
            <Button variant="ghost" disabled={busy} onClick={onCancel}>
              {t("Cancel")}
            </Button>
            <Button variant="primary" disabled={busy} onClick={onSubmit}>
              {busy ? "Linking…" : "Use this link"}
            </Button>
          </div>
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
