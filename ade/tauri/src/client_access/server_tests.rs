//! The listener over real connections on 127.0.0.1, with the API's test app behind it.

use super::*;
use crate::client_access::api::tests::{Lab, NOW, Request, events_of, request, said, update};
use crate::client_access::scope::Scope;
use serde_json::{Value, json};
use std::net::{IpAddr, UdpSocket};

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn of(bytes: &[u8]) -> Answer {
        let split = bytes.windows(4).position(|window| window == b"\r\n\r\n").expect("an answer has a head");
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let status = head.split(' ').nth(1).and_then(|status| status.parse().ok()).expect("a status");
        Answer { status, head, body: bytes[split + 4..].to_vec() }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).filter_map(|line| line.split_once(": ")).find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value)
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("the listener answers on 127.0.0.1");
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    stream
}

/// Sends one request and reads the answer to the end of the connection.
fn exchange(port: u16, request: Request) -> Answer {
    let mut stream = connect(port);
    stream.write_all(&request.wire()).unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).expect("the answer arrives whole, and the connection is closed, not reset");
    Answer::of(&bytes)
}

/// Reads a stream until it wrote `needle`; everything read so far.
fn read_until(stream: &mut TcpStream, seen: &mut Vec<u8>, needle: &str) -> String {
    let mut buffer = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(seen).into_owned();
        if text.contains(needle) {
            return text;
        }
        let read = stream.read(&mut buffer).unwrap_or_else(|error| panic!("the stream went quiet before {needle:?} ({error}): {text}"));
        assert!(read > 0, "the stream ended before {needle:?}: {text}");
        seen.extend_from_slice(&buffer[..read]);
    }
}

fn refuses(address: SocketAddr) -> bool {
    TcpStream::connect_timeout(&address, Duration::from_millis(700)).is_err()
}

/// The address this computer has on its network, when it has one: found without sending a packet.
fn network_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    socket.local_addr().ok().map(|address| address.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

#[test]
fn it_listens_on_this_computer_alone_and_dropping_it_closes_the_port() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    assert_ne!(port, 0, "the system picked a port");
    assert_eq!(exchange(port, request("GET", "ping")).status, 204);
    // The same port on this computer's other addresses is closed: nothing on the network reaches the listener.
    assert!(refuses(SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port))), "not on ::1");
    let network = network_address();
    if let Some(address) = network {
        assert!(refuses(SocketAddr::new(address, port)), "not on {address}");
    }
    eprintln!("client access: probed 127.0.0.1 (open), ::1 and {network:?} (closed) on port {port}");
    drop(server);
    assert!(refuses(SocketAddr::from((Ipv4Addr::LOCALHOST, port))), "nothing listens once it is dropped");
    // The port is free again, and it is the one asked for that is taken: a forward the owner set up keeps working.
    let again = Server::start(lab.context.clone(), port).unwrap();
    assert_eq!(again.port(), port);
    assert_eq!(exchange(port, request("GET", "ping")).status, 204);
}

#[test]
fn a_port_in_use_is_said_and_no_other_is_taken() {
    let lab = Lab::new();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let Err(problem) = Server::start(lab.context.clone(), port) else { panic!("it started on a port another program holds") };
    assert!(problem.contains(&format!("Port {port}")) && problem.contains("in use") && problem.contains("not running"), "{problem}");
}

#[test]
fn a_device_pairs_calls_and_reads_over_a_real_connection() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    let paired = exchange(port, request("POST", "pair").json(json!({"code": lab.code(&[Scope::Read]), "label": "Laptop", "bearer": true})));
    assert_eq!(paired.status, 200, "{}", String::from_utf8_lossy(&paired.body));
    let token = paired.json()["result"]["token"].as_str().unwrap().to_string();
    let me = exchange(port, request("GET", "me").bearer(&token));
    assert_eq!((me.status, &me.json()["result"]["client"]["label"]), (200, &json!("Laptop")));
    // One request a connection, and nothing sniffs, frames or caches the answer.
    for (name, value) in [
        ("Connection", "close"),
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        ("Referrer-Policy", "no-referrer"),
        ("Cross-Origin-Resource-Policy", "same-origin"),
        ("Cache-Control", "no-store"),
        ("Content-Type", "application/json"),
    ] {
        assert_eq!(me.header(name), Some(value), "{name}");
    }
    assert!(!me.head.to_ascii_lowercase().contains("access-control-"), "{}", me.head);
    let called = exchange(port, request("POST", "call/session_records").bearer(&token).json(json!({"id": "open"})));
    assert_eq!((called.status, &called.json()["result"]["method"]), (200, &json!("session_records")));
    // A refusal sent before the body was read still arrives, though the body is large.
    let refused = exchange(port, request("POST", "call/send_prompt").bearer(&token).json(json!({"id": "open", "text": "x".repeat(600_000)})));
    assert_eq!((refused.status, &refused.json()["error"]["code"]), (403, &json!("scope")));
    assert!(lab.app.blobs.parent().is_some() && lab.files().len() == 1, "nothing but the settings was written");
    // The page: its headers for a HEAD, the whole of it for a GET.
    let head = exchange(port, request("HEAD", "/pair"));
    assert_eq!((head.status, head.body.len()), (200, 0));
    let page = exchange(port, request("GET", "/pair"));
    assert_eq!(head.header("Content-Length"), Some(page.body.len().to_string().as_str()));
    assert!(String::from_utf8_lossy(&page.body).contains("Pair with Agent") && page.header("Content-Security-Policy").is_some_and(|csp| csp.contains("frame-ancestors 'none'")));
    // Under a name nobody declared, nothing answers, on the listener's own port too.
    assert_eq!(exchange(port, request("GET", "/pair").header("Host", &format!("attacker.example:{port}"))).status, 421);
    assert_eq!(exchange(port, request("GET", "me").header("Host", &format!("attacker.example:{port}")).bearer(&token)).status, 421);
}

#[test]
fn a_stream_over_a_real_connection_pings_carries_records_and_ends_with_the_revocation() {
    let lab = Lab::new();
    let server = Server::start_with(lab.context.clone(), 0, Duration::from_millis(40)).unwrap();
    let token = lab.paired(&[Scope::Read]);
    let mut stream = connect(server.port());
    stream.write_all(&request("GET", "events").bearer(&token).wire()).unwrap();
    let mut seen = Vec::new();
    let text = read_until(&mut stream, &mut seen, "event: hello");
    assert!(text.starts_with("HTTP/1.1 200 OK\r\n") && text.contains("Content-Type: text/event-stream"), "{text}");
    read_until(&mut stream, &mut seen, "event: ping");
    lab.context.record(&update("open", 7, said("over the wire")));
    lab.context.record(&update("secret", 1, said("never over the wire")));
    let text = read_until(&mut stream, &mut seen, "over the wire");
    assert!(!text.contains("never over the wire"));
    let started = Instant::now();
    lab.revoke(&lab.client_id(&token));
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).expect("the connection closes");
    assert!(started.elapsed() < Duration::from_secs(5), "the stream ends with the call that revokes, not at the next ping");
    seen.extend_from_slice(&rest);
    let events = events_of(&String::from_utf8_lossy(&seen));
    let names: Vec<&str> = events.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(&names[names.len() - 2..], ["revoked", "bye"], "{names:?}");
    assert!(events.iter().any(|(name, data)| name == "updates" && data[0]["record"]["seq"] == json!(7) && data[0]["record"]["at"] == json!(NOW)));
    let after = exchange(server.port(), request("GET", "me").bearer(&token));
    assert_eq!((after.status, &after.json()["error"]["code"]), (401, &json!("revoked")));
}

#[test]
fn closing_the_listener_ends_the_open_streams() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let token = lab.paired(&[Scope::Read]);
    let mut stream = connect(server.port());
    stream.write_all(&request("GET", "events").bearer(&token).wire()).unwrap();
    let mut seen = Vec::new();
    read_until(&mut stream, &mut seen, "event: hello");
    // As the owner turning client access off does.
    drop(server);
    lab.context.stopped();
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).expect("the connection closes");
    assert_eq!(events_of(&String::from_utf8_lossy(&[seen, rest].concat())).last().unwrap(), &("bye".to_string(), json!({"reason": "stopped"})));
    assert!(lab.context.hub.is_empty());
}

#[test]
fn a_file_crosses_a_real_connection_whole() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let token = lab.paired(&Scope::ALL);
    let bytes: Vec<u8> = (0..3_000_000u32).map(|n| (n.wrapping_mul(31) % 253) as u8).collect();
    let sent = exchange(server.port(), request("POST", "attachments").bearer(&token).header("X-Agent-Session", "open").header("X-Name", "trace.bin").bytes(&bytes));
    assert_eq!(sent.status, 200, "{}", String::from_utf8_lossy(&sent.body));
    let path = std::path::PathBuf::from(sent.json()["result"].as_str().unwrap());
    assert!(path.starts_with(&lab.app.blobs));
    assert!(std::fs::read(&path).unwrap() == bytes, "the stored file is the sent one");
    // A file for a private session is refused before a byte of it is kept, however large.
    let refused = exchange(server.port(), request("POST", "attachments").bearer(&token).header("X-Agent-Session", "secret").header("X-Name", "private.bin").bytes(&bytes));
    assert_eq!((refused.status, &refused.json()["error"]["code"]), (404, &json!("not_found")));
    assert_eq!(lab.files().iter().filter(|file| !file.ends_with("client-access.json")).count(), 1, "{:?}", lab.files());
}

#[test]
fn what_does_not_read_as_a_request_is_refused_and_the_listener_goes_on() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    let raw = |bytes: &[u8]| {
        let mut stream = connect(port);
        stream.write_all(bytes).unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        Answer::of(&answer).status
    };
    assert_eq!(raw(b"NOT HTTP AT ALL\r\n\r\n"), 400);
    assert_eq!(raw(b"GET /client/v1/ping HTTP/1.1\r\nHost : 127.0.0.1\r\n\r\n"), 400, "a header name with a space is how one request is read as two");
    assert_eq!(raw(format!("GET /client/v1/ping HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Padding: {}\r\n\r\n", "a".repeat(20_000)).as_bytes()), 431);
    assert_eq!(raw(b"GET /client/v1/ping HTTP/1.1\r\nHost: 127.0.0.1\r\nHost: evil.example\r\n\r\n"), 421, "two names is no name");
    assert_eq!(raw(b"POST /client/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 2\r\nContent-Length: 20\r\n\r\n{}"), 400);
    // A connection that says nothing and leaves takes nothing with it.
    drop(connect(port));
    assert_eq!(exchange(port, request("GET", "ping")).status, 204);
}

#[test]
fn more_requests_at_once_than_it_takes_are_told_to_wait() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    // Connections that say nothing yet: each holds a place until its request arrives or its time is up.
    let held: Vec<TcpStream> = (0..MAX_CONNECTIONS).map(|_| connect(port)).collect();
    let started = Instant::now();
    let answer = loop {
        let answer = exchange(port, request("GET", "ping"));
        if answer.status == 503 || started.elapsed() > Duration::from_secs(10) {
            break answer;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!((answer.status, answer.header("Retry-After"), &answer.json()["error"]["code"]), (503, Some("2"), &json!("unavailable")));
    drop(held);
    let started = Instant::now();
    while exchange(port, request("GET", "ping")).status != 204 {
        assert!(started.elapsed() < Duration::from_secs(10), "the places did not come back");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_listener_stops_a_browser_only_output_stream_when_its_terminal_grant_ends() {
    use crate::client_access::{Gate, Head, Routes};
    use std::sync::Mutex;
    use std::sync::mpsc::Receiver;

    // A deterministic, inert producer on the same streaming interface as a terminal.
    struct Output {
        proceed: Mutex<Option<Receiver<()>>>,
        blocked: Sender<bool>,
    }

    impl Routes for Output {
        fn owns(&self, path: &str) -> bool {
            path == "/client/v1/x/test-output"
        }

        fn handle(&self, gate: &Gate<'_>, head: &mut Head, _body: &mut dyn Read) -> Outcome {
            let client = match gate.client(head).and_then(|client| gate.require(&client, Scope::Terminal).map(|()| client)) {
                Ok(client) => client,
                Err(response) => return Outcome::Answer(response),
            };
            let proceed = self.proceed.lock().unwrap().take().unwrap();
            let blocked = self.blocked.clone();
            gate.stream(&client, Scope::Terminal, "text/event-stream", Vec::new(), move |out| {
                // The client may read this and lose its grant before the flush, which is then refused as well.
                let _ = http::write_event(out, "ready", "{}");
                if proceed.recv_timeout(Duration::from_secs(10)).is_ok() {
                    let denied = http::write_event(out, "later", "{}").is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
                    let _ = blocked.send(denied);
                }
            })
            .unwrap_or_else(Outcome::Answer)
        }
    }

    let lab = Lab::new();
    let (release, proceed) = channel();
    let (blocked, outcome) = channel();
    lab.mount(Arc::new(Output { proceed: Mutex::new(Some(proceed)), blocked }));
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    let ordinary = lab.browser(&Scope::ALL);
    let output = || request("GET", "x/test-output");
    assert_eq!(exchange(port, output().cookie(&ordinary)).status, 403);
    lab.context.set_terminals(true, true).unwrap();
    let pairing = lab.context.access.lock().unwrap().pair_terminal("Fixture", None, true, NOW).unwrap();
    let paired = exchange(port, request("POST", "pair").json(json!({"code":pairing.code().expose()})));
    assert_eq!(paired.status, 200);
    let cookie = paired.header("Set-Cookie").unwrap().split(';').next().unwrap();
    assert_eq!(exchange(port, output().bearer(cookie.split_once('=').unwrap().1)).status, 403);
    let mut stream = connect(port);
    stream.write_all(&output().cookie(cookie).wire()).unwrap();
    let mut seen = Vec::new();
    read_until(&mut stream, &mut seen, "event: ready");
    lab.context.set_terminals(false, false).unwrap();
    release.send(()).unwrap();
    assert!(outcome.recv_timeout(Duration::from_secs(10)).unwrap());
    stream.read_to_end(&mut seen).unwrap();
    assert_eq!(events_of(&String::from_utf8_lossy(&seen)), [("ready".to_string(), json!({}))]);
    assert_eq!(exchange(port, output().cookie(cookie)).status, 401);
    assert_eq!(exchange(port, request("GET", "me").cookie(&ordinary)).status, 200);
}

/// Leaving a network takes the address away under the listener. Its port has to be free when the address comes back,
/// although nobody can connect to the old one to wake it.
#[test]
fn a_network_listener_closes_when_its_address_cannot_be_reached() {
    let lab = Lab::new();
    let door = Door::Network { lan: crate::client_access::address::Lan { ip: Ipv4Addr::LOCALHOST, prefix: 24 }, network: "home".into(), port: 0 };
    let mut server = Server::listen(lab.context.clone(), door, SocketAddr::from((Ipv4Addr::LOCALHOST, 0)), api::PING).unwrap();
    let bound = server.at;
    // 192.0.2.0/24 is kept for documentation, so no computer has this address.
    server.at = SocketAddr::from(([192, 0, 2, 1], bound.port()));
    let started = Instant::now();
    drop(server);
    assert!(started.elapsed() < Duration::from_secs(5));
    TcpListener::bind(bound).expect("the port is free again");
}
