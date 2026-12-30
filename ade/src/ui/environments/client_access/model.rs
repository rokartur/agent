//! What the client access page says, apart from how it draws it (`client-access-model.ts`): scopes as the pairing dialog
//! offers them, the port and the times in words, and what a change that ends live connections tells the owner before it
//! is made.

use ade_host::client_access::{ClientAccessView, ClientView, NetworkAddressView, PairingTicket, QrCode, Scope, ScopeOption};

use crate::ui::environments::linked::plural;

const PORTS: std::ops::RangeInclusive<u32> = 1024..=65535;

/// The port a field's text names, or why it names none.
pub fn parse_port(text: &str) -> Result<u16, String> {
    let text = text.trim();
    let (first, last) = (PORTS.start(), PORTS.end());
    let port = Some(text).filter(|text| (1..=5).contains(&text.len()) && text.bytes().all(|digit| digit.is_ascii_digit())).and_then(|text| text.parse::<u32>().ok());
    let port = port.ok_or_else(|| format!("A port is a number from {first} to {last}."))?;
    if PORTS.contains(&port) { Ok(port as u16) } else { Err(format!("Choose a port from {first} to {last}.")) }
}

/// The two buttons of the pairing dialog: what Agent suggests, or everything that changes nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Standard,
    Read,
}

pub fn preset_scopes(options: &[ScopeOption], preset: Preset) -> Vec<Scope> {
    let suits = |option: &&ScopeOption| option.required || if preset == Preset::Standard { option.preset } else { option.scope.name().ends_with(":read") };
    options.iter().filter(suits).map(|option| option.scope).collect()
}

/// `selected` with `scope` checked or not, in the dialog's order. A scope every client has cannot be taken out.
pub fn toggle_scope(selected: &[Scope], scope: Scope, checked: bool, options: &[ScopeOption]) -> Vec<Scope> {
    let kept = |option: &&ScopeOption| option.required || if option.scope == scope { checked } else { selected.contains(&option.scope) };
    options.iter().filter(kept).map(|option| option.scope).collect()
}

/// A scope in the dialog's words. A name this version does not know grants nothing and is shown as it is.
pub fn scope_title(name: &str, options: &[ScopeOption]) -> String {
    options.iter().find(|option| option.scope.name() == name).map_or_else(|| name.to_string(), |option| option.title.clone())
}

/// A span in its largest whole unit: "3 days", "1 hour", "less than a minute".
pub fn span(ms: u64) -> String {
    const MINUTE: u64 = 60_000;
    let unit = [(24 * 60 * MINUTE, "day"), (60 * MINUTE, "hour"), (MINUTE, "minute")].into_iter().find(|(size, _)| ms >= *size);
    unit.map_or("less than a minute".into(), |(size, name)| plural(ms / size, name))
}

/// When something past happened: "just now", "5 minutes ago".
pub fn since(at: u64, now: u64) -> String {
    let gone = now.saturating_sub(at);
    if gone < 60_000 { "just now".into() } else { format!("{} ago", span(gone)) }
}

/// When something to come happens: "in 4 minutes", "now" once it is due.
pub fn until(at: u64, now: u64) -> String {
    if at <= now { "now".into() } else { format!("in {}", span(at - now)) }
}

/// Whether a device is connected, or when it last was.
pub fn client_status(client: &ClientView, now: u64) -> String {
    match client.connected {
        0 => format!("Last used {}", since(client.last_seen, now)),
        1 => "Connected now".into(),
        connections => format!("Connected now, {connections} connections"),
    }
}

/// What a paired device is called: the owner's name for it, else its own, else what it is.
pub fn client_name(client: &ClientView) -> String {
    let named = [&client.label, &client.device].into_iter().find(|name| !name.is_empty()).cloned();
    named.unwrap_or_else(|| format!("Unnamed {}", if client.kind.is_empty() { "device" } else { &client.kind }))
}

/// What a change that ends the live connections does to the devices connected now, each counted once.
pub fn disconnect_note(view: &ClientAccessView) -> String {
    match view.clients.iter().filter(|client| client.connected > 0).count() {
        0 => "No device is connected now.".into(),
        1 => "1 connected device disconnects now.".into(),
        devices => format!("{devices} connected devices disconnect now."),
    }
}

/// What turning client access on or off does.
pub fn switch_note(view: &ClientAccessView, enable: bool) -> String {
    if enable {
        let port = if view.port > 0 { format!(" on port {}", view.port) } else { String::new() };
        return format!(
            "Agent starts a server on this computer only (127.0.0.1){port}. Nothing on your network reaches it until you route an address to it. Devices connect only after you pair them."
        );
    }
    let network = if view.network.enabled { " Network access is turned off with it." } else { "" };
    format!("The server stops and its port closes.{network} {} Paired devices stay paired and connect again when you turn client access back on.", disconnect_note(view))
}

/// The networks the question about `offered` starts with: the only one there is, or the only one on this computer's own
/// hardware. Between several the owner chooses, as one of them may be a VPN or a network of someone else.
pub fn suggested_networks(offered: &[NetworkAddressView]) -> Vec<String> {
    let names = |hardware_only: bool| {
        let mut names: Vec<String> = Vec::new();
        for address in offered.iter().filter(|address| !hardware_only || !address.software) {
            if !names.contains(&address.network) {
                names.push(address.network.clone());
            }
        }
        names
    };
    [names(true), names(false)].into_iter().find(|names| names.len() == 1).unwrap_or_default()
}

/// What letting the devices of these networks in means, in the order the owner has to weigh it.
pub fn network_note(view: &ClientAccessView, addresses: &[&NetworkAddressView]) -> String {
    let place = |some: &[&NetworkAddressView]| some.iter().map(|address| format!("{} ({})", address.address, address.interface)).collect::<Vec<_>>().join(" and ");
    let who = if addresses.iter().all(|address| address.software) {
        "Everything on that network can then reach the port and its pairing page: virtual machines and containers, or the other devices of a VPN."
    } else {
        "Every device on the same network can then reach the port and its pairing page, also those of guests and strangers."
    };
    let port = view.port;
    let opens = if addresses.is_empty() {
        format!("Choose the networks on which Agent opens port {port}.")
    } else {
        format!("Agent opens port {port} on {}. {who} Only a device you pair gets further.", place(addresses))
    };
    let read = "It is plain HTTP. Others on the network can read what passes: your sessions, your prompts and the key that keeps the device paired, which lets them act as that device there until you revoke it. Do this only on a network you trust. Elsewhere, use Tailscale HTTPS or an SSH forward.";
    let ranges: Vec<_> = addresses.iter().copied().filter(|address| !address.router).collect();
    let known = if ranges.is_empty() {
        "Agent knows a network again by its address range and its router. On any other the port stays closed until you allow that one too.".to_string()
    } else {
        format!("Agent sees no router on {}, so it knows that network by its address range alone. The port also opens on another one without a router that has the same range.", place(&ranges))
    };
    [opens, read.into(), known, format!("The server restarts. {}", disconnect_note(view))].join("\n\n")
}

/// What closing the port on the local network does.
pub fn network_off_note(view: &ClientAccessView) -> String {
    format!(
        "The port closes on the network and what devices have open there ends at once. The server restarts on this computer only. {}\n\nDevices paired over the network stay in the list, but cannot connect while this is off.",
        disconnect_note(view)
    )
}

/// What moving the listener to `port` does.
pub fn port_note(view: &ClientAccessView, port: u16) -> String {
    if !view.running {
        return format!("Client access will listen on port {port} when you turn it on.");
    }
    let network = if view.network.enabled { " Devices on your network open the new port too." } else { "" };
    format!("The server restarts on port {port}. {} A forward or proxy that points at port {} has to point at {port} afterwards.{network}", disconnect_note(view), view.port)
}

/// What removing a declared address does.
pub fn remove_address_note(view: &ClientAccessView, origin: &str) -> String {
    let links = match view.pairings.iter().filter(|pairing| pairing.address == origin).count() {
        0 => String::new(),
        1 => " Its 1 waiting pairing link is cancelled.".into(),
        waiting => format!(" Its {waiting} waiting pairing links are cancelled."),
    };
    format!("Requests to {origin} are refused from now on.{links} {} Devices paired through it stay paired and work through any other address.", disconnect_note(view))
}

/// An SSH forward the owner may run on another computer of theirs. Shown to copy; Agent never runs it.
pub fn ssh_forward(port: u16) -> String {
    format!("ssh -N -L {port}:127.0.0.1:{port} <user>@<this-computer>")
}

/// The addresses a pairing link may open, each with its words: this computer's own, named by nothing, first, the
/// declared ones, then the local network's.
pub fn link_addresses(view: &ClientAccessView) -> Vec<(String, String)> {
    let own = (String::new(), format!("This computer only ({})", view.local));
    let declared = view.addresses.iter().map(|address| (address.origin.clone(), address.origin.clone()));
    let network = view.network.addresses.iter().filter(|address| address.listening).map(|address| (address.origin.clone(), format!("{} (local network, not encrypted)", address.origin)));
    std::iter::once(own).chain(declared).chain(network).collect()
}

/// How a ticket's pairing stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketState {
    Waiting,
    Used,
    Expired,
}

pub fn ticket_state(ticket: &PairingTicket, view: &ClientAccessView) -> TicketState {
    match view.pairings.iter().any(|pairing| pairing.id == ticket.id) {
        _ if view.now >= ticket.expires => TicketState::Expired,
        true => TicketState::Waiting,
        false => TicketState::Used,
    }
}

/// The dark runs of a QR code, `(x, y, width)` in modules, from the host's path: `M4,4h7v1h-7z` for each.
pub fn dark_runs(qr: &QrCode) -> Vec<(f32, f32, f32)> {
    let run = |part: &str| {
        let (x, rest) = part.split_once([',', ' '])?;
        let (y, rest) = rest.split_once('h')?;
        let width = rest.split_once('v')?.0;
        Some((x.parse().ok()?, y.parse().ok()?, width.parse().ok()?))
    };
    qr.path.split('M').filter_map(run).collect()
}
