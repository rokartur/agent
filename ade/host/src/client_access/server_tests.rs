//! The listener over real connections on 127.0.0.1, with the API's test app behind it.

use super::*;
use crate::client_access::api::tests::{Lab, Request, request};
use crate::client_access::{Scope, hub};
use std::io::{BufRead, BufReader};

struct Answer {
    status: u16,
}

impl Answer {
    fn of(bytes: &[u8]) -> Answer {
        let split = bytes.windows(4).position(|window| window == b"\r\n\r\n").expect("an answer has a head");
        let head = String::from_utf8_lossy(&bytes[..split]);
        let status = head.split(' ').nth(1).and_then(|status| status.parse().ok()).expect("a status");
        Answer { status }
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

#[test]
fn closing_a_quiet_tab_frees_its_stream_but_a_client_that_only_reads_keeps_its_own() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let cookie = lab.browser(&[Scope::Read]);
    let open = |status| {
        let mut stream = connect(server.port());
        stream.write_all(&request("GET", "events").cookie(&cookie).wire()).unwrap();
        let mut reader = BufReader::new(stream);
        let mut answer = String::new();
        while !answer.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut answer).unwrap(), 0);
        }
        assert_eq!(Answer::of(answer.as_bytes()).status, status);
        if status == 200 {
            // Read the whole hello so closing the tab sends a FIN, without resetting unread data.
            while !answer.ends_with("\n\n") {
                assert_ne!(reader.read_line(&mut answer).unwrap(), 0);
            }
            assert!(answer.contains("event: hello\n"));
        }
        reader
    };
    let mut tabs: Vec<_> = (0..hub::MAX_STREAMS_PER_CLIENT).map(|_| open(200)).collect();
    tabs[0].get_ref().shutdown(Shutdown::Write).unwrap();
    drop(open(429));
    drop(tabs.pop());
    let started = Instant::now();
    while lab.context.hub.connected().values().sum::<u32>() as usize > tabs.len() {
        assert!(started.elapsed() < Duration::from_secs(5), "the closed tab still counts against the limit");
        std::thread::sleep(Duration::from_millis(10));
    }
    tabs.push(open(200));
    drop(open(429));
    lab.context.stopped();
    for mut tab in tabs {
        let mut rest = String::new();
        tab.read_to_string(&mut rest).unwrap();
        assert!(rest.contains(r#"{"reason":"stopped"}"#), "an open tab stopped early: {rest}");
    }
}

#[test]
fn a_reader_that_closes_after_two_pings_gives_back_its_slot_before_the_heartbeat() {
    let lab = Lab::new();
    let server = Server::start(lab.context.clone(), 0).unwrap();
    let mut socket = connect(server.port());
    socket.write_all(&request("GET", "events").cookie(&lab.browser(&[Scope::Read])).wire()).unwrap();
    socket.shutdown(Shutdown::Write).unwrap();
    socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut reader = BufReader::new(socket);
    let mut event = || {
        let mut text = String::new();
        while !text.ends_with("\n\n") {
            assert_ne!(reader.read_line(&mut text).unwrap(), 0);
        }
        text
    };
    assert!(event().contains("event: hello\n"));
    // A forwarder can keep reading after FIN. Even an ordinary update can succeed before it closes.
    assert!(event().starts_with("event: ping\n"));
    assert!(event().starts_with("event: ping\n"));
    lab.context.hub.sessions_changed();
    assert!(event().starts_with("event: sessions\n"));
    drop(reader);
    let started = Instant::now();
    while !lab.context.hub.is_empty() {
        assert!(started.elapsed() < Duration::from_secs(5), "the closed reader still counts against the limit");
        std::thread::sleep(Duration::from_millis(10));
    }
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
