//! The listener over real connections on 127.0.0.1, with the API's test app behind it.

use super::*;
use crate::client_access::api::tests::{Lab, Request, request};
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
