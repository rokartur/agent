//! Network access over real connections. A test's own list of addresses stands in for this computer's: 127.0.0.1, on
//! a port of its own, is the address on the network, so the tests need no network. One test uses a real private
//! address of the computer it runs on, when there is one, while it runs.

use super::*;
use crate::client_access::address::Via;
use crate::client_access::api::tests::{Lab, NOW, Request, request};
use crate::client_access::scope::Scope;
use serde_json::{Value, json};
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpStream};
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
fn what_was_paired_on_one_allowed_network_is_no_use_on_another() {
    let lab = Lab::new();
    let listener = TcpListener::bind((HERE.ip, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    // A program this app is starting has such a copy until its `exec`: the port cannot be closed and opened again.
    let _copy = listener.try_clone().unwrap();
    allow_found(&lab, &[behind(Some(HOME), HERE), behind(Some(CAFE), HERE)]);
    let addresses = Addresses::default();
    let network = Network::start_with(lab.context.clone(), port, addresses.read(), Duration::from_secs(3600));
    let home = behind(Some(HOME), HERE).network();
    let server = Server::listen(lab.context.clone(), Door::Network { lan: HERE, network: home.clone(), port }, listener, api::PING).unwrap();
    network.shared.open.lock().unwrap().servers.push(Listening { lan: HERE, network: home, unread: 0, server });
    addresses.set(&[HERE]);
    network.follow();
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
    assert_eq!(network.problem(), "");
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
