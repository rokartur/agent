//! Network access over real connections. A test's own list of addresses stands in for this computer's: 127.0.0.1, on
//! a port of its own, is the address on the network, so the tests need no network. One test uses a real private
//! address of the computer it runs on, when there is one, while it runs.

use super::*;
use crate::client_access::address::Via;
use crate::client_access::api::tests::{Lab, NOW, Request, request};
use crate::client_access::interfaces::interfaces;
use crate::client_access::model::Access;
use crate::client_access::scope::Scope;
use serde_json::{Value, json};
use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::time::Instant;

const HERE: Lan = Lan { ip: Ipv4Addr::LOCALHOST, prefix: 24 };

const HOME: &str = "a4:2b:00:00:00:01";
const CAFE: &str = "a4:2b:00:00:00:02";

/// `lan` behind the router `router`.
fn behind(router: Option<&str>, lan: Lan) -> Interface {
    Interface { name: "en0".into(), lan, router: router.map(str::to_string), software: false }
}

/// This computer's addresses as the test says they are.
#[derive(Clone, Default)]
struct Addresses(Arc<Mutex<Vec<Interface>>>);

impl Addresses {
    fn of(lans: &[Lan]) -> Addresses {
        let addresses = Addresses::default();
        addresses.set(lans);
        addresses
    }

    fn set(&self, lans: &[Lan]) {
        self.found(lans.iter().map(|lan| behind(Some(HOME), *lan)).collect());
    }

    fn found(&self, found: Vec<Interface>) {
        *self.0.lock().unwrap() = found;
    }

    fn read(&self) -> Read {
        let list = self.0.clone();
        Arc::new(move || list.lock().unwrap().clone())
    }
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port()
}

fn allow(lab: &Lab, networks: &[Lan]) {
    allow_found(lab, &networks.iter().map(|lan| behind(Some(HOME), *lan)).collect::<Vec<_>>());
}

fn allow_found(lab: &Lab, networks: &[Interface]) {
    lab.context.access.lock().unwrap().set_networks(networks.iter().map(Interface::network).collect()).unwrap();
}

fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn send(ip: Ipv4Addr, port: u16, request: Request) -> std::io::Result<(u16, String, Value)> {
    let mut stream = TcpStream::connect_timeout(&SocketAddr::from((ip, port)), Duration::from_secs(10))?;
    stream.set_read_timeout(Some(Duration::from_secs(20)))?;
    stream.write_all(&request.wire())?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let answer = text.split_once("\r\n\r\n").and_then(|(head, body)| Some((head.split(' ').nth(1)?.parse().ok()?, head.to_string(), serde_json::from_str(body).unwrap_or(Value::Null))));
    answer.ok_or_else(|| std::io::Error::other(format!("not an answer: {text:?}")))
}

/// A request as a device on the network sends it: under the address it opened.
fn at(port: u16, method: &str, path: &str) -> Request {
    request(method, path).header("Host", &format!("{}:{port}", HERE.ip))
}

fn code(lab: &Lab, scopes: &[Scope], address: Option<&str>) -> String {
    lab.context.access.lock().unwrap().pair("Phone", scopes.to_vec(), address, NOW).unwrap().code().expose().to_string()
}

#[test]
fn it_opens_on_an_allowed_network_and_closes_the_port_and_the_streams_at_once() {
    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let network = Network::start(lab.context.clone(), port, Addresses::of(&[HERE]).read());
    assert_eq!(network.problem(), "");
    let own = origin(HERE.ip, port);
    assert_eq!(send(HERE.ip, port, at(port, "GET", "ping")).unwrap().0, 204);
    assert_eq!(send(HERE.ip, port, at(port, "POST", "call/sessions").json(json!({}))).unwrap().0, 401, "nobody gets in without a pairing");
    let (status, _, body) = send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": code(&lab, &[Scope::Read, Scope::Operate], Some(&own)), "bearer": true}))).unwrap();
    assert_eq!(status, 200, "{body}");
    let token = body["result"]["token"].as_str().unwrap().to_string();
    let waiting = code(&lab, &[Scope::Read], Some(&own));
    let mut stream = TcpStream::connect((HERE.ip, port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    stream.write_all(&at(port, "GET", "events").bearer(&token).wire()).unwrap();
    let mut buffer = [0u8; 256];
    assert!(stream.read(&mut buffer).unwrap() > 0, "the stream is open");
    // A request that is under way as the owner turns it off is not answered with anything of this computer.
    let mut late = TcpStream::connect((HERE.ip, port)).unwrap();
    late.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    late.write_all(b"GET /client/v1/me HTTP/1.1\r\n").unwrap();
    // Nor is a file kept that is still arriving then.
    let mut file = TcpStream::connect((HERE.ip, port)).unwrap();
    file.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    file.write_all(&at(port, "POST", "attachments").bearer(&token).header("X-Agent-Session", "open").header("X-Name", "a.txt").length(8).bytes(b"half").wire()).unwrap();
    std::thread::sleep(Duration::from_millis(200));

    lab.context.access.lock().unwrap().set_networks(Vec::new()).unwrap();
    let started = Instant::now();
    drop(network);
    lab.context.reconfigured();
    assert!(TcpStream::connect((HERE.ip, port)).is_err(), "the port is closed when the call returns");
    let mut rest = Vec::new();
    stream.read_to_end(&mut rest).unwrap();
    assert!(String::from_utf8_lossy(&rest).contains(r#"{"reason":"stopped"}"#) && started.elapsed() < Duration::from_secs(5));
    late.write_all(format!("Host: {}:{port}\r\nAuthorization: Bearer {token}\r\n\r\n", HERE.ip).as_bytes()).unwrap();
    let mut answer = String::new();
    late.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 421 "), "{answer}");
    let _ = file.write_all(b"half");
    let mut answer = String::new();
    let _ = file.read_to_string(&mut answer);
    assert!(!answer.starts_with("HTTP/1.1 200 ") && !lab.app.blobs.exists(), "{answer}");
    let mut access = lab.context.access.lock().unwrap();
    assert!(access.pairings().is_empty() && !access.open_at(&own), "a waiting link to the closed address is cancelled");
    assert_eq!(access.redeem(&waiting, "", "", &Via::Loopback, NOW).unwrap_err(), crate::client_access::model::PairRefusal::Invalid);
    assert_eq!(access.clients().len(), 1, "the device stays in the owner's list");
}

#[test]
#[ignore = "macOS's firewall asks about every new build of this test and holds its connections until then; tauri.yml runs it"]
fn a_real_private_address_answers_beside_127_0_0_1_and_no_other_does() {
    let lab = Lab::new();
    let all = interfaces();
    let Some(real) = all.iter().find(|found| !found.software).cloned() else {
        eprintln!("network access: this computer has no address on a private network, so nothing was bound");
        return;
    };
    assert!(real.lan.ip.is_private());
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    allow_found(&lab, std::slice::from_ref(&real));
    let network = Network::start(lab.context.clone(), port, Arc::new(interfaces));
    let under = |host: String| request("GET", "ping").header("Host", &host);
    assert_eq!(network.problem(), "");
    assert_eq!(send(real.lan.ip, port, under(format!("{}:{port}", real.lan.ip))).unwrap().0, 204);
    assert_eq!(send(Ipv4Addr::LOCALHOST, port, under(format!("127.0.0.1:{port}"))).unwrap().0, 204);
    // Neither listener takes a request for the other, whatever its `Host` says.
    assert_eq!(send(real.lan.ip, port, under(format!("127.0.0.1:{port}"))).unwrap().0, 421);
    assert_eq!(send(Ipv4Addr::LOCALHOST, port, under(format!("{}:{port}", real.lan.ip))).unwrap().0, 421);
    for other in all.iter().filter(|other| other.network() != real.network()) {
        assert!(TcpStream::connect_timeout(&SocketAddr::from((other.lan.ip, port)), Duration::from_millis(700)).is_err(), "a network the owner did not allow: {other:?}");
    }
    eprintln!("network access: bound {} beside 127.0.0.1 on port {port}, of {} private addresses", real.lan.ip, all.len());
    drop(network);
    assert!(TcpStream::connect_timeout(&SocketAddr::from((real.lan.ip, port)), Duration::from_millis(700)).is_err());
    assert_eq!(send(Ipv4Addr::LOCALHOST, port, under(format!("127.0.0.1:{port}"))).unwrap().0, 204, "the listener on 127.0.0.1 goes on");
}

#[test]
fn it_follows_the_address_and_never_opens_a_network_the_owner_did_not_allow() {
    let lab = Lab::new();
    let port = free_port();
    let lease = Lan { ip: Ipv4Addr::new(192, 168, 1, 20), prefix: 24 };
    allow(&lab, &[HERE]);
    let addresses = Addresses::of(&[lease]);
    let network = Network::start_with(lab.context.clone(), port, addresses.read(), Duration::from_millis(20));
    let open = || TcpStream::connect((HERE.ip, port)).is_ok();
    // Another network: nothing opens, and nothing is wrong.
    assert!(!open() && network.problem().is_empty());
    let waits_for = |wanted: bool| {
        let started = Instant::now();
        while open() != wanted {
            assert!(started.elapsed() < Duration::from_secs(10), "it did not become {wanted}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // Back on the allowed one it opens by itself, and leaving it closes the port and cancels the links to it.
    addresses.set(&[lease, HERE]);
    // The port answers a moment before a link to it can be made.
    eventually("the address did not open", || lab.context.access.lock().unwrap().open_at(&origin(HERE.ip, port)));
    code(&lab, &[Scope::Read], Some(&origin(HERE.ip, port)));
    addresses.set(&[lease]);
    waits_for(false);
    let started = Instant::now();
    while !lab.context.access.lock().unwrap().pairings().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10), "the link was not cancelled");
        std::thread::sleep(Duration::from_millis(20));
    }
    // The owner allowed the network, not one address of it: a new lease there is listened on, and the old address no
    // longer. macOS has 127.0.0.1 alone, so there the listener says it cannot take the other one.
    addresses.set(&[HERE]);
    waits_for(true);
    let lease = Lan { ip: Ipv4Addr::new(127, 0, 0, 2), prefix: 24 };
    addresses.set(&[lease]);
    waits_for(false);
    eventually("the new lease was not taken", || {
        TcpStream::connect_timeout(&SocketAddr::from((lease.ip, port)), Duration::from_millis(200)).is_ok() || network.problem().contains("cannot listen on 127.0.0.2")
    });
}

#[test]
fn a_strangers_network_with_the_range_of_an_allowed_one_stays_closed() {
    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let addresses = Addresses::of(&[HERE]);
    let network = Network::start_with(lab.context.clone(), port, addresses.read(), Duration::from_secs(3600));
    let open = || TcpStream::connect((HERE.ip, port)).is_ok();
    let look = |router: Option<&str>| {
        addresses.found(vec![behind(router, HERE)]);
        network.follow();
        open()
    };
    assert!(open());
    code(&lab, &[Scope::Read], Some(&origin(HERE.ip, port)));
    assert!(!look(Some(CAFE)), "the same address and range behind another router");
    assert!(lab.context.access.lock().unwrap().pairings().is_empty());
    assert!(!look(None), "nor while its router is not known yet");
    assert!(look(Some(HOME)), "back home it opens by itself");
    // The system may forget a router for a moment, which closes nothing. It does not stay that way.
    assert!((0..UNREAD).all(|_| look(None)));
    assert!(!look(None));
    // A network without a router, such as that of this computer's virtual machines, is one of its own as well.
    allow_found(&lab, &[behind(None, HERE)]);
    assert!(look(None) && !look(Some(HOME)));
}

#[test]
fn what_was_paired_on_one_allowed_network_is_no_use_on_another() {
    let lab = Lab::new();
    let port = free_port();
    allow_found(&lab, &[behind(Some(HOME), HERE), behind(Some(CAFE), HERE)]);
    let addresses = Addresses::of(&[HERE]);
    let network = Network::start_with(lab.context.clone(), port, addresses.read(), Duration::from_secs(3600));
    let own = origin(HERE.ip, port);
    let (status, _, body) = send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": code(&lab, &[Scope::Read], Some(&own)), "bearer": true}))).unwrap();
    assert_eq!(status, 200, "{body}");
    let token = body["result"]["token"].as_str().unwrap().to_string();
    let me = || send(HERE.ip, port, at(port, "GET", "me").bearer(&token)).unwrap().0;
    assert_eq!(me(), 200);
    let mut stream = TcpStream::connect((HERE.ip, port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    stream.write_all(&at(port, "GET", "events").bearer(&token).wire()).unwrap();
    assert!(stream.read(&mut [0u8; 256]).unwrap() > 0);
    let waiting = code(&lab, &[Scope::Read], Some(&own));

    addresses.found(vec![behind(Some(CAFE), HERE)]);
    network.follow();
    // A stream that goes on is written to every 15 seconds, so what counts is that it ends soon.
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut rest = String::new();
    let ended = stream.read_to_string(&mut rest);
    assert!(ended.is_ok() && rest.contains(r#"{"reason":"stopped"}"#), "what was open on the network this computer left ends: {rest}");
    assert_eq!(me(), 403);
    assert_eq!(send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": waiting}))).unwrap().0, 403, "a link waiting on the other network is cancelled");
    addresses.found(vec![behind(Some(HOME), HERE)]);
    network.follow();
    assert_eq!(me(), 200);
}

#[test]
fn a_code_made_for_the_network_works_there_alone() {
    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let _network = Network::start(lab.context.clone(), port, Addresses::of(&[HERE]).read());
    lab.context.access.lock().unwrap().add_address("https://my-mac.example.ts.net").unwrap();
    // Read off the plain HTTP of the network, it gives no token that works in other places.
    let made = code(&lab, &[Scope::Read, Scope::Operate], Some(&origin(HERE.ip, port)));
    for host in ["127.0.0.1:4000", "my-mac.example.ts.net"] {
        assert_eq!(lab.send(request("POST", "pair").header("Host", host).json(json!({"code": made, "bearer": true}))).0, 403, "{host}");
    }
    assert!(lab.context.access.lock().unwrap().clients().is_empty());
    // Nor at the listener on another network, though the owner allowed both.
    let other = Via::Network { origin: "http://10.0.0.7:4000".into(), network: "office".into() };
    let refused = lab.context.access.lock().unwrap().redeem(&made, "", "", &other, NOW).map(|_| ());
    assert_eq!(refused, Err(crate::client_access::model::PairRefusal::Invalid));
    assert_eq!(send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": made}))).unwrap().0, 200, "the tries did not spend it");
}

#[test]
fn a_network_that_cannot_be_opened_leaves_what_is_open() {
    use crate::client_access::{ClientAccess, Running};

    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let port = server.port();
    lab.context.access.lock().unwrap().set_enabled(true, Some(port)).unwrap();
    // 127.0.0.1 is taken by the server itself, so the network that has this address cannot be listened on.
    let addresses = Addresses::of(&[HERE]);
    let state = ClientAccess { context: lab.context.clone(), running: Mutex::new(Some(Running { server, network: None, progress: 0 })), problem: Mutex::default(), interfaces: addresses.read() };
    let (status, body, _) = lab.send(request("POST", "pair").json(json!({"code": lab.code(&[Scope::Read]), "bearer": true})));
    assert_eq!(status, 200, "{body}");
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    stream.write_all(&request("GET", "events").header("Host", &format!("127.0.0.1:{port}")).bearer(body["result"]["token"].as_str().unwrap()).wire()).unwrap();
    let mut buffer = [0u8; 4096];
    assert!(stream.read(&mut buffer).unwrap() > 0);

    let problem = state.set_networks(&[behind(Some(HOME), HERE).network()]).unwrap_err();
    assert!(problem.contains("in use by another program") && problem.ends_with("Nothing was changed."), "{problem}");
    assert!(lab.context.access.lock().unwrap().networks().is_empty());
    let mut rest = String::new();
    let quiet = loop {
        match stream.read(&mut buffer) {
            Ok(0) => break false,
            Ok(read) => rest.push_str(&String::from_utf8_lossy(&buffer[..read])),
            Err(_) => break true,
        }
    };
    assert!(quiet && !rest.contains("event: bye"), "the device stays connected: {rest}");
    assert_eq!(lab.context.hub.connected().values().sum::<u32>(), 1);
}

#[test]
fn a_port_in_use_on_the_network_is_said_and_taken_once_it_is_free() {
    let lab = Lab::new();
    let taken = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    allow(&lab, &[HERE]);
    let network = Network::start_with(lab.context.clone(), port, Addresses::of(&[HERE]).read(), Duration::from_millis(20));
    assert!(network.problem().contains(&format!("Port {port} on 127.0.0.1 is in use")), "{}", network.problem());
    assert!(!lab.context.access.lock().unwrap().open_at(&origin(HERE.ip, port)));
    drop(taken);
    let started = Instant::now();
    while !network.problem().is_empty() {
        assert!(started.elapsed() < Duration::from_secs(10), "{}", network.problem());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(send(HERE.ip, port, at(port, "GET", "ping")).unwrap().0, 204);
}

#[test]
fn guesses_from_the_network_slow_the_network_alone() {
    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let _network = Network::start(lab.context.clone(), port, Addresses::of(&[HERE]).read());
    let guess = || send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": "AAAAAAAAAAAA"}))).unwrap().0;
    let answers: Vec<u16> = (0..10).map(|_| guess()).collect();
    assert_eq!(answers, [403, 403, 403, 403, 403, 403, 403, 403, 429, 429]);
    // The owner still pairs at 127.0.0.1, and guesses there do not touch the network's own count.
    let (status, body, _) = lab.send(request("POST", "pair").json(json!({"code": lab.code(&[Scope::Read]), "bearer": true})));
    assert_eq!(status, 200, "{body}");
    lab.advance(5_000);
    assert_eq!([guess(), guess()], [403, 429]);
}

#[test]
fn a_devices_token_works_at_the_door_it_paired_at_and_the_cookie_says_it_is_plain_http() {
    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let _network = Network::start(lab.context.clone(), port, Addresses::of(&[HERE]).read());
    let own = origin(HERE.ip, port);
    // A code for another address does not work here, nor is it spent by the try.
    let elsewhere = code(&lab, &[Scope::Read], None);
    assert_eq!(send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": elsewhere, "bearer": true}))).unwrap().0, 403);
    let (status, body, _) = lab.send(request("POST", "pair").json(json!({"code": elsewhere, "bearer": true})));
    assert_eq!(status, 200, "{body}");
    let local = body["result"]["token"].as_str().unwrap().to_string();

    let (status, head, _) = send(HERE.ip, port, at(port, "POST", "pair").header("Origin", &own).json(json!({"code": code(&lab, &[Scope::Read], Some(&own))}))).unwrap();
    assert_eq!(status, 200, "{head}");
    let cookie = head.lines().find_map(|line| line.strip_prefix("Set-Cookie: ")).unwrap();
    assert!(cookie.contains("HttpOnly; SameSite=Strict") && !cookie.contains("Secure"), "a browser drops a Secure cookie on plain http: {cookie}");
    let cookie = cookie.split(';').next().unwrap();
    let token = cookie.split_once('=').unwrap().1;
    assert_eq!(send(HERE.ip, port, at(port, "GET", "me").cookie(cookie)).unwrap().0, 200);
    // Read off the network, it is no use at 127.0.0.1 or through the owner's HTTPS address in front of it.
    lab.context.access.lock().unwrap().add_address("https://my-mac.example.ts.net").unwrap();
    for host in ["127.0.0.1:4000", "my-mac.example.ts.net"] {
        for tried in [request("GET", "me").cookie(cookie), request("GET", "me").bearer(token)] {
            assert_eq!(lab.send(tried.header("Host", host)).0, 403, "{host}");
        }
    }
    // Nor does one given out elsewhere work on the network.
    assert_eq!(send(HERE.ip, port, at(port, "GET", "me").bearer(&local)).unwrap().0, 403);
    // Another site's page, and this computer's own name for itself, are refused here as well.
    assert_eq!(send(HERE.ip, port, at(port, "GET", "me").cookie(cookie).header("Origin", "http://evil.example")).unwrap().0, 403);
    assert_eq!(send(HERE.ip, port, request("GET", "me").header("Host", "evil.example").cookie(cookie)).unwrap().0, 421);
    assert_eq!(send(HERE.ip, port, at(port, "POST", "unpair").header("Cookie", cookie)).unwrap().0, 403, "a form cannot sign it out");
}

#[test]
fn what_needs_https_or_this_computer_stays_refused_on_the_network() {
    use crate::client_access::api::{Gate, Outcome, Routes};
    use crate::client_access::http::{Head, Response};

    struct Module(&'static str, &'static str);
    impl Routes for Module {
        fn kind(&self) -> &'static str {
            self.0
        }
        fn owns(&self, path: &str) -> bool {
            path == self.1
        }
        fn handle(&self, _: &Gate<'_>, _: &mut Head, _: &mut dyn std::io::Read) -> Outcome {
            Outcome::Answer(Response::result(&json!("reached")))
        }
    }

    let lab = Lab::new();
    let port = free_port();
    allow(&lab, &[HERE]);
    let _network = Network::start(lab.context.clone(), port, Addresses::of(&[HERE]).read());
    let own = origin(HERE.ip, port);
    lab.context.set_terminals(true, true).unwrap();
    let mut access = lab.context.access.lock().unwrap();
    assert!(access.pair_terminal("Phone", Some(&own), true, NOW).unwrap_err().contains("HTTPS"));
    assert!(access.pair_app("App", crate::linked_hosts::Access::Full, Some(&own), NOW).unwrap_err().contains("HTTPS"));
    assert!(access.pair_as("link", "Studio", vec![Scope::Read], Some(&own), NOW).unwrap_err().contains("HTTPS"));
    let terminal = access.pair_terminal("Phone", None, true, NOW).unwrap().code().expose().to_string();
    let app = access.pair_as("agent", "App", vec![Scope::Read], None, NOW).unwrap().code().expose().to_string();
    drop(access);
    for code in [&terminal, &app] {
        assert_eq!(send(HERE.ip, port, at(port, "POST", "pair").json(json!({"code": code}))).unwrap().0, 403);
    }
    // A terminal's cookie that somehow arrives here opens nothing.
    let (status, _, response) = lab.send(request("POST", "pair").json(json!({"code": terminal})));
    assert_eq!(status, 200);
    let cookie = response.header("Set-Cookie").unwrap().split(';').next().unwrap().to_string();
    assert_eq!(send(HERE.ip, port, at(port, "GET", "me").cookie(&cookie)).unwrap().0, 403);
    // The endpoints for outside apps and linked computers answer at 127.0.0.1 and not on the network.
    lab.mount(Arc::new(Module("agent", "/mcp")));
    lab.mount(Arc::new(Module("link", "/client/v1/x/link")));
    for path in ["/mcp", "/client/v1/x/link"] {
        assert_eq!(lab.send(request("POST", path)).0, 200, "{path}");
        let (status, _, body) = send(HERE.ip, port, at(port, "POST", path)).unwrap();
        assert_eq!((status, &body["error"]["code"]), (403, &json!("insecure_transport")), "{path}");
    }
}

#[test]
fn turning_client_access_off_and_a_policy_both_end_it() {
    let root = tempfile::tempdir().unwrap();
    let mut access = Access::open(root.path(), NOW);
    let home = vec!["192.168.1.0/24@a4:2b:00:00:00:01".to_string()];
    let there = || Via::Network { origin: "http://192.168.1.20:4242".into(), network: "192.168.1.0/24@a4:2b:00:00:00:01".into() };
    assert!(access.set_networks(home.clone()).unwrap_err().contains("Turn client access on first"));
    access.set_enabled(true, Some(4242)).unwrap();
    assert!(access.networks().is_empty(), "turning client access on does not open the network");
    access.set_networks(home.clone()).unwrap();
    assert_eq!(Access::open(root.path(), NOW).networks(), home, "the choice is kept over a restart");
    access.set_enabled(false, None).unwrap();
    access.set_enabled(true, None).unwrap();
    assert!(access.networks().is_empty());

    access.set_networks(home.clone()).unwrap();
    access.set_open_at(vec!["http://192.168.1.20:4242".into()]);
    let code = access.pair("Phone", vec![Scope::Read], Some("http://192.168.1.20:4242"), NOW).unwrap().code().expose().to_string();
    let (client, _) = access.redeem(&code, "", "", &there(), NOW).unwrap();
    assert_eq!(client.network.as_deref(), Some(home[0].as_str()));
    // A policy that keeps remote devices out ends it, revokes who came that way, and it stays off without the policy.
    let mut access = Access::open(root.path(), NOW);
    access.restrict(NOW, true, false, "Orchard").unwrap();
    assert!(access.networks().is_empty() && access.clients().is_empty() && access.denies(&there()));
    assert!(access.set_networks(home.clone()).unwrap_err().starts_with("Orchard allows client access through this computer's own address only."));
    let mut access = Access::open(root.path(), NOW);
    assert!(access.enabled() && access.networks().is_empty());
    // One that keeps local browsers out says nothing against devices on the network.
    access.restrict(NOW, false, true, "Orchard").unwrap();
    access.set_networks(home).unwrap();
    assert!(!access.denies(&there()));
}

#[test]
fn each_listener_counts_its_own_wrong_codes() {
    use crate::client_access::model::PairRefusal;

    let root = tempfile::tempdir().unwrap();
    let mut access = Access::open(root.path(), NOW);
    access.set_enabled(true, Some(4242)).unwrap();
    let via = |address: &str| Via::Network { origin: format!("http://{address}:4242"), network: address.into() };
    let (office, wifi) = (via("10.0.0.7"), via("192.168.1.20"));
    access.set_open_at(vec![office.shown(), wifi.shown()]);
    let made = access.pair("Phone", vec![Scope::Read], Some(&wifi.shown()), NOW).unwrap().code().expose().to_string();
    // A guest on the office network uses up its codes; the owner's phone on the Wi-Fi still pairs.
    let guesses: Vec<_> = (0..9).map(|_| access.redeem("AAAAAAAAAAAA", "", "", &office, NOW).unwrap_err()).collect();
    assert!(guesses[..8].iter().all(|refusal| *refusal == PairRefusal::Invalid) && matches!(guesses[8], PairRefusal::Slow(_)), "{guesses:?}");
    assert!(access.redeem(&made, "", "", &wifi, NOW).is_ok());
    // A look at the addresses that finds the same ones does not start the count again.
    access.set_open_at(vec![office.shown()]);
    assert!(matches!(access.redeem("AAAAAAAAAAAA", "", "", &office, NOW), Err(PairRefusal::Slow(_))));
}
