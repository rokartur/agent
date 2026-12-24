// What the client access page says, apart from how it draws it: scopes as the pairing dialog offers them, the port
// and the times in words, and what a change that ends live connections tells the owner before it is made.
import type { ClientAccessView, ClientView, NetworkAddressView, QrCode, Scope, ScopeOption } from "./client-access-ipc";

export const MIN_PORT = 1024;
export const MAX_PORT = 65535;

/** The port a field's text names, or why it names none. */
export function parsePort(text: string): { port: number } | { error: string } {
  const trimmed = text.trim();
  if (!/^\d{1,5}$/.test(trimmed)) return { error: `A port is a number from ${MIN_PORT} to ${MAX_PORT}.` };
  const port = Number(trimmed);
  if (port < MIN_PORT || port > MAX_PORT) return { error: `Choose a port from ${MIN_PORT} to ${MAX_PORT}.` };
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

const UNITS: [number, string][] = [
  [24 * 60 * 60 * 1000, "day"],
  [60 * 60 * 1000, "hour"],
  [60 * 1000, "minute"],
];

/** A span in its largest whole unit: "3 days", "1 hour", "less than a minute". */
export function span(ms: number): string {
  for (const [size, name] of UNITS) {
    const count = Math.floor(ms / size);
    if (count >= 1) return `${count} ${name}${count === 1 ? "" : "s"}`;
  }
  return "less than a minute";
}

/** When something past happened: "just now", "5 minutes ago". */
export function since(at: number, now: number): string {
  return now - at < 60 * 1000 ? "just now" : `${span(now - at)} ago`;
}

/** When something to come happens: "in 4 minutes", "now" once it is due. */
export function until(at: number, now: number): string {
  return at <= now ? "now" : `in ${span(at - now)}`;
}

/** Whether a device is connected, or when it last was. */
export function clientStatus(client: ClientView, now: number): string {
  if (client.connected > 1) return `Connected now, ${client.connected} connections`;
  if (client.connected === 1) return "Connected now";
  return `Last used ${since(client.last_seen, now)}`;
}

/** What a paired device is called: the owner's name for it, else its own, else what it is. */
export function clientName(client: ClientView): string {
  return client.label || client.device || (client.kind ? `Unnamed ${client.kind}` : "Unnamed device");
}

/** The devices connected now. */
export function connectedDevices(view: ClientAccessView): number {
  return view.clients.filter((client) => client.connected > 0).length;
}

/** What a change that ends the live connections does to the devices connected now. */
export function disconnectNote(view: ClientAccessView): string {
  const devices = connectedDevices(view);
  if (devices === 0) return "No device is connected now.";
  return devices === 1 ? "1 connected device disconnects now." : `${devices} connected devices disconnect now.`;
}

/** What turning client access on or off does, for the dialog that asks first. */
export function switchNote(view: ClientAccessView, enable: boolean): string {
  if (enable) {
    const where = view.port ? ` on port ${view.port}` : "";
    return `Agent starts a server on this computer only (127.0.0.1)${where}. Nothing on your network reaches it until you route an address to it. Devices connect only after you pair them.`;
  }
  const network = view.network.enabled ? " Network access is turned off with it." : "";
  return `The server stops and its port closes.${network} ${disconnectNote(view)} Paired devices stay paired and connect again when you turn client access back on.`;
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
export function networkNote(view: ClientAccessView, addresses: NetworkAddressView[]): string {
  const where = (some: NetworkAddressView[]) =>
    some.map((address) => `${address.address} (${address.interface})`).join(" and ");
  const who = addresses.every((address) => address.software)
    ? "Everything on that network can then reach the port and its pairing page: virtual machines and containers, or the other devices of a VPN."
    : "Every device on the same network can then reach the port and its pairing page, also those of guests and strangers.";
  const ranges = addresses.filter((address) => !address.router);
  return [
    addresses.length === 0
      ? `Choose the networks on which Agent opens port ${view.port}.`
      : `Agent opens port ${view.port} on ${where(addresses)}. ${who} Only a device you pair gets further.`,
    "It is plain HTTP. Others on the network can read what passes: your sessions, your prompts and the key that keeps the device paired, which lets them act as that device there until you revoke it. Do this only on a network you trust. Elsewhere, use Tailscale HTTPS or an SSH forward.",
    ranges.length === 0
      ? "Agent knows a network again by its address range and its router. On any other the port stays closed until you allow that one too."
      : `Agent sees no router on ${where(ranges)}, so it knows that network by its address range alone. The port also opens on another one without a router that has the same range.`,
    `The server restarts. ${disconnectNote(view)}`,
  ].join("\n\n");
}

/** What closing the port on the local network does. */
export function networkOffNote(view: ClientAccessView): string {
  return `The port closes on the network and what devices have open there ends at once. The server restarts on this computer only. ${disconnectNote(view)}\n\nDevices paired over the network stay in the list, but cannot connect while this is off.`;
}

/** What moving the listener to `port` does. */
export function portNote(view: ClientAccessView, port: number): string {
  if (!view.running) return `Client access will listen on port ${port} when you turn it on.`;
  return `The server restarts on port ${port}. ${disconnectNote(view)} A forward or proxy that points at port ${view.port} has to point at ${port} afterwards.${view.network.enabled ? " Devices on your network open the new port too." : ""}`;
}

/** What removing a declared address does. */
export function removeAddressNote(view: ClientAccessView, origin: string): string {
  const waiting = view.pairings.filter((pairing) => pairing.address === origin).length;
  const links =
    waiting === 0
      ? ""
      : waiting === 1
        ? " Its 1 waiting pairing link is cancelled."
        : ` Its ${waiting} waiting pairing links are cancelled.`;
  return `Requests to ${origin} are refused from now on.${links} ${disconnectNote(view)} Devices paired through it stay paired and work through any other address.`;
}

/** An SSH forward the owner may run on another computer of theirs. Shown to copy; Agent never runs it. */
export function sshForward(port: number): string {
  return `ssh -N -L ${port}:127.0.0.1:${port} <user>@<this-computer>`;
}

/** The addresses a pairing link may open: this computer's own first, the declared ones, then the local network's. */
export function linkAddresses(view: ClientAccessView): { value: string; label: string }[] {
  return [
    { value: "", label: `This computer only (${view.local})` },
    ...view.addresses.map((address) => ({ value: address.origin, label: address.origin })),
    ...view.network.addresses
      .filter((address) => address.listening)
      .map((address) => ({ value: address.origin, label: `${address.origin} (local network, not encrypted)` })),
  ];
}

/** The square a QR code is drawn in. */
export function qrViewBox(qr: QrCode): string {
  return `0 0 ${qr.size} ${qr.size}`;
}
