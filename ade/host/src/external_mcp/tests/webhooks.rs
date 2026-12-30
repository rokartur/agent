//! EXT-03 by webhook: the one place this module calls out. Off until the owner turns it on, and then only to the
//! origins the owner listed. The transport here is a stand-in: no test opens a connection.

use base64::Engine as _;
use serde_json::{Value, json};

use super::*;

const HOOK: &str = "https://hooks.example.test/in";

fn secret() -> String {
    format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode([7u8; 32]))
}

fn subscribe(bench: &Bench, token: &str, url: &str, extra: Value) -> Value {
    let mut params = json!({"name": "thread.run_settled", "delivery": {"mode": "webhook", "url": url, "secret": secret()}});
    for (key, value) in extra.as_object().cloned().unwrap_or_default() {
        params[key] = value;
    }
    bench.rpc(token, "events/subscribe", params)
}

fn allowed(bench: &Bench) -> String {
    bench.shared.set_webhooks(true).unwrap();
    bench.shared.allow_webhook_origin("https://hooks.example.test").unwrap();
    bench.fake.paired(READ)
}

fn value_of<'a>(headers: &'a [(String, String)], name: &str) -> &'a str {
    headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).unwrap_or_else(|| panic!("no {name}"))
}

/// Checks a delivery's signature as a receiver would (Standard Webhooks).
fn signed(headers: &[(String, String)], body: &str) -> bool {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &[7u8; 32]);
    let message = format!("{}.{}.{}", value_of(headers, "webhook-id"), value_of(headers, "webhook-timestamp"), body);
    let Some(tag) = value_of(headers, "webhook-signature").strip_prefix("v1,") else { return false };
    base64::engine::general_purpose::STANDARD.decode(tag).is_ok_and(|tag| ring::hmac::verify(&key, message.as_bytes(), &tag).is_ok())
}

#[test]
fn nothing_is_called_until_the_owner_turns_webhooks_on_and_names_the_host() {
    let bench = bench();
    let token = bench.fake.paired(READ);
    // Negative: off by default.
    let off = subscribe(&bench, &token, HOOK, json!({}));
    assert_eq!((off["error"]["code"].as_i64(), off["error"]["data"].clone()), (Some(-32026), json!({"feature": "deliveryMode", "value": "webhook"})));
    // On, with no host listed: still nowhere to call.
    bench.shared.set_webhooks(true).unwrap();
    let unlisted = subscribe(&bench, &token, HOOK, json!({}));
    assert_eq!((unlisted["error"]["code"].as_i64(), unlisted["error"]["message"].as_str()), (Some(-32602), Some("delivery.url is not allowed")));
    // The owner lists origins, not pages, and never a plain address outside this computer.
    for bad in ["http://hooks.example.test", "https://hooks.example.test/in", "https://user:pw@hooks.example.test", "ftp://hooks.example.test", "hooks.example.test", "http://192.168.1.4:8080", ""] {
        assert!(bench.shared.allow_webhook_origin(bad).is_err(), "{bad}");
    }
    bench.shared.allow_webhook_origin("https://Hooks.Example.test:443/").unwrap();
    bench.shared.allow_webhook_origin("http://127.0.0.1:8787").unwrap();
    assert_eq!(bench.shared.view(NOW).webhooks.origins, ["https://hooks.example.test", "http://127.0.0.1:8787"]);
    for other in [
        "https://other.example.test/in",
        "https://hooks.example.test.evil.test/in",
        "https://hooks.example.test:8443/in",
        "http://hooks.example.test/in",
        "http://127.0.0.1:9999/in",
        "https://user:pw@hooks.example.test/in",
        "not a url",
    ] {
        let refused = subscribe(&bench, &token, other, json!({}));
        assert_eq!(refused["error"]["message"], "delivery.url is not allowed", "{other}: one answer, whatever is wrong with it");
    }
    assert!(bench.wire.posts().is_empty(), "nothing was sent anywhere");
    // The setting is kept, and turning it off again forgets nothing but stops everything.
    let again = open(bench._root.path(), &bench.fake, &bench.wire);
    assert_eq!((again.view(NOW).webhooks.enabled, again.view(NOW).webhooks.origins.len()), (true, 2));
    bench.shared.forget_webhook_origin("http://127.0.0.1:8787").unwrap();
    assert_eq!(bench.shared.view(NOW).webhooks.origins, ["https://hooks.example.test"]);
}

#[test]
fn a_subscription_proves_the_receiver_first_and_lasts_an_hour_at_most() {
    let bench = bench();
    let token = allowed(&bench);
    let subscribed = subscribe(&bench, &token, HOOK, json!({"ttlMs": 10 * 60 * 60 * 1000}));
    assert!(subscribed.get("error").is_none(), "{subscribed}");
    let result = &subscribed["result"];
    let id = result["id"].as_str().unwrap();
    assert!(id.starts_with("sub_") && id.len() == 36, "{id}");
    assert_eq!(result["refreshBefore"], "2027-01-15T09:00:00.000Z", "ten hours were asked for: one is the most");
    assert_eq!((result["truncated"].as_bool(), result["cursor"].is_string()), (Some(false), true));
    // The receiver was asked to echo a challenge, signed with the secret it gave.
    let posts = bench.wire.posts.lock().unwrap().clone();
    assert_eq!(posts.len(), 1);
    let (url, headers, body) = &posts[0];
    assert_eq!(url, HOOK);
    let sent: Value = serde_json::from_str(body).unwrap();
    assert_eq!(sent["type"], "verification");
    assert!(sent["challenge"].as_str().unwrap().len() >= 43);
    assert!(signed(headers, body), "{headers:?}");
    assert_eq!(value_of(headers, "x-mcp-subscription-id"), id);
    assert_eq!(value_of(headers, "webhook-timestamp"), (NOW / 1000).to_string());
    assert!(value_of(headers, "webhook-id").starts_with("msg_verification_"));
    assert_eq!(value_of(headers, "content-type"), "application/json");
    let view = bench.shared.view(NOW).webhooks.subscriptions;
    assert_eq!((view.len(), view[0].event.as_str(), view[0].url.as_str(), view[0].expires), (1, "thread.run_settled", HOOK, NOW + 60 * 60_000));
    // The same subscription again renews it and says how deliveries go; the secret may change.
    bench.fake.advance(60_000);
    let renewed = subscribe(&bench, &token, HOOK, json!({"ttlMs": 1}));
    assert_eq!(renewed["result"]["id"], id);
    assert_eq!(renewed["result"]["refreshBefore"], "2027-01-15T08:02:00.000Z", "a minute is the least");
    assert_eq!(renewed["result"]["deliveryStatus"], json!({"active": true, "lastDeliveryAt": null, "lastError": null}));
    assert_eq!(bench.wire.posts().len(), 1, "a receiver that proved itself is not asked again");
    // Negative: a secret that is no secret, a mode this server does not have, and arguments it does not read.
    for (delivery, code) in [
        (json!({"mode": "webhook", "url": HOOK, "secret": "plain"}), -32602),
        (json!({"mode": "webhook", "url": HOOK, "secret": format!("whsec_{}", base64::engine::general_purpose::STANDARD.encode([1u8; 8]))}), -32602),
        (json!({"mode": "webhook", "url": HOOK}), -32602),
        (json!({"mode": "email", "url": HOOK, "secret": secret()}), -32602),
        (json!({"mode": "webhook", "secret": secret()}), -32602),
    ] {
        let refused = bench.rpc(&token, "events/subscribe", json!({"name": "thread.run_settled", "delivery": delivery}));
        assert_eq!(refused["error"]["code"], code, "{delivery}: {refused}");
    }
    assert_eq!(bench.rpc(&token, "events/subscribe", json!({"name": "nope", "delivery": {"mode": "webhook", "url": HOOK, "secret": secret()}}))["error"]["code"], -32023);
}
