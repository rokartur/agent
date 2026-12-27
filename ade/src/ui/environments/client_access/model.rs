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

/// Its made-up computers are what the pieces draw too.
#[cfg(any(test, feature = "driver"))]
#[cfg_attr(not(test), allow(dead_code, unused_imports))]
pub mod tests {
    use ade_host::client_access::{AddressView, NetworkView, PairingView};

    use super::*;

    pub const MINUTE: u64 = 60_000;
    pub const DAY: u64 = 24 * 60 * MINUTE;
    pub const NOW: u64 = 1_800_000_000_000;

    /// The scopes as the host offers them.
    pub fn scopes() -> Vec<ScopeOption> {
        let option = |scope, title: &str, description: &str, required, preset| ScopeOption { scope, title: title.into(), description: description.into(), required, preset };
        vec![
            option(Scope::Read, "View environment", "Read sessions.", true, true),
            option(Scope::Operate, "Operate tasks", "Start and stop.", false, true),
            option(Scope::SourceControl, "Change pull requests and issues", "Write to the host.", false, true),
            option(Scope::Diagnostics, "View diagnostics and usage", "Usage.", false, true),
            option(Scope::Files, "Read files", "List files.", false, false),
        ]
    }

    /// A made-up phone.
    pub fn device() -> ClientView {
        ClientView {
            id: "c1".into(),
            label: "Phone".into(),
            device: "iPhone · Safari".into(),
            kind: String::new(),
            scopes: vec!["orchestration:read".into(), "orchestration:operate".into()],
            level: None,
            created: NOW - 3 * DAY,
            last_seen: NOW - 5 * MINUTE,
            expires: NOW - 5 * MINUTE + 30 * DAY,
            via: "https://studio.example.ts.net".into(),
            connected: 0,
        }
    }

    pub fn lan() -> NetworkAddressView {
        NetworkAddressView {
            address: "192.168.1.20".into(),
            origin: "http://192.168.1.20:41234".into(),
            network: "192.168.1.0/24@a4:2b:00:00:00:01".into(),
            router: true,
            interface: "en0".into(),
            software: false,
            allowed: false,
            listening: false,
        }
    }

    /// Client access on, with nothing paired.
    pub fn access() -> ClientAccessView {
        ClientAccessView {
            enabled: true,
            terminals: false,
            running: true,
            port: 41234,
            local: "http://127.0.0.1:41234".into(),
            problem: String::new(),
            locked: false,
            restricted: String::new(),
            network: NetworkView { enabled: false, problem: String::new(), addresses: Vec::new() },
            addresses: Vec::new(),
            clients: Vec::new(),
            pairings: Vec::new(),
            scopes: scopes(),
            mobile: true,
            idle_days: 30,
            pairing_minutes: 5,
            now: NOW,
        }
    }

    pub fn waiting() -> PairingView {
        PairingView {
            id: "p1".into(),
            label: "Living room iPad".into(),
            kind: None,
            scopes: vec![Scope::Read],
            level: None,
            address: "https://studio.example.ts.net".into(),
            created: NOW - MINUTE,
            expires: NOW + 4 * MINUTE,
        }
    }

    /// A ticket whose code is no code of any computer: the alphabet of real ones has no 0, 1, I or O.
    pub fn ticket() -> PairingTicket {
        PairingTicket {
            id: "p1".into(),
            code: "TEST-0000-CODE".into(),
            link: "https://studio.example.ts.net/pair#token=TEST0000CODE".into(),
            address: "https://studio.example.ts.net".into(),
            scopes: vec![Scope::Read],
            expires: NOW + 4 * MINUTE,
            qr: Some(QrCode { size: 37, path: "M4,4h7v1h-7zM4,5h1v1h-1z".into() }),
        }
    }

    /// Two devices connected now, over three connections, and one that is not.
    fn busy() -> ClientAccessView {
        let device = |id: &str, connected| ClientView { id: id.into(), connected, ..device() };
        ClientAccessView { clients: vec![device("a", 2), device("b", 1), device("c", 0)], ..access() }
    }

    #[test]
    fn a_port_is_a_whole_number_the_system_lets_a_program_listen_on() {
        assert_eq!(["41234", " 8080 ", "1024", "65535"].map(parse_port), [Ok(41234), Ok(8080), Ok(1024), Ok(65535)]);
        for text in ["", "abc", "12.5", "1e3", "-1", "0x50", "123456", "４１２３４"] {
            assert_eq!(parse_port(text).unwrap_err(), "A port is a number from 1024 to 65535.", "{text}");
        }
        for text in ["80", "65536"] {
            assert_eq!(parse_port(text).unwrap_err(), "Choose a port from 1024 to 65535.");
        }
    }

    #[test]
    fn standard_is_what_agent_suggests_and_read_only_what_changes_nothing() {
        assert_eq!(preset_scopes(&scopes(), Preset::Standard), [Scope::Read, Scope::Operate, Scope::SourceControl, Scope::Diagnostics]);
        assert_eq!(preset_scopes(&scopes(), Preset::Read), [Scope::Read, Scope::Diagnostics, Scope::Files]);
    }

    #[test]
    fn a_scope_is_checked_in_the_dialogs_order_and_the_one_every_client_has_stays() {
        let toggled = |selected: &[Scope], scope, checked| toggle_scope(selected, scope, checked, &scopes());
        let standard = preset_scopes(&scopes(), Preset::Standard);
        assert_eq!(toggled(&standard, Scope::Files, true), [Scope::Read, Scope::Operate, Scope::SourceControl, Scope::Diagnostics, Scope::Files]);
        assert_eq!(toggled(&standard, Scope::Operate, false), [Scope::Read, Scope::SourceControl, Scope::Diagnostics]);
        assert_eq!(toggled(&[Scope::Files], Scope::Operate, true), [Scope::Read, Scope::Operate, Scope::Files]);
        assert_eq!(toggled(&[], Scope::Read, false), [Scope::Read]);
        assert_eq!(["orchestration:read", "terminal:operate"].map(|name| scope_title(name, &scopes())), ["View environment", "terminal:operate"]);
    }

    #[test]
    fn times_are_said_in_their_largest_whole_unit() {
        let spans = [30_000, MINUTE, 4 * MINUTE + 59_000, 60 * MINUTE, 47 * 60 * MINUTE, 30 * DAY].map(span);
        assert_eq!(spans, ["less than a minute", "1 minute", "4 minutes", "1 hour", "1 day", "30 days"]);
        assert_eq!([since(NOW - 20_000, NOW), since(NOW - 5 * MINUTE, NOW)], ["just now", "5 minutes ago"]);
        assert_eq!([NOW + 4 * MINUTE, NOW + 20_000, NOW, NOW - MINUTE].map(|at| until(at, NOW)), ["in 4 minutes", "in less than a minute", "now", "now"]);
    }

    #[test]
    fn a_device_says_whether_it_is_connected_and_what_it_is_called() {
        let status = |connected| client_status(&ClientView { connected, ..device() }, NOW);
        assert_eq!([status(0), status(1), status(3)], ["Last used 5 minutes ago", "Connected now", "Connected now, 3 connections"]);
        let name = |label: &str, device_name: &str, kind: &str| client_name(&ClientView { label: label.into(), device: device_name.into(), kind: kind.into(), ..device() });
        assert_eq!([name("Phone", "iPhone", ""), name("", "iPhone · Safari", ""), name("", "", ""), name("", "", "agent")], ["Phone", "iPhone · Safari", "Unnamed device", "Unnamed agent"]);
    }

    #[test]
    fn a_change_counts_the_devices_it_disconnects_not_their_connections() {
        assert_eq!(disconnect_note(&busy()), "2 connected devices disconnect now.");
        assert_eq!(disconnect_note(&ClientAccessView { clients: vec![ClientView { connected: 4, ..device() }], ..access() }), "1 connected device disconnects now.");
        assert_eq!(disconnect_note(&access()), "No device is connected now.");
    }

    #[test]
    fn the_switch_says_where_the_server_listens_and_what_ends() {
        let off = ClientAccessView { enabled: false, running: false, ..access() };
        assert!(switch_note(&off, true).contains("this computer only (127.0.0.1) on port 41234"));
        assert!(switch_note(&ClientAccessView { port: 0, local: String::new(), ..off }, true).contains("(127.0.0.1). Nothing"));
        let note = switch_note(&busy(), false);
        assert!(note.contains("The server stops and its port closes. 2 connected devices disconnect now.") && note.contains("stay paired"));
        let network = NetworkView { enabled: true, problem: String::new(), addresses: vec![lan()] };
        let on = ClientAccessView { network, ..busy() };
        assert!(switch_note(&on, false).contains("Network access is turned off with it."));
        assert!(port_note(&on, 50000).contains("Devices on your network open the new port too."));
    }

    #[test]
    fn network_access_says_who_reaches_the_port_and_that_the_network_can_read_it() {
        let (home, office) = (lan(), NetworkAddressView { address: "10.0.0.7".into(), interface: "en5".into(), ..lan() });
        let note = network_note(&busy(), &[&home, &office]);
        let parts: Vec<_> = note.split("\n\n").collect();
        assert!(parts[0].starts_with("Agent opens port 41234 on 192.168.1.20 (en0) and 10.0.0.7 (en5). Every device on the same network"));
        assert!(parts[0].ends_with("Only a device you pair gets further.") && parts[1].contains("the key that keeps the device paired"));
        assert!(parts[2].contains("by its address range and its router. On any other the port stays closed"));
        assert_eq!(parts[3], "The server restarts. 2 connected devices disconnect now.");
        assert!(network_note(&busy(), &[&NetworkAddressView { software: true, ..lan() }]).contains("the other devices of a VPN"));
        let bare = NetworkAddressView { router: false, ..office };
        assert!(network_note(&busy(), &[&home, &bare]).contains("Agent sees no router on 10.0.0.7 (en5), so it knows that network by its address range alone."));
        assert!(network_note(&busy(), &[]).contains("Choose the networks on which Agent opens port 41234."));
        assert!(network_off_note(&busy()).contains("cannot connect while this is off"));
    }

    #[test]
    fn a_network_is_suggested_only_when_there_is_no_choice_to_make() {
        let on = |network: &str, software| NetworkAddressView { network: network.into(), software, ..lan() };
        let (home, office, vpn) = (lan(), on("10.0.0.0/24", false), on("10.8.0.0/16", true));
        assert_eq!(suggested_networks(&[home.clone(), vpn.clone()]), std::slice::from_ref(&home.network));
        assert_eq!(suggested_networks(&[home.clone(), lan()]), std::slice::from_ref(&home.network), "two addresses on one network");
        assert_eq!(suggested_networks(std::slice::from_ref(&vpn)), std::slice::from_ref(&vpn.network));
        assert!(suggested_networks(&[home, office]).is_empty(), "the owner chooses");
        assert!(suggested_networks(&[vpn, on("192.168.64.0/24", true)]).is_empty());
        assert!(suggested_networks(&[]).is_empty());
    }

    #[test]
    fn a_new_port_and_a_removed_address_say_what_stops_and_what_stays() {
        assert!(port_note(&busy(), 50000).contains("points at port 41234 has to point at 50000"));
        assert_eq!(port_note(&ClientAccessView { running: false, ..access() }, 50000), "Client access will listen on port 50000 when you turn it on.");
        let origin = "https://studio.example.ts.net";
        let elsewhere = PairingView { id: "q".into(), address: "http://127.0.0.1:41234".into(), ..waiting() };
        let note = remove_address_note(&ClientAccessView { pairings: vec![waiting(), elsewhere], ..busy() }, origin);
        assert!(note.contains("Its 1 waiting pairing link is cancelled. 2 connected devices disconnect now."));
        assert!(!remove_address_note(&access(), origin).contains("pairing link"));
    }

    #[test]
    fn a_pairing_link_opens_this_computers_own_address_or_one_that_answers() {
        assert_eq!(ssh_forward(41234), "ssh -N -L 41234:127.0.0.1:41234 <user>@<this-computer>");
        let declared = AddressView { origin: "https://studio.example.ts.net".into(), https: true };
        let closed = NetworkAddressView { origin: "http://10.0.0.7:41234".into(), ..lan() };
        let network = NetworkView { enabled: true, problem: String::new(), addresses: vec![NetworkAddressView { listening: true, ..lan() }, closed] };
        let words: Vec<_> = link_addresses(&ClientAccessView { addresses: vec![declared], network, ..access() }).into_iter().map(|(_, words)| words).collect();
        assert_eq!(words, ["This computer only (http://127.0.0.1:41234)", "https://studio.example.ts.net", "http://192.168.1.20:41234 (local network, not encrypted)"]);
    }

    #[test]
    fn a_ticket_waits_until_a_device_used_it_or_its_time_ran_out() {
        let listed = ClientAccessView { pairings: vec![waiting()], ..access() };
        let late = |view: ClientAccessView| ClientAccessView { now: NOW + 4 * MINUTE, ..view };
        assert_eq!(ticket_state(&ticket(), &listed), TicketState::Waiting);
        assert_eq!(ticket_state(&ticket(), &access()), TicketState::Used);
        assert_eq!([ticket_state(&ticket(), &late(listed)), ticket_state(&ticket(), &late(access()))], [TicketState::Expired, TicketState::Expired]);
    }

    #[test]
    fn a_qr_code_is_read_as_its_dark_runs() {
        assert_eq!(dark_runs(ticket().qr.as_ref().unwrap()), [(4., 4., 7.), (4., 5., 1.)]);
    }
}
