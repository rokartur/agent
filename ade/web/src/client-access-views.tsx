// The parts of Settings → Sharing & access, each drawn from what it is given: the table of clients and what a row
// opens, the rows of this computer's server with its networks, addresses and port, and a pairing's code, link and
// QR code. `client-access-settings.tsx` holds their state and calls the app; `client-access-views.test.tsx` reads
// them. The table is adapted from T3 Code, apps/web/src/components/settings/AccessClientsSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import type {
  ClientAccessView,
  ClientView,
  NetworkAddressView,
  PairingTicket,
  PairingView,
  Scope,
} from "./client-access-ipc";
import { clientIcon, linkAddresses, qrViewBox, scopeTitles, since, sshForward, until } from "./client-access-model";
import type { AccessComputer, DeviceRow } from "./device-access";
import { DialogFooter } from "./dialog-footer";
import { StatusDot } from "./environment-row";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { accessTitle } from "./linked-hosts-model";
import { PanelText } from "./panel-text";
import { SettingsRow } from "./settings-layout";

const COLUMNS = "grid grid-cols-[minmax(0,1fr)_minmax(0,1fr)] sm:grid-cols-[18rem_minmax(0,1fr)]";

/** How the table's rows divide: one computer as in T3, several with a column each that scrolls sideways. */
const columnsOf = (computers: number) =>
  computers === 1
    ? { className: COLUMNS }
    : {
        className: "grid",
        style: {
          gridTemplateColumns: `minmax(11rem, 18rem) repeat(${computers}, minmax(7rem, 1fr))`,
          minWidth: `${11 + 7 * computers}rem`,
        },
      };

/** Every client once: this window, the paired devices and apps with when each computer saw them, and the pairing
 * links that wait. A computer whose devices are not known has no column: `hiddenNotes` names it. */
export function ClientsTable({
  view,
  computers,
  rows,
  onDevice,
  onPairing,
}: {
  view: ClientAccessView;
  /** This computer first, then the linked ones. */
  computers: readonly AccessComputer[];
  rows: readonly DeviceRow[];
  onDevice: (row: DeviceRow) => void;
  onPairing: (pairing: PairingView) => void;
}) {
  const t = useTranslation();
  const grouped = view.pairings.length > 0;
  const shown = computers.filter(({ state }) => state === "ready" || state === "pending");
  const columns = columnsOf(shown.length);
  const cells = (row: DeviceRow) =>
    shown.map((computer) => {
      if (computer.state === "pending") return "…";
      const devices = row.places.find((place) => place.computer === computer)?.devices;
      if (!devices) return <NoAccess />;
      if (devices.some(({ connected }) => connected > 0)) return <Now />;
      return since(Math.max(...devices.map(({ last_seen }) => last_seen)), computer.now, t);
    });
  const heading = (title: string) =>
    grouped && (
      <p className="border-b border-border/50 bg-surface-muted/20 px-3 py-1.5 text-xs font-medium text-muted sm:px-4">
        {title}
      </p>
    );
  return (
    <div role="group" aria-label={t("Clients")} className="overflow-x-auto text-xs">
      <div
        style={columns.style}
        className={`${columns.className} h-10 items-center border-b border-border/50 font-medium`}
      >
        <span className="px-3 sm:px-4">{t("Client")}</span>
        {shown.map((computer) => (
          <span key={computer.link} className="flex min-w-0 items-center gap-1.5 px-3">
            <Icon name="monitor" className="size-3.5 shrink-0 text-muted" />
            <span className="truncate">{computer.name}</span>
          </span>
        ))}
      </div>
      {heading(t("Devices"))}
      <div className="divide-y divide-border/50">
        <ClientLine
          columns={columns}
          icon="monitor"
          name="Agent"
          detail={t("This device")}
          states={shown.map(({ link }) => (link === null ? <Now /> : <NoAccess />))}
        />
        {rows.map((row) => {
          const client = view.clients.find(({ id }) => id === row.places[0]!.devices[0]!.id);
          return (
            <ClientLine
              key={row.key}
              columns={columns}
              icon={clientIcon(row)}
              name={row.name}
              detail={
                client?.level
                  ? t(accessTitle(client.level))
                  : row.device && row.device !== row.name
                    ? row.device
                    : client && t("Paired {when}", { when: since(client.created, view.now, t) })
              }
              states={cells(row)}
              onOpen={() => onDevice(row)}
            />
          );
        })}
      </div>
      {grouped && (
        <>
          <div className="border-t border-border/50">{heading(t("Pairing links"))}</div>
          <div className="divide-y divide-border/50">
            {view.pairings.map((pairing) => (
              <ClientLine
                key={pairing.id}
                columns={columns}
                icon="link"
                name={pairing.label || t("Pairing link")}
                detail={t("Waiting")}
                states={[t("Expires {when}", { when: until(pairing.expires, view.now, t) })]}
                onOpen={() => onPairing(pairing)}
              />
            ))}
          </div>
        </>
      )}
    </div>
  );
}

function Now() {
  const t = useTranslation();
  return (
    <span className="inline-flex items-center gap-1.5 font-medium text-foreground">
      <StatusDot tone="success" />
      {t("Now")}
    </span>
  );
}

/** No access on that computer. */
function NoAccess() {
  const t = useTranslation();
  return (
    <span role="img" aria-label={t("No access")}>
      –
    </span>
  );
}

function ClientLine({
  columns,
  icon,
  name,
  detail,
  states,
  onOpen,
}: {
  columns: ReturnType<typeof columnsOf>;
  icon: IconName;
  name: string;
  detail?: string;
  /** What each computer's column says. */
  states: readonly ReactNode[];
  onOpen?: () => void;
}) {
  const text = (
    <>
      <Icon name={icon} className="size-4 shrink-0 text-muted" />
      <span className="min-w-0 flex-1">
        <span className="block truncate text-sm font-medium">{name}</span>
        <span className="block truncate text-muted">{detail}</span>
      </span>
    </>
  );
  const cell = "flex min-w-0 items-center gap-2.5 px-3 py-2 text-left sm:px-4";
  return (
    <div
      style={columns.style}
      className={`${columns.className} relative items-center ${onOpen ? "hover:bg-surface-muted/50" : ""}`}
    >
      {onOpen ? (
        <button
          type="button"
          aria-haspopup="dialog"
          // The button's own area covers the row, so a click anywhere on it opens the client.
          className={`${cell} outline-none after:absolute after:inset-0 focus-visible:after:outline-2 focus-visible:after:-outline-offset-2 focus-visible:after:outline-accent`}
          onClick={onOpen}
        >
          {text}
        </button>
      ) : (
        <div className={cell}>{text}</div>
      )}
      {states.map((state, index) => (
        <div key={index} className="px-3 text-muted">
          {state}
        </div>
      ))}
    </div>
  );
}

function Facts({ rows }: { rows: readonly (readonly [string, ReactNode])[] }) {
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
      {rows.map(([name, value]) => (
        <div key={name} className="contents">
          <dt className="text-secondary">{name}</dt>
          <dd className="break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

const access = (view: ClientAccessView, of: { level?: ClientView["level"]; scopes: readonly string[] }) =>
  of.level ? [accessTitle(of.level)] : scopeTitles(of.scopes, view.scopes);

/** What a client's row opens: what it may do, when it was used, its name and Revoke. */
export function ClientDetails({
  client,
  view,
  busy,
  error,
  onRename,
  onRevoke,
}: {
  client: ClientView;
  view: ClientAccessView;
  busy: boolean;
  error: string;
  onRename: (name: string) => void;
  onRevoke: () => void;
}) {
  const t = useTranslation();
  const [name, setName] = useState(client.label);
  const when = until(client.expires, view.now, t);
  return (
    <div className="grid gap-4">
      <form
        className="flex items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          onRename(name.trim());
        }}
      >
        <Input
          label={t("Name")}
          maxLength={80}
          className="min-w-0 flex-1"
          placeholder={client.device}
          value={name}
          disabled={busy || view.locked}
          onChange={(event) => setName(event.target.value)}
        />
        <Button type="submit" variant="secondary" disabled={busy || view.locked || name.trim() === client.label}>
          {t("Rename")}
        </Button>
      </form>
      <Facts
        rows={[
          [
            t("Last used"),
            client.connected > 1
              ? t("Now, {count} connections", { count: client.connected })
              : client.connected
                ? t("Now")
                : since(client.last_seen, view.now, t),
          ],
          [t("Paired"), `${since(client.created, view.now, t)}${client.via ? ` · ${client.via}` : ""}`],
          ...(client.device ? [[t("Device"), client.device] as const] : []),
          [
            t("Permissions"),
            access(view, client)
              .map((title) => t(title))
              .join(", "),
          ],
          [
            t("Access ends"),
            client.level ? t("{when}, used or not", { when }) : t("{when} unless it is used before", { when }),
          ],
        ]}
      />
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <DialogFooter>
        <Button variant="danger" disabled={busy || view.locked} onClick={onRevoke}>
          {t("Revoke")}
        </Button>
      </DialogFooter>
    </div>
  );
}

/** What a waiting pairing link's row opens. Its code is not here: `onShow` asks the app for it again. */
export function PairingDetails({
  pairing,
  view,
  busy,
  error,
  onShow,
  onRevoke,
}: {
  pairing: PairingView;
  view: ClientAccessView;
  busy: boolean;
  error: string;
  onShow: () => void;
  onRevoke: () => void;
}) {
  const t = useTranslation();
  return (
    <div className="grid gap-4">
      <Facts
        rows={[
          [t("Opens"), pairing.address],
          [t("Created"), since(pairing.created, view.now, t)],
          [t("Expires"), until(pairing.expires, view.now, t)],
          [
            t("Permissions"),
            access(view, pairing)
              .map((title) => t(title))
              .join(", "),
          ],
        ]}
      />
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <DialogFooter>
        <Button variant="danger" disabled={busy || view.locked} onClick={onRevoke}>
          {t("Revoke")}
        </Button>
        {!pairing.kind && (
          <Button variant="primary" disabled={busy} onClick={onShow}>
            {t("Show link")}
          </Button>
        )}
      </DialogFooter>
    </div>
  );
}

/** The switch, what it does, and where the server listens while it is on. */
export function AccessRow({
  view,
  busy,
  onToggle,
}: {
  view: ClientAccessView;
  busy: boolean;
  onToggle: (enabled: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <SettingsRow
      id="client-access"
      title={t("Client access")}
      description={
        view.running
          ? t("Devices you pair can reach this computer's threads at {address}.", { address: view.local })
          : t("Lets devices you pair reach this computer's threads. Off, nothing listens.")
      }
      status={
        view.problem ? (
          <span role="alert" className="text-danger">
            <PanelText text={view.problem} session="" />
          </span>
        ) : view.restricted ? (
          <PanelText text={view.restricted} session="" />
        ) : (
          view.running &&
          !view.mobile &&
          t("This build has no mobile client: a paired device's browser gets the pairing page only.")
        )
      }
      control={
        <Switch
          aria-label={t("Client access")}
          checked={view.enabled}
          disabled={busy || view.locked}
          onCheckedChange={(enabled) => onToggle(enabled)}
        />
      }
    />
  );
}

/** Network access: the switch, this computer's addresses on its networks, and what each does now. */
export function NetworkRow({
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
    <SettingsRow
      id="network-access"
      title={t("Network access")}
      description={
        enabled
          ? t("Devices on the networks you allowed can connect, over plain HTTP that others there can read.")
          : t("Only this machine can connect.")
      }
      status={
        problem ? (
          <span role="alert" className="text-danger">
            {problem}
          </span>
        ) : away ? (
          t(
            "This computer is not on a network you allowed, so the port is closed to every network. It opens again by itself when the computer is back.",
          )
        ) : (
          !enabled &&
          view.running &&
          addresses.length === 0 &&
          t(
            "This computer has no address on a private network now. Public addresses, your tailnet and most VPNs are left out.",
          )
        )
      }
      control={
        <Switch
          aria-label={t("Network access")}
          checked={enabled}
          disabled={busy || view.locked || (!enabled && (!view.running || addresses.length === 0))}
          onCheckedChange={(on) => onToggle(on)}
        />
      }
    >
      {enabled && addresses.length > 0 && (
        <ul aria-label={t("Network addresses")} className="grid gap-1 text-xs">
          {addresses.map((address) => (
            <li key={address.origin} className="flex min-h-7 flex-wrap items-center gap-2">
              <StatusDot tone={address.listening ? "success" : "neutral"} />
              <code className="break-all select-all">{address.listening ? address.origin : address.address}</code>
              <span className="min-w-0 flex-1 text-muted">
                {[
                  address.interface,
                  address.software && t("made by a program"),
                  address.listening ? t("not encrypted") : t("closed"),
                ]
                  .filter(Boolean)
                  .join(" · ")}
              </span>
              {address.listening && (
                <Button size="sm" variant="ghost" onClick={() => onCopy(address.origin)}>
                  {t("Copy")}
                </Button>
              )}
              {!address.allowed && (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy || view.locked || !view.running}
                  aria-label={t("Allow the network of {address}", { address: address.address })}
                  onClick={() => onAllow(address)}
                >
                  {t("Allow this network")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </SettingsRow>
  );
}

/** The listener's port. A change is asked about first, because a running server restarts. */
export function PortRow({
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
  const t = useTranslation();
  return (
    <SettingsRow
      id="client-access-port"
      title={t("Port")}
      description={
        view.port
          ? t("Kept between starts, so a forward or proxy you set up keeps working.")
          : t("The system picks a free port the first time. It is kept from then on.")
      }
      control={
        <form
          className="flex items-start gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            onSubmit();
          }}
        >
          <Input
            label={t("Port")}
            hideLabel
            inputMode="numeric"
            className="w-32"
            placeholder={view.port ? String(view.port) : t("Automatic")}
            error={error || undefined}
            value={text}
            disabled={busy || view.locked}
            onChange={(event) => onText(event.target.value)}
          />
          {text.trim() && (
            <Button type="submit" variant="secondary" disabled={busy || view.locked}>
              {t("Change")}
            </Button>
          )}
        </form>
      }
    />
  );
}

/** The addresses devices reach this computer under, and how to route one to the port. */
export function AddressesRow({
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
  onSuggest: () => void;
  onRemove: (origin: string) => void;
  onCopy: (text: string) => void;
}) {
  const t = useTranslation();
  const locked = busy || view.locked;
  return (
    <SettingsRow
      id="reachable-at"
      title={t("Reachable at")}
      description={t(
        "Route an address you control to the port, such as a Tailscale HTTPS name, then add it here. Agent answers under no other name, runs no command and starts no tunnel for you.",
      )}
      control={
        <Button size="sm" variant="secondary" disabled={locked || !!text.trim()} onClick={onSuggest}>
          {t("Find Tailscale address")}
        </Button>
      }
    >
      <div className="grid gap-2 text-xs">
        {view.addresses.length > 0 && (
          <ul aria-label={t("Addresses")} className="grid gap-1">
            {view.addresses.map((address) => (
              <li key={address.origin} className="flex min-h-7 flex-wrap items-center gap-2">
                <code className="min-w-0 flex-1 break-all select-all">{address.origin}</code>
                {!address.https && (
                  <span
                    className="text-warning"
                    title={t("Not encrypted on the way: use it only inside a network you trust.")}
                  >
                    {t("Not encrypted")}
                  </span>
                )}
                <Button size="sm" variant="ghost" onClick={() => onCopy(address.origin)}>
                  {t("Copy")}
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={locked}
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
          className="flex items-center gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            onAdd();
          }}
        >
          <div className="min-w-0 flex-1">
            <Input
              label={t("Address")}
              hideLabel
              placeholder="https://my-computer.example.ts.net"
              value={text}
              disabled={locked}
              onChange={(event) => onText(event.target.value)}
            />
          </div>
          <Button type="submit" variant="secondary" disabled={locked || !text.trim()}>
            {t("Add")}
          </Button>
        </form>
        {view.port > 0 && (
          <details className="text-muted">
            <summary className="cursor-pointer">{t("How to route an address to this computer")}</summary>
            <ul className="mt-2 grid list-disc gap-2 pl-5">
              <li>
                {t(
                  "Tailscale HTTPS: serve {local} on this computer's tailnet name with Tailscale Serve, then add that https:// name here. Keep it inside your tailnet: do not use Funnel.",
                  { local: view.local },
                )}
              </li>
              <li>
                {t(
                  "SSH from another computer of yours: run this command there and open {local} on it. This needs no address here.",
                  { local: view.local },
                )}{" "}
                <code className="break-all select-all">{sshForward(view.port)}</code>{" "}
                <Button size="sm" variant="ghost" onClick={() => onCopy(sshForward(view.port))}>
                  {t("Copy command")}
                </Button>
              </li>
            </ul>
          </details>
        )}
      </div>
    </SettingsRow>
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
  const choices = linkAddresses(view, t).filter(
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
        label={t("Client label (optional)")}
        placeholder={t("e.g. Living room iPad")}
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
          label={t("Allow this device to read threads and run shell commands as your user")}
          description={t("A shell can change files and run programs on this computer. Only pair a device you control.")}
        />
      ) : (
        <fieldset className="grid gap-2" disabled={busy}>
          <div className="flex items-center gap-2">
            <div className="min-w-0 flex-1">
              <legend className="text-sm font-medium">{t("Permissions")}</legend>
              <p className="text-xs text-secondary">{t("Limit what the paired client can do.")}</p>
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
              label={t(option.title)}
              description={[t(option.description), option.required && t("Every client has it.")]
                .filter(Boolean)
                .join(" ")}
              checked={option.required || scopes.includes(option.scope)}
              disabled={option.required}
              onCheckedChange={(checked) => onScope(option.scope, checked)}
            />
          ))}
          <p className="text-xs text-secondary">
            {t(
              "Permissions are fixed when the device pairs. To change them later, revoke the device and pair it again.",
            )}
          </p>
        </fieldset>
      )}
      <fieldset className="grid gap-2" disabled={busy}>
        <legend className="text-sm font-medium">{t("Reach this machine via")}</legend>
        <div role="radiogroup" aria-label={t("Reach this machine via")} className="flex flex-col gap-1">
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
          <p className="text-xs text-secondary">
            {t("With no address added, the link opens only on this computer or through an SSH forward to it.")}
          </p>
        )}
      </fieldset>
      {requested && (
        <Checkbox
          label={t("I requested this pairing and reviewed its permissions")}
          checked={confirmed}
          disabled={busy}
          onCheckedChange={(checked) => onConfirm?.(checked)}
          description={t("A local command requested this link. Cancel if you did not run it.")}
        />
      )}
      {scopes.length === 0 && (
        <p role="alert" className="text-sm text-danger">
          {t("Select at least one permission.")}
        </p>
      )}
      {error && (
        <p role="alert" className="text-sm break-words text-danger">
          {error}
        </p>
      )}
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={!canCreate}>
          {busy ? t("Creating…") : t("Create link")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** How a ticket's pairing stands: it waits, a device used it, or its time ran out. */
type TicketState = "waiting" | "used" | "expired";

function ticketState(ticket: PairingTicket, view: ClientAccessView): TicketState {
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
  const done = (
    <DialogFooter>
      <Button variant="primary" onClick={onDone}>
        {t("Done")}
      </Button>
    </DialogFooter>
  );
  if (state !== "waiting") {
    return (
      <div className="grid gap-4">
        <p role="status" className="text-sm">
          {state === "used"
            ? t("A device used this link and is paired. The code no longer works.")
            : t("This link has expired and its code no longer works. Create a new one.")}
        </p>
        {done}
      </div>
    );
  }
  return (
    <div className="grid gap-4">
      <p className="text-sm break-words text-secondary">
        {t(
          "Open the link on the device, scan the code with it, or type the code on the pairing page of {address}. It pairs one device, once, and expires {when}. Anyone who has it within that time can pair: share it only with your own device.",
          { address: ticket.address, when: until(ticket.expires, view.now, t) },
        )}
      </p>
      {ticket.qr ? (
        <svg
          role="img"
          aria-label={t("Pairing link. Scan to open on another device")}
          viewBox={qrViewBox(ticket.qr)}
          shapeRendering="crispEdges"
          className="mx-auto size-56 rounded-panel"
        >
          <rect width="100%" height="100%" fill="#ffffff" />
          <path d={ticket.qr.path} fill="#000000" />
        </svg>
      ) : (
        <p className="text-sm text-secondary">{t("This link is too long for a QR code. Copy it or type the code.")}</p>
      )}
      <div className="grid gap-1">
        <span className="text-sm font-medium">{t("Pairing link")}</span>
        <code className="rounded-control bg-surface-muted px-2 py-1 text-xs break-all select-all">{ticket.link}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy("link", ticket.link)}>
            {copied === "link" ? t("Copied") : t("Copy link")}
          </Button>
        </div>
      </div>
      <div className="grid gap-1">
        <span className="text-sm font-medium">{t("Pairing code")}</span>
        <code className="text-lg tracking-widest select-all">{ticket.code}</code>
        <div>
          <Button size="sm" variant="secondary" onClick={() => onCopy("code", ticket.code)}>
            {copied === "code" ? t("Copied") : t("Copy code")}
          </Button>
        </div>
      </div>
      <span className="flex flex-wrap gap-1">
        {scopeTitles(ticket.scopes, view.scopes).map((title) => (
          <Badge key={title} tone="neutral" size="sm">
            {t(title)}
          </Badge>
        ))}
      </span>
      {done}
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
  const t = useTranslation();
  return (
    <fieldset className="grid gap-2" disabled={busy}>
      <legend className="text-sm font-medium">{t("Networks")}</legend>
      {addresses.map((address) => (
        <Checkbox
          key={address.origin}
          label={`${address.address} (${address.interface})`}
          description={
            address.software
              ? t("A program made this adapter: for virtual machines, containers or a VPN.")
              : t("On this computer's own network hardware.")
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
      <DialogFooter>
        <Button variant="secondary" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button variant={danger ? "danger-solid" : "primary"} disabled={busy || !ready} onClick={onConfirm}>
          {action}
        </Button>
      </DialogFooter>
    </div>
  );
}
