//! EXT-03 by webhook: the one place this module calls out. Off until the owner turns it on, and then only to the
//! origins the owner listed. The transport here is a stand-in: no test opens a connection.

use base64::Engine as _;
use serde_json::{Value, json};

use super::events::{poll, start, turn_end};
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

#[test]
fn an_event_is_delivered_signed_and_a_failed_delivery_is_tried_again() {
    let bench = bench();
    let token = allowed(&bench);
    let subscribed = subscribe(&bench, &token, HOOK, json!({"arguments": {"threadIds": ["s1"]}}));
    let id = subscribed["result"]["id"].as_str().unwrap().to_string();
    bench.fake.publish("s2", 1, turn_end());
    bench.fake.publish("s1", 7, turn_end());
    let posts = eventually("the delivery", || Some(bench.wire.posts.lock().unwrap().clone()).filter(|posts| posts.len() >= 2));
    let (url, headers, body) = &posts[1];
    assert_eq!(url, HOOK);
    assert!(signed(headers, body));
    let sent: Value = serde_json::from_str(body).unwrap();
    assert_eq!((sent["name"].as_str(), sent["data"]["threadId"].as_str(), sent["timestamp"].as_str()), (Some("thread.run_settled"), Some("s1"), Some("2027-01-15T08:00:00.000Z")));
    let event_id = format!("evt_{}", &base64url(&sha256("s1:7:thread.run_settled"))[..22]);
    let delivery_id = format!("evt_{}", &base64url(&sha256(&format!("{id}\0{event_id}")))[..22]);
    assert_eq!((sent["eventId"].as_str(), value_of(headers, "webhook-id")), (Some(delivery_id.as_str()), delivery_id.as_str()), "one id per subscription and event: a receiver drops a repeat");
    assert!(sent["cursor"].is_string());
    assert_eq!(bench.wire.posts().len(), 2, "the other thread's event was not sent");
    // The receiver is down: the delivery waits half a minute and is sent again, signed afresh.
    bench.wire.script(vec![Err(Unreached::Timeout), Ok(Posted { status: 503, body: Vec::new() })]);
    bench.fake.publish("s1", 9, turn_end());
    eventually("the first attempt", || (bench.wire.posts().len() == 3).then_some(()));
    bench.fake.advance(29_000);
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(bench.wire.posts().len(), 3, "not before its time");
    bench.fake.advance(1_000);
    eventually("the second attempt", || (bench.wire.posts().len() == 4).then_some(()));
    // The worker writes why an attempt failed once the receiver has answered: the post is seen a moment before.
    eventually("the failure is told to the owner", || (bench.shared.view(bench.fake.now()).webhooks.subscriptions[0].last_error == "http_5xx").then_some(()));
    bench.fake.advance(60_000);
    let posts = eventually("the third attempt", || Some(bench.wire.posts.lock().unwrap().clone()).filter(|posts| posts.len() == 5));
    assert_eq!(value_of(&posts[2].1, "webhook-id"), value_of(&posts[4].1, "webhook-id"));
    assert_ne!(value_of(&posts[2].1, "webhook-timestamp"), value_of(&posts[4].1, "webhook-timestamp"));
    assert!(signed(&posts[4].1, &posts[4].2));
    let status = eventually("the delivery is recorded", || {
        Some(subscribe(&bench, &token, HOOK, json!({"arguments": {"threadIds": ["s1"]}}))["result"]["deliveryStatus"].clone()).filter(|status| status["lastError"].is_null())
    });
    assert_eq!(status["lastDeliveryAt"], "2027-01-15T08:01:30.000Z");
    // Negative: a receiver that says "gone" is not asked again for that event.
    bench.wire.script(vec![Ok(Posted { status: 410, body: Vec::new() })]);
    bench.fake.publish("s1", 11, turn_end());
    eventually("the refusal", || (bench.wire.posts().len() == 6).then_some(()));
    bench.fake.advance(10 * 60_000);
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(bench.wire.posts().len(), 6);
}

#[test]
fn a_subscription_ends_with_its_lease_its_client_or_the_owners_switch() {
    let bench = bench();
    let token = allowed(&bench);
    let unsubscribe = |token: &str| bench.rpc(token, "events/unsubscribe", json!({"name": "thread.run_settled", "delivery": {"mode": "webhook", "url": HOOK}}));
    // Unsubscribed by the client.
    subscribe(&bench, &token, HOOK, json!({}));
    assert_eq!(unsubscribe(&token)["result"]["resultType"], "complete");
    let again = unsubscribe(&token);
    assert_eq!((again["error"]["code"].as_i64(), again["error"]["data"]["kind"].as_str()), (Some(-32023), Some("subscription")));
    assert!(bench.shared.view(bench.fake.now()).webhooks.subscriptions.is_empty());
    // Past its lease.
    subscribe(&bench, &token, HOOK, json!({}));
    bench.fake.advance(15 * 60_000 + 1);
    eventually("the lease ends", || bench.shared.view(bench.fake.now()).webhooks.subscriptions.is_empty().then_some(()));
    bench.fake.publish("s1", 1, turn_end());
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert!(bench.wire.bodies().iter().all(|body| body["type"] == "verification"), "nothing is delivered after the lease");
    // Revoked: the receiver is told once, and nothing follows.
    subscribe(&bench, &token, HOOK, json!({}));
    let before = bench.wire.posts().len();
    bench.fake.revoke(&token);
    let last = eventually("the receiver is told", || bench.wire.bodies().into_iter().skip(before).find(|body| body["type"] == "terminated"));
    assert_eq!(last["error"], json!({"code": -32024, "message": "Access revoked"}));
    eventually("it is forgotten", || bench.shared.view(bench.fake.now()).webhooks.subscriptions.is_empty().then_some(()));
    // The owner turns webhooks off: every subscription ends without another call.
    let other = bench.fake.paired(READ);
    subscribe(&bench, &other, HOOK, json!({}));
    let before = bench.wire.posts().len();
    bench.shared.set_webhooks(false).unwrap();
    assert!(bench.shared.view(bench.fake.now()).webhooks.subscriptions.is_empty());
    bench.fake.publish("s1", 2, turn_end());
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(bench.wire.posts().len(), before);
    assert_eq!(subscribe(&bench, &other, HOOK, json!({}))["error"]["code"], -32026);
    // So does taking the receiver's origin off the list.
    bench.shared.set_webhooks(true).unwrap();
    subscribe(&bench, &other, HOOK, json!({}));
    bench.shared.forget_webhook_origin("https://hooks.example.test").unwrap();
    assert!(bench.shared.view(bench.fake.now()).webhooks.subscriptions.is_empty());
}

#[test]
fn a_receiver_that_fails_the_challenge_is_not_subscribed_and_not_asked_again_at_once() {
    let bench = bench();
    let token = allowed(&bench);
    bench.wire.script(vec![Ok(Posted { status: 200, body: br#"{"challenge":"something else"}"#.to_vec() })]);
    let failed = subscribe(&bench, &token, HOOK, json!({}));
    assert_eq!((failed["error"]["code"].as_i64(), failed["error"]["data"]["reason"].as_str()), (Some(-32027), Some("challenge_failed")));
    assert!(bench.shared.view(NOW).webhooks.subscriptions.is_empty());
    let cached = subscribe(&bench, &token, HOOK, json!({}));
    assert_eq!(cached["error"]["data"]["reason"], "challenge_failed");
    assert_eq!(bench.wire.posts().len(), 1, "the failure is remembered for five minutes");
    for (answer, reason) in [
        (Err(Unreached::Refused), "connection_refused"),
        (Err(Unreached::Timeout), "timeout"),
        (Err(Unreached::Tls), "tls_error"),
        (Ok(Posted { status: 404, body: Vec::new() }), "http_4xx"),
        (Ok(Posted { status: 302, body: Vec::new() }), "http_4xx"),
        (Ok(Posted { status: 500, body: Vec::new() }), "http_5xx"),
    ] {
        bench.fake.advance(5 * 60_000 + 1);
        bench.wire.script(vec![answer]);
        assert_eq!(subscribe(&bench, &token, HOOK, json!({}))["error"]["data"]["reason"], reason);
    }
    bench.fake.advance(5 * 60_000 + 1);
    assert!(subscribe(&bench, &token, HOOK, json!({})).get("error").is_none(), "and a receiver that recovers is taken");
}

#[test]
fn subscriptions_are_few_per_client() {
    let bench = bench();
    let token = allowed(&bench);
    for n in 0..8 {
        let subscribed = subscribe(&bench, &token, &format!("{HOOK}/{n}"), json!({}));
        assert!(subscribed.get("error").is_none(), "{n}: {subscribed}");
    }
    let full = subscribe(&bench, &token, &format!("{HOOK}/8"), json!({}));
    assert_eq!((full["error"]["code"].as_i64(), full["error"]["data"].clone()), (Some(-32025), json!({"limit": "subscriptions", "max": 8})));
    assert!(subscribe(&bench, &token, &format!("{HOOK}/3"), json!({})).get("error").is_none(), "renewing one it holds is not a new one");
    // A poll goes on beside them: the same feed serves both.
    let cursor = start(&bench, &token, "thread.run_settled");
    bench.fake.publish("s1", 1, turn_end());
    eventually("the poll sees it", || Some(poll(&bench, &token, json!({"name": "thread.run_settled", "cursor": cursor}))).filter(|polled| polled["events"].as_array().unwrap().len() == 1));
    assert_eq!(bench.fake.feeds(), 1);
    bench.shared.stop();
}
