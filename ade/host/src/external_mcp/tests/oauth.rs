//! EXT-01 and EXT-02: discovery, registration, the sign-in a person approves, the token, and revocation.

use serde_json::{Value, json};

use super::*;

pub const VERIFIER: &str = "a-verifier-of-forty-three-characters-or-more-0123456789";
const PAGE: &[(&str, &str)] = &[("x-agent-client", "1"), ("sec-fetch-site", "same-origin"), ("origin", LOCAL)];

pub fn challenge(verifier: &str) -> String {
    base64url(&sha256(verifier))
}

/// One sign-in, from the client's registration to its token.
pub struct Flow {
    pub client_id: String,
    pub redirect_uri: String,
    pub request: String,
}

pub fn register(bench: &Bench, name: &str, redirects: &[&str]) -> Response {
    bench.post_json(
        "/oauth/mcp/register",
        &[],
        &json!({"client_name": name, "redirect_uris": redirects, "token_endpoint_auth_method": "none", "grant_types": ["authorization_code"], "response_types": ["code"]}),
    )
}

pub fn authorize_target(client_id: &str, redirect_uri: &str, extra: &[(&str, &str)]) -> String {
    let mut pairs = vec![
        ("response_type", "code"),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("code_challenge_method", "S256"),
        ("state", "st-1"),
        ("scope", "orchestration:read orchestration:operate"),
    ];
    let challenge = challenge(VERIFIER);
    pairs.push(("code_challenge", &challenge));
    for (key, value) in extra {
        pairs.retain(|(known, _)| known != key);
        if !value.is_empty() {
            pairs.push((key, value));
        }
    }
    format!("/oauth/mcp/authorize?{}", pairs.iter().map(|(key, value)| format!("{key}={}", escape(value))).collect::<Vec<_>>().join("&"))
}

fn param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    super::super::access::form(query)?.into_iter().find(|(key, _)| key == name).map(|(_, value)| value)
}

impl Flow {
    pub fn start(bench: &Bench, name: &str, redirect_uri: &str) -> Flow {
        let registered = register(bench, name, &[redirect_uri]);
        assert_eq!(registered.status, 201, "{}", text(&registered));
        let client_id = json_of(&registered)["client_id"].as_str().unwrap().to_string();
        let sent = bench.get(&authorize_target(&client_id, redirect_uri, &[]));
        assert_eq!(sent.status, 302, "{}", text(&sent));
        let location = header(&sent, "location").unwrap().to_string();
        assert!(location.starts_with("/connect-agent?request="), "{location}");
        Flow { client_id, redirect_uri: redirect_uri.into(), request: param(&location, "request").unwrap() }
    }

    pub fn decide(&self, bench: &Bench, body: Value) -> Response {
        bench.post_json("/oauth/mcp/decision", PAGE, &body)
    }

    /// Approves with the owner's code, as the consent page does: the address the browser is sent to.
    pub fn approve(&self, bench: &Bench, code: &str) -> String {
        let decided = self.decide(bench, json!({"request": self.request, "decision": "approve", "code": code}));
        assert_eq!(decided.status, 200, "{}", text(&decided));
        json_of(&decided)["result"]["redirect"].as_str().unwrap().to_string()
    }

    pub fn token(&self, bench: &Bench, code: &str, verifier: &str) -> Response {
        bench.post_form("/oauth/mcp/token", &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", verifier), ("client_id", &self.client_id), ("redirect_uri", &self.redirect_uri)])
    }

    pub fn exchange(&self, bench: &Bench, redirect: &str) -> Value {
        let exchanged = self.token(bench, &param(redirect, "code").unwrap(), VERIFIER);
        assert_eq!(exchanged.status, 200, "{}", text(&exchanged));
        json_of(&exchanged)
    }
}

#[test]
fn registration_signs_a_client_and_refuses_a_redirect_that_leaves_https_or_this_computer() {
    let bench = bench();
    let registered = register(&bench, "  Claude\u{7} Code  ", &["http://127.0.0.1/callback", "http://localhost:8976/cb", "http://[::1]/cb", "https://app.example.test/cb?x=1"]);
    assert_eq!(registered.status, 201, "{}", text(&registered));
    assert_eq!(header(&registered, "cache-control"), Some("no-store"));
    let body = json_of(&registered);
    assert_eq!(body["client_name"], "Claude Code", "one clean line");
    assert_eq!(body["token_endpoint_auth_method"], "none");
    assert_eq!(body["grant_types"], json!(["authorization_code"]));
    assert!(body.get("client_secret").is_none());
    let client_id = body["client_id"].as_str().unwrap();
    assert_eq!(client_id.split('.').count(), 2, "what was registered, and its signature");
    assert!(std::fs::read_dir(bench._root.path()).unwrap().next().is_some(), "the signing key is kept, so a registration outlives a restart");
    // A name is optional.
    assert_eq!(json_of(&bench.post_json("/oauth/mcp/register", &[], &json!({"redirect_uris": ["http://127.0.0.1/cb"]})))["client_name"], "MCP client");
    // Negative: each of these would send a code somewhere a person did not see, or to a page.
    for bad in [
        json!(["http://example.test/cb"]),
        json!(["http://192.168.1.20/cb"]),
        json!(["javascript:alert(1)"]),
        json!(["cursor://callback"]),
        json!(["https://user:pw@app.example.test/cb"]),
        json!(["https://app.example.test/cb#frag"]),
        json!(["/relative"]),
        json!([]),
        json!("https://app.example.test/cb"),
        json!((0..9).map(|n| format!("https://app.example.test/{n}")).collect::<Vec<_>>()),
    ] {
        let refused = bench.post_json("/oauth/mcp/register", &[], &json!({"client_name": "App", "redirect_uris": bad}));
        assert_eq!((refused.status, json_of(&refused)["error"].as_str()), (400, Some("invalid_redirect_uri")), "{bad}");
    }
    // A client that wants a secret, or another grant, is told this server has none.
    let secret = bench.post_json("/oauth/mcp/register", &[], &json!({"redirect_uris": ["http://127.0.0.1/cb"], "token_endpoint_auth_method": "client_secret_basic"}));
    assert_eq!((secret.status, json_of(&secret)["error"].as_str()), (400, Some("invalid_client_metadata")));
    let grant = bench.post_json("/oauth/mcp/register", &[], &json!({"redirect_uris": ["http://127.0.0.1/cb"], "grant_types": ["client_credentials"]}));
    assert_eq!(json_of(&grant)["error"], "invalid_client_metadata");
    assert_eq!(bench.send("POST", "/oauth/mcp/register", &[], b"not json").now().status, 400);
    assert_eq!(bench.send("GET", "/oauth/mcp/register", &[], b"").now().status, 405);
}

#[test]
fn a_registration_survives_a_restart_and_a_forged_one_never_reaches_a_redirect() {
    let bench = bench();
    let client_id = json_of(&register(&bench, "App", &["https://app.example.test/cb"]))["client_id"].as_str().unwrap().to_string();
    // The same data folder after a restart: the client id still verifies.
    let again = open(bench._root.path(), &bench.fake, &bench.wire);
    let sent = send(&again, &bench.fake, "GET", &authorize_target(&client_id, "https://app.example.test/cb", &[]), &[], b"").now();
    assert_eq!(sent.status, 302);
    // Negative: a client id altered to add a redirect, one signed by another installation, and noise.
    let (payload, signature) = client_id.split_once('.').unwrap();
    let forged = base64url(json!({"v": 1, "n": "App", "r": ["https://evil.example.test/cb"]}).to_string().as_bytes());
    let other = super::bench();
    let foreign = json_of(&register(&other, "App", &["https://evil.example.test/cb"]))["client_id"].as_str().unwrap().to_string();
    for bad in [format!("{forged}.{signature}"), format!("{payload}.{}", "A".repeat(43)), foreign, "nonsense".to_string(), String::new()] {
        let refused = bench.get(&authorize_target(&bad, "https://evil.example.test/cb", &[]));
        assert_eq!(refused.status, 400, "{bad}");
        assert!(header(&refused, "location").is_none(), "an error is shown, never sent to an address the request named");
        assert!(header(&refused, "content-type").unwrap().starts_with("text/html"));
        assert!(header(&refused, "content-security-policy").unwrap().contains("default-src 'none'"));
        assert!(!text(&refused).contains("evil.example.test"), "the page does not repeat what the request said");
    }
    assert!(bench.shared.pending(NOW).is_empty());
}

#[test]
fn a_sign_in_code_approves_once_and_the_token_is_the_paired_client() {
    let bench = bench();
    let flow = Flow::start(&bench, "Claude Code", "http://127.0.0.1:53123/callback");
    let code = bench.fake.code(READ);
    let redirect = flow.approve(&bench, &code.to_lowercase().replace('-', " "));
    assert!(redirect.starts_with("http://127.0.0.1:53123/callback?"), "{redirect}");
    assert_eq!(param(&redirect, "state").as_deref(), Some("st-1"));
    assert_eq!(param(&redirect, "iss").as_deref(), Some(LOCAL), "RFC 9207: the client learns who answered");
    assert!(param(&redirect, "code").unwrap().len() >= 43);
    assert!(bench.shared.pending(NOW).is_empty(), "the sign-in is over");
    let clients = bench.fake.clients();
    assert_eq!((clients.len(), clients[0].label.as_str(), clients[0].kind.as_str()), (1, "Claude Code", "agent"), "paired under the app's name, as an agent");
    let exchanged = flow.token(&bench, &param(&redirect, "code").unwrap(), VERIFIER);
    assert_eq!(exchanged.status, 200, "{}", text(&exchanged));
    assert_eq!((header(&exchanged, "cache-control"), header(&exchanged, "pragma")), (Some("no-store"), Some("no-cache")));
    let token = json_of(&exchanged);
    assert_eq!(token["token_type"], "Bearer");
    assert_eq!(token["scope"], "orchestration:read", "what the owner's code granted, not what the client asked for");
    assert_eq!(token["expires_in"], 30 * 24 * 60 * 60);
    assert!(token.get("refresh_token").is_none());
    let access = token["access_token"].as_str().unwrap();
    assert_eq!(bench.rpc(access, "ping", json!({}))["result"], json!({}), "the token works on the endpoint");
    // Negative: the code that approved is spent, and the sign-in is gone with it.
    let again = flow.decide(&bench, json!({"request": flow.request, "decision": "approve", "code": code}));
    assert_eq!((again.status, json_of(&again)["error"]["code"].as_str()), (404, Some("not_found")));
    assert_eq!(bench.fake.clients().len(), 1);
}

#[test]
fn a_code_that_carries_more_than_an_outside_app_is_given_pairs_nothing() {
    // An outside app holds reading and operating at most. A code of its kind made with more, wherever it came
    // from, signs nothing in: the client it made is revoked with the refusal.
    let bench = bench();
    let flow = Flow::start(&bench, "Greedy app", "http://127.0.0.1:53123/callback");
    for scopes in [&["orchestration:read", "diagnostics:read"][..], &["orchestration:read", "orchestration:operate", "filesystem:read"][..]] {
        let code = bench.fake.code(scopes);
        let refused = flow.decide(&bench, json!({"request": flow.request, "decision": "approve", "code": code}));
        assert_eq!((refused.status, json_of(&refused)["error"]["code"].as_str()), (403, Some("scope")), "{}", text(&refused));
        assert!(!text(&refused).contains(&code), "the answer does not repeat the code");
        assert!(bench.fake.clients().is_empty(), "nothing stays paired");
    }
    assert_eq!(bench.fake.signed_out().len(), 2, "what each code made was revoked");
    // The sign-in still waits: a code with what an outside app is given finishes it.
    let redirect = flow.approve(&bench, &bench.fake.code(OPERATE));
    let token = flow.exchange(&bench, &redirect);
    assert_eq!(token["scope"], "orchestration:read orchestration:operate");
    // Negative: the app asking for more in `scope` is shown, and given, none of it.
    let registered = json_of(&register(&bench, "Asks for much", &["http://127.0.0.1:53124/callback"]));
    let sent = bench.get(&authorize_target(registered["client_id"].as_str().unwrap(), "http://127.0.0.1:53124/callback", &[("scope", "orchestration:read diagnostics:read filesystem:read admin")]));
    assert_eq!(sent.status, 302, "{}", text(&sent));
    let asked = bench.shared.view(bench.fake.now()).pending.into_iter().find(|pending| pending.app == "Asks for much").unwrap().asked;
    assert_eq!(asked, ["orchestration:read"]);
}

#[test]
fn an_authorization_code_works_once_and_a_failed_exchange_unpairs_what_it_stood_for() {
    let bench = bench();
    let flow = Flow::start(&bench, "App", "http://127.0.0.1:1/cb");
    let code = bench.fake.code(OPERATE);
    let redirect = flow.approve(&bench, &code);
    let auth = param(&redirect, "code").unwrap();
    // Negative: the wrong verifier spends the code.
    let wrong = flow.token(&bench, &auth, "another-verifier-of-forty-three-characters-or-more-01234");
    assert_eq!((wrong.status, json_of(&wrong)["error"].as_str()), (400, Some("invalid_grant")));
    assert!(bench.fake.clients().is_empty(), "the client the code stood for is unpaired: nobody holds its token");
    assert_eq!(bench.fake.signed_out().len(), 1);
    let late = flow.token(&bench, &auth, VERIFIER);
    assert_eq!(json_of(&late)["error"], "invalid_grant", "the right verifier comes too late");
    // A code is also bound to the client and the redirect it was made for.
    let second = Flow::start(&bench, "App", "http://127.0.0.1:1/cb");
    let redirect = second.approve(&bench, &bench.fake.code(OPERATE));
    let auth = param(&redirect, "code").unwrap();
    let other = bench.post_form(
        "/oauth/mcp/token",
        &[("grant_type", "authorization_code"), ("code", &auth), ("code_verifier", VERIFIER), ("client_id", &second.client_id), ("redirect_uri", "http://127.0.0.1:1/other")],
    );
    assert_eq!(json_of(&other)["error"], "invalid_grant");
    assert!(bench.fake.clients().is_empty());
    // And a used one cannot be used again.
    let third = Flow::start(&bench, "App", "http://127.0.0.1:1/cb");
    let redirect = third.approve(&bench, &bench.fake.code(OPERATE));
    let token = third.exchange(&bench, &redirect);
    let replay = third.token(&bench, &param(&redirect, "code").unwrap(), VERIFIER);
    assert_eq!(json_of(&replay)["error"], "invalid_grant");
    assert_eq!(bench.rpc(token["access_token"].as_str().unwrap(), "ping", json!({}))["result"], json!({}), "the first exchange stands");
    for (pairs, error) in [
        (vec![("grant_type", "refresh_token")], "unsupported_grant_type"),
        (vec![("grant_type", "authorization_code"), ("code", "x")], "invalid_request"),
        (vec![("grant_type", "authorization_code"), ("code", "x"), ("code_verifier", "short"), ("client_id", "c"), ("redirect_uri", "r")], "invalid_request"),
        (vec![("grant_type", "authorization_code"), ("code", "unknown"), ("code_verifier", VERIFIER), ("client_id", "c"), ("redirect_uri", "r")], "invalid_grant"),
    ] {
        let refused = bench.post_form("/oauth/mcp/token", &pairs);
        assert_eq!((refused.status, json_of(&refused)["error"].as_str()), (400, Some(error)), "{pairs:?}");
    }
    assert_eq!(bench.send("POST", "/oauth/mcp/token", &[], b"a=%zz").now().status, 400);
}

#[test]
fn a_decision_comes_from_the_consent_page_or_not_at_all() {
    let bench = bench();
    let flow = Flow::start(&bench, "App", "http://127.0.0.1:1/cb");
    let code = bench.fake.code(OPERATE);
    let body = json!({"request": flow.request, "decision": "approve", "code": code});
    // Negative: a form or a script of another page cannot add the header, and a browser says where a request is from.
    let bare = bench.post_json("/oauth/mcp/decision", &[], &body);
    assert_eq!((bare.status, json_of(&bare)["error"]["code"].as_str()), (403, Some("origin")));
    let cross = bench.post_json("/oauth/mcp/decision", &[("x-agent-client", "1"), ("sec-fetch-site", "cross-site")], &body);
    assert_eq!(cross.status, 403);
    let sibling = bench.post_json("/oauth/mcp/decision", &[("x-agent-client", "1"), ("sec-fetch-site", "same-site")], &body);
    assert_eq!(sibling.status, 403);
    assert_eq!(bench.send("GET", "/oauth/mcp/decision", &[], b"").now().status, 405);
    assert!(bench.fake.clients().is_empty());
    assert!(flow.approve(&bench, &code).contains("code="), "the code was not spent by the refusals");
}
