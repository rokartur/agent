// What the client access page says, apart from how it draws it: scopes as the pairing dialog offers them, the port
// and the times in words, and what a change that ends live connections tells the owner before it is made.
import type { IconName } from "../icons";
import type { ClientAccessView, ClientView, NetworkAddressView, QrCode, Scope, ScopeOption } from "./client-access-ipc";
import type { Translate } from "./internationalization";

export const MIN_PORT = 1024;
export const MAX_PORT = 65535;

/** The port a field's text names, or why it names none. */
export function parsePort(text: string, t: Translate): { port: number } | { error: string } {
  const trimmed = text.trim();
  const port = Number(trimmed);
  if (!/^\d{1,5}$/.test(trimmed) || port < MIN_PORT || port > MAX_PORT)
    return { error: t("Enter a port from {min} to {max}.", { min: MIN_PORT, max: MAX_PORT }) };
  return { port };
}

/** The scopes the two buttons of the pairing dialog choose: what Agent suggests, or everything that changes nothing. */
export function presetScopes(options: ScopeOption[], preset: "standard" | "read"): Scope[] {
  return options
    .filter((option) => option.required || (preset === "standard" ? option.preset : option.scope.endsWith(":read")))
    .map((option) => option.scope);
}

/** `selected` with `scope` checked or not, in the dialog's order. A scope every client has cannot be taken out. */
export function toggleScope(selected: Scope[], scope: Scope, checked: boolean, options: ScopeOption[]): Scope[] {
  return options
    .filter((option) => option.required || (option.scope === scope ? checked : selected.includes(option.scope)))
    .map((option) => option.scope);
}

/** A device's scopes in the dialog's words. A name this version does not know grants nothing and is shown as it is. */
export function scopeTitles(scopes: readonly string[], options: ScopeOption[]): string[] {
  return scopes.map((name) => options.find((option) => option.scope === name)?.title ?? name);
}

const MINUTE = 60 * 1000;

/** When something past happened: "just now", "5m ago". */
export function since(at: number, now: number, t: Translate): string {
  const minutes = Math.floor((now - at) / MINUTE);
  if (minutes < 1) return t("just now");
  if (minutes < 60) return t("{count}m ago", { count: minutes });
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? t("{count}h ago", { count: hours }) : t("{count}d ago", { count: Math.floor(hours / 24) });
}

/** When something to come happens: "in 4m", "now" once it is due. */
export function until(at: number, now: number, t: Translate): string {
  const minutes = Math.ceil((at - now) / MINUTE);
  if (minutes < 1) return t("now");
  if (minutes < 60) return t("in {count}m", { count: minutes });
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? t("in {count}h", { count: hours }) : t("in {count}d", { count: Math.floor(hours / 24) });
}

/** What a paired device is called: the owner's name for it, else its own, else what it is. */
export function clientName(client: Pick<ClientView, "label" | "device" | "kind">, t: Translate): string {
  return client.label || client.device || (client.kind === "agent" ? t("Unnamed app") : t("Unnamed device"));
}

/** T3 Code's icon for a client, by the name `deviceLabel` or the pairing page gave the device. */
export function clientIcon({ kind, device }: Pick<ClientView, "kind" | "device">): IconName {
  if (kind === "agent") return "bot";
  if (kind === "link") return "monitor";
  if (/iPad|tablet/i.test(device)) return "tablet";
  if (/phone|android/i.test(device)) return "smartphone";
  if (/\b(Mac|Windows|Chromebook|Linux)\b/.test(device)) return "monitor";
  return "globe";
}

const sentences = (...parts: string[]) => parts.filter(Boolean).join(" ");

/** What a change that ends the live connections does to the devices connected now. */
function disconnectNote(view: ClientAccessView, t: Translate): string {
  const devices = view.clients.filter((client) => client.connected > 0).length;
  if (devices === 0) return t("No device is connected now.");
  return t("Connected devices that disconnect now: {count}.", { count: devices });
}

/** What turning client access on or off does, for the dialog that asks first. */
export function switchNote(view: ClientAccessView, enable: boolean, t: Translate): string {
  if (enable)
    return t(
      "Agent starts a server on this computer only (127.0.0.1). Nothing on your network reaches it until you route an address to it. Devices connect only after you pair them.",
    );
  return sentences(
    t("The server stops and its port closes."),
    view.network.enabled ? t("Network access is turned off with it.") : "",
    disconnectNote(view, t),
    t("Paired devices stay paired and connect again when you turn client access back on."),
  );
}

/** The networks the question about `offered` starts with: the only one there is, or the only one on this computer's own
 * hardware. Between several the owner chooses, as one of them may be a VPN or a network of someone else. */
export function suggestedNetworks(offered: NetworkAddressView[]): string[] {
  const names = (addresses: NetworkAddressView[]) => [...new Set(addresses.map((address) => address.network))];
  const hardware = names(offered.filter((address) => !address.software));
  const all = names(offered);
  return hardware.length === 1 ? hardware : all.length === 1 ? all : [];
}

/** What letting the devices of these networks in means, in the order the owner has to weigh it. */
export function networkNote(view: ClientAccessView, addresses: NetworkAddressView[], t: Translate): string {
  const where = (some: NetworkAddressView[]) =>
    some.map((address) => `${address.address} (${address.interface})`).join(", ");
  const ranges = addresses.filter((address) => !address.router);
  return [
    addresses.length === 0
      ? t("Choose the networks on which Agent opens port {port}.", { port: view.port })
      : sentences(
          t("Agent opens port {port} on {networks}.", { port: view.port, networks: where(addresses) }),
          addresses.every((address) => address.software)
            ? t(
                "Everything on that network can then reach the port and its pairing page: virtual machines and containers, or the other devices of a VPN.",
              )
            : t(
                "Every device on the same network can then reach the port and its pairing page, also those of guests and strangers.",
              ),
          t("Only a device you pair gets further."),
        ),
    t(
      "It is plain HTTP. Others on the network can read what passes: your threads, your prompts and the key that keeps the device paired, which lets them act as that device there until you revoke it. Do this only on a network you trust. Elsewhere, use Tailscale HTTPS or an SSH forward.",
    ),
    ranges.length === 0
      ? t(
          "Agent knows a network again by its address range and its router. On any other the port stays closed until you allow that one too.",
        )
      : t(
          "Agent sees no router on {networks}, so it knows that network by its address range alone. The port also opens on another one without a router that has the same range.",
          { networks: where(ranges) },
        ),
    sentences(t("The server restarts."), disconnectNote(view, t)),
  ].join("\n\n");
}

/** What closing the port on the local network does. */
export function networkOffNote(view: ClientAccessView, t: Translate): string {
  return [
    sentences(
      t(
        "The port closes on the network and what devices have open there ends at once. The server restarts on this computer only.",
      ),
      disconnectNote(view, t),
    ),
    t("Devices paired over the network stay in the list, but cannot connect while this is off."),
  ].join("\n\n");
}

/** What moving the running listener to `port` does. */
export function portNote(view: ClientAccessView, port: number, t: Translate): string {
  return sentences(
    t("The server restarts on port {port}.", { port }),
    disconnectNote(view, t),
    t("A forward or proxy that points at port {old} has to point at {port} afterwards.", { old: view.port, port }),
    view.network.enabled ? t("Devices on your network open the new port too.") : "",
  );
}

/** What removing a declared address does. */
export function removeAddressNote(view: ClientAccessView, origin: string, t: Translate): string {
  const waiting = view.pairings.filter((pairing) => pairing.address === origin).length;
  return sentences(
    t("Requests to {address} are refused from now on.", { address: origin }),
    waiting ? t("Waiting pairing links cancelled with it: {count}.", { count: waiting }) : "",
    disconnectNote(view, t),
    t("Devices paired through it stay paired and work through any other address."),
  );
}

/** An SSH forward the owner may run on another computer of theirs. Shown to copy; Agent never runs it. */
export function sshForward(port: number): string {
  return `ssh -N -L ${port}:127.0.0.1:${port} <user>@<this-computer>`;
}

/** The addresses a pairing link may open: this computer's own first, the declared ones, then the local network's. */
export function linkAddresses(view: ClientAccessView, t: Translate): { value: string; label: string }[] {
  return [
    { value: "", label: t("This computer only ({address})", { address: view.local }) },
    ...view.addresses.map((address) => ({ value: address.origin, label: address.origin })),
    ...view.network.addresses
      .filter((address) => address.listening)
      .map((address) => ({
        value: address.origin,
        label: t("{address} (local network, not encrypted)", { address: address.origin }),
      })),
  ];
}

/** The square a QR code is drawn in. */
export function qrViewBox(qr: QrCode): string {
  return `0 0 ${qr.size} ${qr.size}`;
}
