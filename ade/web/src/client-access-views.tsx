// The parts of Settings → Client access, each drawn from what it is given: the switch and where the server listens,
// the declared addresses, the paired devices, the waiting pairing links, and a pairing's code, link and QR code.
// `client-access-settings.tsx` holds their state and calls the app; `client-access-views.test.tsx` reads them.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import type { ReactNode } from "react";
import type {
  ClientAccessView,
  ClientView,
  NetworkAddressView,
  PairingTicket,
  PairingView,
  Scope,
} from "./client-access-ipc";
import {
  clientName,
  clientStatus,
  linkAddresses,
  qrViewBox,
  scopeTitles,
  since,
  sshForward,
  until,
} from "./client-access-model";
import { useTranslation } from "./internationalization";
import { accessTitle } from "./linked-hosts-model";
import { PanelText } from "./panel-text";

/** The switch, what it does, and where the server listens while it is on. */
export function AccessSwitch({
  view,
  busy,
  onToggle,
  onCopy,
}: {
  view: ClientAccessView;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  onCopy: (text: string) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-2">
      <Switch
        label={t("Client access")}
        checked={view.enabled}
        disabled={busy || view.locked}
        onCheckedChange={(enabled) => onToggle(enabled)}
      />
      <p className="text-sm text-secondary">
        Lets devices you pair reach this computer's sessions. The server listens on this computer only (127.0.0.1):
        nothing on your network connects to it until you route an address to it yourself, such as Tailscale HTTPS or an
        SSH forward, or turn on network access. Off, nothing listens.
      </p>
      {view.problem && (
        <AlertRoot tone="danger">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>
              {view.locked ? "The client access settings cannot be used" : "Client access is not running"}
            </AlertTitle>
            <AlertDescription>
              <PanelText text={view.problem} session="" />
            </AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {view.restricted && (
        <p className="text-sm text-secondary">
          <PanelText text={view.restricted} session="" />
        </p>
      )}
      {view.running && (
        <p role="status" className="flex flex-wrap items-center gap-2 text-sm">
          <Badge tone="success">{t("Running")}</Badge>
          <span>
            Listening on <code className="select-all">{view.local}</code>
          </span>
          <Button size="sm" variant="ghost" onClick={() => onCopy(view.local)}>
            Copy address
          </Button>
        </p>
      )}
      {view.running && !view.mobile && (
        <p className="text-sm text-secondary">
          This build has no mobile client: a paired device's browser gets the pairing page only.
        </p>
      )}
    </div>
  );
}

/** Network access: the switch, this computer's addresses on its networks, and what each does now. */
export function NetworkAccess({
  view,
  busy,
  onToggle,
  onAllow,
  onCopy,
}: {
  view: ClientAccessView;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
  /** Lets one more network in while the switch is on. */
  onAllow: (address: NetworkAddressView) => void;
  onCopy: (text: string) => void;
}) {
  const t = useTranslation();
  const { enabled, addresses, problem } = view.network;
  const away = enabled && view.running && !addresses.some((address) => address.allowed);
  return (
    <section aria-label="Network access" className="flex flex-col gap-2">
      <Switch
        label="Network access"
        checked={enabled}
        disabled={busy || view.locked || (!enabled && (!view.running || addresses.length === 0))}
        onCheckedChange={(on) => onToggle(on)}
      />
      <p className="text-sm text-secondary">
        Lets devices on this computer's local network open Agent without a route of yours, over plain HTTP that others
        on the network can read. Off, the port is closed to the network.
      </p>
      {!enabled && view.running && addresses.length === 0 && (
        <p className="text-sm text-secondary">
          This computer has no address on a private network now. Public addresses, your tailnet and most VPNs are left
          out.
        </p>
      )}
      {problem && (
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      {away && (
        <p role="status" className="text-sm text-secondary">
          This computer is not on a network you allowed, so the port is closed to every network. It opens again by
          itself when the computer is back.
        </p>
      )}
      {enabled && addresses.length > 0 && (
        <ul
          aria-label="Network addresses"
          className="flex flex-col divide-y divide-border rounded-panel border border-border bg-surface"
        >
          {addresses.map((address) => (
            <li key={address.origin} className="flex flex-wrap items-center gap-2 px-3 py-2">
              <code className="min-w-0 flex-1 text-sm break-all select-all">
                {address.listening ? address.origin : address.address}
              </code>
              <span className="text-sm text-secondary">
                {address.interface}
                {address.software && ", made by a program"}
              </span>
              {address.listening ? (
                <>
                  <Badge tone="warning" title="Others on this network can read what passes.">
                    Not encrypted
                  </Badge>
                  <Button size="sm" variant="ghost" onClick={() => onCopy(address.origin)}>
                    {t("Copy")}
                  </Button>
                </>
              ) : (
                <Badge tone="neutral">{t("Closed")}</Badge>
              )}
              {!address.allowed && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy || view.locked || !view.running}
                  aria-label={`Allow the network of ${address.address}`}
                  onClick={() => onAllow(address)}
                >
                  Allow this network
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** The listener's port. A change is asked about first, because a running server restarts. */
export function PortField({
  view,
  text,
  error,
  busy,
  onText,
  onSubmit,
}: {
  view: ClientAccessView;
  text: string;
  error: string;
  busy: boolean;
  onText: (text: string) => void;
  onSubmit: () => void;
}) {
  return (
    <form
      className="flex flex-wrap items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <Input
        label="Port"
        inputMode="numeric"
        className="w-28"
        placeholder={view.port ? String(view.port) : "Chosen at first start"}
        description={
          view.port
            ? "Kept between starts, so a forward or proxy you set up keeps working."
            : "The system picks a free port the first time. It is kept from then on."
        }
        error={error || undefined}
        value={text}
        disabled={busy || view.locked}
        onChange={(event) => onText(event.target.value)}
      />
      <Button type="submit" size="sm" variant="secondary" disabled={busy || view.locked || !text.trim()}>
        Change port
      </Button>
    </form>
  );
}

/** The addresses devices reach this computer under, and how to route one to the port. */
export function Addresses({
  view,
  text,
  busy,
  onText,
  onAdd,
  onSuggest,
  onRemove,
  onCopy,
}: {
  view: ClientAccessView;
  text: string;
  busy: boolean;
  onText: (text: string) => void;
  onAdd: () => void;
  onSuggest?: () => void;
  onRemove: (origin: string) => void;
  onCopy: (text: string) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">Reachable at</h3>
      <p className="text-sm text-secondary">
        Agent answers only under this computer's own name, the addresses listed here and, with network access on, its
        address on your network. Route an address you control to the port, then add it. Agent runs no command and starts
        no tunnel for you.
      </p>
      {view.addresses.length === 0 ? (
        <p className="text-sm text-secondary">
          No address yet: only this computer itself{view.network.enabled ? " and your local network" : ""} can open the
          server.
        </p>
      ) : (
        <ul
          aria-label="Addresses"
          className="flex flex-col divide-y divide-border rounded-panel border border-border bg-surface"
        >
          {view.addresses.map((address) => (
            <li key={address.origin} className="flex flex-wrap items-center gap-2 px-3 py-2">
              <code className="min-w-0 flex-1 break-all text-sm select-all">{address.origin}</code>
              {address.https ? (
                <Badge tone="success">HTTPS</Badge>
              ) : (
                <Badge tone="warning" title="Not encrypted on the way: use it only inside a network you trust.">
                  Not encrypted
                </Badge>
              )}
              <Button size="sm" variant="ghost" onClick={() => onCopy(address.origin)}>
                {t("Copy")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy || view.locked}
                aria-label={t("Remove {name}", { name: address.origin })}
                onClick={() => onRemove(address.origin)}
              >
                {t("Remove")}
              </Button>
            </li>
          ))}
        </ul>
      )}
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          onAdd();
        }}
      >
        <Input
          label={t("Address")}
          className="min-w-64 flex-1"
          placeholder="https://my-computer.example.ts.net"
          value={text}
          disabled={busy || view.locked}
          onChange={(event) => onText(event.target.value)}
        />
        <Button type="submit" size="sm" variant="secondary" disabled={busy || view.locked || !text.trim()}>
          Add address
        </Button>
      </form>
      {onSuggest && (
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="secondary" disabled={busy || view.locked || !!text.trim()} onClick={onSuggest}>
            Find Tailscale HTTPS address
          </Button>
          <p className="min-w-52 flex-1 text-xs text-secondary">
            Checks this computer’s MagicDNS name. Set up Tailscale Serve for this port before adding the address.
          </p>
        </div>
      )}
      {view.port > 0 && (
        <details className="text-sm text-secondary">
          <summary className="cursor-pointer">How to route an address to this computer</summary>
          <ul className="mt-2 flex list-disc flex-col gap-2 pl-5">
            <li>
              Tailscale HTTPS: serve <code className="select-all">{view.local}</code> on this computer's tailnet name
              with Tailscale Serve, then add that <code>https://</code> name above. Keep it inside your tailnet: do not
              use Funnel.
            </li>
            <li>
              SSH from another computer of yours: run <code className="select-all">{sshForward(view.port)}</code> there
              and open <code className="select-all">{view.local}</code> on it. This needs no address here.{" "}
              <Button size="sm" variant="ghost" onClick={() => onCopy(sshForward(view.port))}>
                {t("Copy command")}
              </Button>
            </li>
          </ul>
        </details>
      )}
    </div>
  );
}

function ScopeBadges({ scopes, view }: { scopes: readonly string[]; view: ClientAccessView }) {
  return (
    <span className="flex flex-wrap gap-1">
      {scopeTitles(scopes, view.scopes).map((title) => (
        <Badge key={title} tone="neutral" size="sm">
          {title}
        </Badge>
      ))}
    </span>
  );
}

/** One paired device: what it is, what it may do, when it was used, and the buttons that rename and revoke it. */
export function ClientRow({
  client,
  view,
  busy,
  renaming,
  onRenameText,
  onRename,
  onRenameDone,
  onRevoke,
}: {
  client: ClientView;
  view: ClientAccessView;
  busy: boolean;
  /** The name being typed, when this row is being renamed. */
  renaming: string | null;
  onRenameText: (text: string) => void;
  onRename: () => void;
  onRenameDone: (save: boolean) => void;
  onRevoke: () => void;
}) {
  const t = useTranslation();
  const name = clientName(client);
  return (
    <li className="flex flex-col gap-1 px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        {renaming === null ? (
          <span className="min-w-0 flex-1 truncate text-sm font-medium">{name}</span>
        ) : (
          <form
            className="flex min-w-0 flex-1 items-end gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              onRenameDone(true);
            }}
          >
            <Input
              label={`Name for ${name}`}
              hideLabel
              autoFocus
              maxLength={80}
              className="min-w-0 flex-1"
              value={renaming}
              onChange={(event) => onRenameText(event.target.value)}
            />
            <Button type="submit" size="sm" variant="primary" disabled={busy}>
              {t("Save")}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => onRenameDone(false)}>
              {t("Cancel")}
            </Button>
          </form>
        )}
        {client.kind && <Badge tone="info">{client.kind}</Badge>}
        {client.connected > 0 && <Badge tone="success">Connected</Badge>}
        {renaming === null && (
          <>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy || view.locked}
              aria-label={t("Rename {name}", { name })}
              onClick={onRename}
            >
              {t("Rename")}
            </Button>
            <Button
              size="sm"
              variant="danger"
              disabled={busy || view.locked}
              aria-label={`Revoke ${name}`}
              onClick={onRevoke}
            >
              Revoke
            </Button>
          </>
        )}
      </div>
      {client.level ? (
        <span>
          <Badge tone="neutral" size="sm">
            {accessTitle(client.level)}
          </Badge>
        </span>
      ) : (
        <ScopeBadges scopes={client.scopes} view={view} />
      )}
      <p className="text-sm text-secondary">
        {clientStatus(client, view.now)} · Paired {since(client.created, view.now)}
        {client.via ? ` through ${client.via}` : ""}
        {client.label && client.device && client.device !== client.label ? ` · ${client.device}` : ""}
      </p>
      <p className="text-sm text-secondary">
        {client.level
          ? `Signs in again ${until(client.expires, view.now)}, used or not (${view.idle_days} days after it signed in).`
          : `Pairs again ${until(client.expires, view.now)} unless it is used before (${view.idle_days} days unused).`}
      </p>
    </li>
  );
}

/** A pairing link that waits for its device. Its code is not here: `onShow` asks the app for it again. */
export function PairingRow({
  pairing,
  view,
  busy,
  onShow,
  onCancel,
}: {
  pairing: PairingView;
  view: ClientAccessView;
  busy: boolean;
  onShow: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const name = pairing.label || "Pairing link";
  return (
    <li className="flex flex-col gap-1 px-3 py-2">
      <div className="flex flex-wrap items-center gap-2">
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{name}</span>
        <Badge tone="info">{t("Waiting")}</Badge>
        {pairing.kind ? (
          <Badge tone="info">
            {pairing.kind === "agent" ? "External app" : pairing.kind === "link" ? "Linked computer" : "Other client"}
          </Badge>
        ) : (
          <Button
            size="sm"
            variant="ghost"
            disabled={busy}
            aria-label={t("Show {label}", { label: name })}
            onClick={onShow}
          >
            Show
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          disabled={busy || view.locked}
          aria-label={`Cancel ${name}`}
          onClick={onCancel}
        >
          {t("Cancel")}
        </Button>
      </div>
      {pairing.level ? (
        <span>
          <Badge tone="neutral" size="sm">
            {accessTitle(pairing.level)}
          </Badge>
        </span>
      ) : (
        <ScopeBadges scopes={pairing.scopes} view={view} />
      )}
      <p className="text-sm text-secondary">
        Opens {pairing.address} · Created {since(pairing.created, view.now)} · Expires{" "}
        {until(pairing.expires, view.now)}
      </p>
    </li>
  );
}

/** What the pairing dialog asks: a name, what the device may do, and the address its link opens. */
export function PairingForm({
  view,
  requested = false,
  terminal = false,
  confirmed = false,
  onConfirm,
  label,
  scopes,
  address,
  busy,
  error,
  onLabel,
  onScope,
  onPreset,
  onAddress,
  onSubmit,
  onCancel,
}: {
  view: ClientAccessView;
  requested?: boolean;
  terminal?: boolean;
  confirmed?: boolean;
  onConfirm?: (confirmed: boolean) => void;
  label: string;
  scopes: Scope[];
  address: string;
  busy: boolean;
  error: string;
  onLabel: (text: string) => void;
  onScope: (scope: Scope, checked: boolean) => void;
  onPreset: (preset: "standard" | "read") => void;
  onAddress: (address: string) => void;
  onSubmit: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  const choices = linkAddresses(view).filter(
    (choice) => !terminal || !choice.value || choice.value.startsWith("https://"),
  );
  const canCreate =
    !busy &&
    scopes.length > 0 &&
    (!requested || (confirmed && view.running && choices.some((choice) => choice.value === address))) &&
    (!terminal || (view.terminals && confirmed && choices.some((choice) => choice.value === address)));
  return (
    <form
      className="grid gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (canCreate) onSubmit();
      }}
    >
      <Input
        label="Client label (optional)"
        placeholder="e.g. Living room iPad"
        autoFocus
        maxLength={80}
        value={label}
        disabled={busy}
        onChange={(event) => onLabel(event.target.value)}
      />
      {terminal ? (
        <Checkbox
          checked={confirmed}
          disabled={busy || !view.terminals}
          onCheckedChange={(checked) => onConfirm?.(checked)}
          label="Allow this device to read sessions and run shell commands as your user"
          description="A shell can change files and run programs on this computer. Only pair a device you control."
        />
      ) : (
        <fieldset className="grid gap-2" disabled={busy}>
          <div className="flex items-center gap-2">
            <div className="min-w-0 flex-1">
              <legend className="text-sm font-medium">{t("Permissions")}</legend>
              <p className="text-sm text-secondary">Limit what the paired client can do.</p>
            </div>
            <Button type="button" size="sm" variant="secondary" onClick={() => onPreset("read")}>
              {t("Read only")}
            </Button>
            <Button type="button" size="sm" variant="secondary" onClick={() => onPreset("standard")}>
              {t("Standard")}
            </Button>
          </div>
          {view.scopes.map((option) => (
            <Checkbox
              key={option.scope}
              label={option.title}
              description={option.required ? `${option.description} Every client has it.` : option.description}
              checked={option.required || scopes.includes(option.scope)}
              disabled={option.required}
              onCheckedChange={(checked) => onScope(option.scope, checked)}
            />
          ))}
          <p className="text-sm text-secondary">
            Permissions are fixed when the device pairs. To change them later, revoke the device and pair it again.
          </p>
        </fieldset>
      )}
      <fieldset className="grid gap-2" disabled={busy}>
        <legend className="text-sm font-medium">Reach this machine via</legend>
        <div role="radiogroup" aria-label="Reach this machine via" className="flex flex-col gap-1">
          {choices.map((choice) => (
            <button
              key={choice.value || "local"}
              type="button"
              role="radio"
              aria-checked={address === choice.value}
              onClick={() => onAddress(choice.value)}
              className="press rounded-control border border-border px-3 py-1.5 text-left text-sm break-all hover:bg-hover aria-checked:border-accent aria-checked:bg-accent-subtle"
            >
              {choice.label}
            </button>
          ))}
        </div>
        {choices.length === 1 && (
          <p className="text-sm text-secondary">
            With no address added, the link opens only on this computer or through an SSH forward to it.
          </p>
        )}
      </fieldset>
      {requested && (
        <Checkbox
          label="I requested this pairing and reviewed its permissions"
          checked={confirmed}
          disabled={busy}
          onCheckedChange={(checked) => onConfirm?.(checked)}
          description="A local command requested this link. Cancel if you did not run it."
        />
      )}
      {scopes.length === 0 && (
        <p role="alert" className="text-sm text-danger">
          Select at least one permission.
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={!canCreate}>
          {busy ? "Creating…" : "Create link"}
        </Button>
      </div>
    </form>
  );
}

/** How a ticket's pairing stands: it waits, a device used it, or its time ran out. */
export type TicketState = "waiting" | "used" | "expired";

export function ticketState(ticket: PairingTicket, view: ClientAccessView): TicketState {
  if (view.pairings.some((pairing) => pairing.id === ticket.id))
    return view.now < ticket.expires ? "waiting" : "expired";
  return view.now < ticket.expires ? "used" : "expired";
}

/** A pairing's secret for the owner to hand to one device: the QR code and the link, or the code to type. */
export function Ticket({
  ticket,
  view,
  copied,
  onCopy,
  onDone,
}: {
  ticket: PairingTicket;
  view: ClientAccessView;
  /** Which of the two was copied last, for the button that says so. */
  copied: "link" | "code" | null;
  onCopy: (what: "link" | "code", text: string) => void;
  onDone: () => void;
}) {
  const t = useTranslation();
  const state = ticketState(ticket, view);
  if (state !== "waiting") {
    return (
      <div className="grid gap-4">
        <p role="status" className="text-sm">
          {state === "used"
            ? "A device used this link and is paired. The code no longer works."
            : "This link has expired and its code no longer works. Create a new one."}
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
        Open the link on the device, scan the code with it, or type the code on the pairing page of{" "}
        <span className="break-all">{ticket.address}</span>. It pairs one device, once, and expires{" "}
        {until(ticket.expires, view.now)}. Anyone who has it within that time can pair: share it only with your own
        device.
      </p>
      {ticket.qr ? (
        <svg
          role="img"
          aria-label="Pairing link. Scan to open on another device"
          viewBox={qrViewBox(ticket.qr)}
          shapeRendering="crispEdges"
          className="mx-auto size-56 rounded-panel"
        >
          <rect width="100%" height="100%" fill="#ffffff" />
          <path d={ticket.qr.path} fill="#000000" />
        </svg>
      ) : (
        <p className="text-sm text-secondary">This link is too long for a QR code. Copy it or type the code.</p>
      )}
      <div className="grid gap-1">
        <span className="text-sm font-medium">Pairing link</span>
        <code className="rounded-control bg-surface-muted px-2 py-1 text-xs break-all select-all">{ticket.link}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy("link", ticket.link)}>
            {copied === "link" ? t("Copied") : t("Copy link")}
          </Button>
        </div>
      </div>
      <div className="grid gap-1">
        <span className="text-sm font-medium">Pairing code</span>
        <code className="text-lg tracking-widest select-all">{ticket.code}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy("code", ticket.code)}>
            {copied === "code" ? t("Copied") : "Copy code only"}
          </Button>
        </div>
      </div>
      <ScopeBadges scopes={ticket.scopes} view={view} />
      <div className="flex justify-end">
        <Button variant="primary" onClick={onDone}>
          {t("Done")}
        </Button>
      </div>
    </div>
  );
}

/** The networks one question may open, each by this computer's address on it. */
export function NetworkChoice({
  addresses,
  chosen,
  busy,
  onChoose,
}: {
  addresses: NetworkAddressView[];
  chosen: string[];
  busy: boolean;
  onChoose: (network: string, checked: boolean) => void;
}) {
  return (
    <fieldset className="grid gap-2" disabled={busy}>
      <legend className="text-sm font-medium">Networks</legend>
      {addresses.map((address) => (
        <Checkbox
          key={address.origin}
          label={`${address.address} (${address.interface})`}
          description={
            address.software
              ? "A program made this adapter: for virtual machines, containers or a VPN."
              : "On this computer's own network hardware."
          }
          checked={chosen.includes(address.network)}
          disabled={busy}
          onCheckedChange={(checked) => onChoose(address.network, checked)}
        />
      ))}
    </fieldset>
  );
}

/** What a change that ends live connections does, and the two buttons that answer it. */
export function Confirm({
  children,
  ready = true,
  note,
  action,
  danger,
  busy,
  error,
  onConfirm,
  onCancel,
}: {
  /** What the owner chooses before they answer. */
  children?: ReactNode;
  /** Whether there is something to confirm. */
  ready?: boolean;
  note: string;
  action: string;
  danger: boolean;
  busy: boolean;
  error: string;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <div className="grid gap-4">
      {children}
      <p className="text-sm whitespace-pre-line">{note}</p>
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button variant={danger ? "danger-solid" : "primary"} disabled={busy || !ready} onClick={onConfirm}>
          {action}
        </Button>
      </div>
    </div>
  );
}
