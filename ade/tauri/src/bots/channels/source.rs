//! How each kind of channel is read and written. Everything goes through curl, with the secret in the config it reads
//! from stdin, never in an argument or a file.

use std::path::Path;

use ade_core::log::redact;
use base64::Engine as _;
use serde_json::{Value, json};

use super::{Channel, ChannelKind, Incoming};
use crate::forge::{curl, secret};

/// Pages of one look. What is beyond comes with the next one.
const PAGES: usize = 10;
/// Slack threads one look reads.
const THREADS: usize = 30;
/// How many seconds before the last look a Slack message may be whose thread is still followed: a week.
const THREADS_OF: u64 = 7 * 24 * 60 * 60;
/// A look goes up to this long ago, so that nothing written while it runs falls between two of its requests.
const HOLD: u64 = 2_000;
/// Emails one look opens.
const EMAILS: usize = 20;
/// A transcript that was written to in this time is not whole yet.
const SETTLED: u64 = 60_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// The other side refused the sign-in: asking again changes nothing.
    Access(String),
    Other(String),
}

impl Trouble {
    pub fn text(&self) -> String {
        match self {
            Trouble::Access(why) => format!("Access was refused: {} Nothing is read or sent until you save this channel again.", redact(why)),
            Trouble::Other(why) => redact(why),
        }
    }
}

/// The way out of this computer; the tests have another.
pub trait Wire {
    fn secret(&self, reference: &str) -> Result<String, Trouble>;
    /// Runs curl with `config` on its stdin. `upload` is what it sends, for an email.
    fn call(&self, config: &str, upload: Option<&[u8]>) -> Result<String, Trouble>;
}

pub struct Real;

impl Wire for Real {
    fn secret(&self, reference: &str) -> Result<String, Trouble> {
        secret(reference).map_err(Trouble::Other)
    }

    fn call(&self, config: &str, upload: Option<&[u8]>) -> Result<String, Trouble> {
        let mut config = config.to_string();
        let file = match upload {
            Some(bytes) => {
                let path = std::env::temp_dir().join(format!("ade-mail-{}-{}", std::process::id(), crate::ipc::new_id()));
                write_own(&path, bytes).map_err(|error| Trouble::Other(format!("The email could not be written: {error}")))?;
                config.push_str(&format!("upload-file = \"{}\"\n", quoted(&path.to_string_lossy())));
                Some(path)
            }
            None => None,
        };
        let output = curl(&config);
        if let Some(file) = file {
            let _ = std::fs::remove_file(file);
        }
        let output = output.map_err(Trouble::Other)?;
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        // 67 is a refused login of IMAP or SMTP.
        match output.status.code() {
            Some(0) => {}
            Some(67) => return Err(Trouble::Access("the login was denied.".into())),
            _ => return Err(Trouble::Other(format!("It could not be reached: {}", String::from_utf8_lossy(&output.stderr).trim()))),
        }
        let (body, code) = said.rsplit_once("\nADE_HTTP=").unwrap_or((&said, "0"));
        match code.trim().parse::<u16>().unwrap_or(0) {
            // An email server gives no HTTP status, or its own of 200 and above.
            0 | 200..=399 => Ok(body.into()),
            status @ (401 | 403) => Err(Trouble::Access(format!("the server answered {status}."))),
            429 => Err(Trouble::Other("It asked to be left alone for a while.".into())),
            status => Err(Trouble::Other(format!("It answered {status}: {}", body.chars().take(200).collect::<String>()))),
        }
    }
}

/// A new file only this user can read.
fn write_own(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}

/// `text` inside a curl config's double quotes.
fn quoted(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")
}

fn encoded(text: &str) -> String {
    text.bytes().map(|byte| if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn http(wire: &dyn Wire, url: &str, token: Option<&str>, body: Option<(&str, String)>) -> Result<String, Trouble> {
    let mut config = format!("url = \"{}\"\nproto = \"=https\"\nwrite-out = \"\\nADE_HTTP=%{{http_code}}\"\n", quoted(url));
    if let Some(token) = token {
        config.push_str(&format!("header = \"Authorization: Bearer {}\"\n", quoted(token)));
    }
    if let Some((kind, body)) = body {
        config.push_str(&format!("header = \"Content-Type: {kind}\"\ndata-raw = \"{}\"\n", quoted(&body)));
    }
    wire.call(&config, None)
}

fn parsed(text: &str) -> Result<Value, Trouble> {
    serde_json::from_str(text).map_err(|error| Trouble::Other(format!("The answer was not JSON: {error}.")))
}

/// What a look found.
#[derive(Debug, Default)]
pub struct News {
    /// Oldest first.
    pub messages: Vec<Incoming>,
    /// Where the next look starts when every message was taken.
    pub cursor: String,
    /// What the user should know, for the test button.
    pub note: String,
}

/// What came after `cursor`. The first look finds nothing: it only marks the place, so an old order is not carried out.
pub fn fetch(wire: &dyn Wire, channel: &Channel, cursor: &str, now: u64) -> Result<News, Trouble> {
    match channel.kind {
        ChannelKind::Slack => slack(wire, channel, cursor, now),
        ChannelKind::Teams => teams(wire, channel, cursor, now),
        ChannelKind::Email => email(wire, channel, cursor),
        ChannelKind::Calendar => {
            let address = wire.secret(&channel.secret)?.replacen("webcal://", "https://", 1);
            Ok(super::calendar::read(&http(wire, &address, None, None)?, cursor, now))
        }
        ChannelKind::Meetings => meetings(Path::new(&channel.target), cursor, now),
    }
}

/// Answers in `thread`, or starts a message of its own without one. Returns the new message's id, where there is one:
/// a token of the user's own account writes as the user, and what it wrote must not come back as an order.
pub fn send(wire: &dyn Wire, channel: &Channel, thread: &str, to: &str, title: &str, text: &str) -> Result<String, Trouble> {
    match channel.kind {
        ChannelKind::Slack => {
            let token = wire.secret(&channel.secret)?;
            let mut body = json!({ "channel": channel.target, "text": text.chars().take(38_000).collect::<String>(), "unfurl_links": false });
            if !thread.is_empty() {
                body["thread_ts"] = json!(thread);
            }
            slack_answer(&http(wire, "https://slack.com/api/chat.postMessage", Some(&token), Some(("application/json; charset=utf-8", body.to_string())))?)
                .map(|answer| answer["ts"].as_str().unwrap_or_default().into())
        }
        ChannelKind::Teams => {
            let token = graph_token(wire, channel)?;
            let base = graph_messages(channel);
            let url = if thread.is_empty() { base } else { format!("{base}/{}/replies", encoded(thread)) };
            let body = json!({ "body": { "contentType": "text", "content": text } });
            http(wire, &url, Some(&token), Some(("application/json", body.to_string())))
                .map(|answer| parsed(&answer).ok().and_then(|answer| Some(answer["id"].as_str()?.to_string())).unwrap_or_default())
        }
        ChannelKind::Email => {
            let to = if to.is_empty() { channel.allow.first().map(String::as_str).unwrap_or_default() } else { to };
            let password = wire.secret(&channel.secret)?;
            let mail = letter(&channel.account, to, title, thread, text)?;
            let config = format!(
                "url = \"smtps://{}\"\nproto = \"=smtps\"\nuser = \"{}:{}\"\nmail-from = \"{}\"\nmail-rcpt = \"{}\"\n",
                quoted(&channel.smtp),
                quoted(&channel.account),
                quoted(&password),
                quoted(&channel.account),
                quoted(to)
            );
            wire.call(&config, Some(mail.as_bytes())).map(|_| String::new())
        }
        ChannelKind::Calendar | ChannelKind::Meetings => Err(Trouble::Other("Nothing can be sent there.".into())),
    }
}

fn slack_answer(text: &str) -> Result<Value, Trouble> {
    let answer = parsed(text)?;
    if answer["ok"] == true {
        return Ok(answer);
    }
    let error = answer["error"].as_str().unwrap_or("no reason").to_string();
    let access = ["invalid_auth", "not_authed", "token_revoked", "token_expired", "account_inactive", "missing_scope", "not_in_channel", "channel_not_found", "no_permission"];
    Err(if access.contains(&error.as_str()) { Trouble::Access(format!("Slack says {error}.")) } else { Trouble::Other(format!("Slack says {error}.")) })
}

/// What people wrote in the channel and in its threads. One place in time serves both, so a look goes no further than
/// `HOLD` before now: what is written while it reads the threads is left to the next one.
fn slack(wire: &dyn Wire, channel: &Channel, cursor: &str, now: u64) -> Result<News, Trouble> {
    let token = wire.secret(&channel.secret)?;
    let stamp = |at: u64| format!("{}.{:03}000", at / 1000, at % 1000);
    let oldest = if cursor.is_empty() { stamp(now) } else { cursor.to_string() };
    let mut news = News { cursor: oldest.clone(), ..News::default() };
    if cursor.is_empty() {
        // Still asks once, so that a wrong token or channel shows at once.
        slack_page(wire, &token, &format!("conversations.history?channel={}&oldest={oldest}&limit=1", encoded(&channel.target)), "")?;
        return Ok(news);
    }
    let latest = stamp(now.saturating_sub(HOLD));
    // An old message whose thread went on is found by its `latest_reply`.
    let since = oldest.split('.').next().and_then(|seconds| seconds.parse::<u64>().ok()).unwrap_or(0).saturating_sub(THREADS_OF);
    let mut threads: Vec<String> = Vec::new();
    let take = |news: &mut News, message: &Value| {
        let text = |key: &str| message[key].as_str().unwrap_or_default().to_string();
        let ts = text("ts");
        // A `ts` is seconds and six digits after the point: as text it sorts by time.
        if ts.as_str() <= oldest.as_str() || ts.as_str() > latest.as_str() || news.messages.iter().any(|known| known.id == ts) {
            return;
        }
        if ts.as_str() > news.cursor.as_str() {
            news.cursor.clone_from(&ts);
        }
        // Bots, this one's own answers among them, joins and edits are no orders.
        if !message["bot_id"].is_null() || !message["subtype"].is_null() {
            return;
        }
        let thread = if text("thread_ts").is_empty() { ts.clone() } else { text("thread_ts") };
        news.messages.push(Incoming { id: ts.clone(), from: text("user"), title: String::new(), text: unescaped(&text("text")), cursor: ts, thread });
    };
    let mut page = String::new();
    for _ in 0..PAGES {
        let answer = slack_page(wire, &token, &format!("conversations.history?channel={}&oldest={since}&limit=200", encoded(&channel.target)), &page)?;
        for message in answer["messages"].as_array().into_iter().flatten() {
            take(&mut news, message);
            if message["latest_reply"].as_str().is_some_and(|last| last > oldest.as_str()) {
                threads.extend(message["ts"].as_str().map(String::from));
            }
        }
        page = next_page(&answer);
        if page.is_empty() {
            break;
        }
    }
    if threads.len() > THREADS {
        news.note = format!(" Left out: {} threads, because more than {THREADS} went on since the last look.", threads.len() - THREADS);
    }
    for thread in threads.iter().take(THREADS) {
        let mut page = String::new();
        for _ in 0..PAGES {
            let answer = slack_page(wire, &token, &format!("conversations.replies?channel={}&ts={}&oldest={}&limit=200", encoded(&channel.target), encoded(thread), encoded(&oldest)), &page)?;
            for message in answer["messages"].as_array().into_iter().flatten() {
                take(&mut news, message);
            }
            page = next_page(&answer);
            if page.is_empty() {
                break;
            }
        }
    }
    news.messages.sort_by(|a, b| a.cursor.cmp(&b.cursor));
    Ok(news)
}

fn slack_page(wire: &dyn Wire, token: &str, request: &str, page: &str) -> Result<Value, Trouble> {
    slack_answer(&http(wire, &format!("https://slack.com/api/{request}&cursor={}", encoded(page)), Some(token), None)?)
}

fn next_page(answer: &Value) -> String {
    answer["response_metadata"]["next_cursor"].as_str().unwrap_or_default().to_string()
}

fn graph_messages(channel: &Channel) -> String {
    let (team, place) = channel.target.split_once('/').unwrap_or_default();
    format!("https://graph.microsoft.com/v1.0/teams/{}/channels/{}/messages", encoded(team.trim()), encoded(place.trim()))
}

/// The secret itself, or an access token for the refresh token it is. The rotated refresh token is not kept: the old
/// one stays good for as long as the tenant allows, 90 days by default.
fn graph_token(wire: &dyn Wire, channel: &Channel) -> Result<String, Trouble> {
    let secret = wire.secret(&channel.secret)?;
    let Some((tenant, client)) = channel.account.split_once('/') else { return Ok(secret) };
    let url = format!("https://login.microsoftonline.com/{}/oauth2/v2.0/token", encoded(tenant.trim()));
    let body = format!("grant_type=refresh_token&client_id={}&refresh_token={}&scope={}", encoded(client.trim()), encoded(&secret), encoded("https://graph.microsoft.com/.default offline_access"));
    let answer = http(wire, &url, None, Some(("application/x-www-form-urlencoded", body))).map_err(|trouble| match trouble {
        // A refused refresh token is a 400 there.
        Trouble::Other(why) if why.contains("invalid_grant") => Trouble::Access("Microsoft no longer takes this refresh token.".into()),
        trouble => trouble,
    })?;
    parsed(&answer)?["access_token"].as_str().map(String::from).ok_or_else(|| Trouble::Access("Microsoft gave no token.".into()))
}

fn teams(wire: &dyn Wire, channel: &Channel, cursor: &str, now: u64) -> Result<News, Trouble> {
    let token = graph_token(wire, channel)?;
    let stamp = |at: u64| jiff::Timestamp::from_millisecond(at as i64).map(|at| at.to_string()).unwrap_or_default();
    let since = if cursor.is_empty() { stamp(now) } else { cursor.to_string() };
    let time = |text: &str| text.parse::<jiff::Timestamp>().ok();
    let (from, until) = (time(&since), time(&stamp(now.saturating_sub(HOLD))));
    let mut news = News { cursor: since.clone(), ..News::default() };
    let take = |news: &mut News, message: &Value, post: &str| {
        let made = message["createdDateTime"].as_str().unwrap_or_default().to_string();
        if time(&made) <= from || time(&made) > until {
            return;
        }
        if time(&made) > time(&news.cursor) {
            news.cursor.clone_from(&made);
        }
        let sender = &message["from"]["user"];
        if message["messageType"].as_str().is_some_and(|kind| kind != "message") || sender["id"].is_null() || !message["deletedDateTime"].is_null() {
            return;
        }
        let body = message["body"]["content"].as_str().unwrap_or_default();
        let text = if message["body"]["contentType"] == "html" { plain(body) } else { body.to_string() };
        news.messages.push(Incoming {
            id: message["id"].as_str().unwrap_or_default().into(),
            from: sender["id"].as_str().unwrap_or_default().into(),
            title: message["subject"].as_str().unwrap_or_default().into(),
            text,
            cursor: made,
            thread: post.into(),
        });
    };
    let base = graph_messages(channel);
    let same_host = |next: &Value| next.as_str().filter(|next| next.starts_with("https://graph.microsoft.com/")).map(String::from);
    let mut url = Some(format!("{base}?$top=50&$expand=replies"));
    for _ in 0..PAGES {
        let Some(at) = url.take() else { break };
        let answer = parsed(&http(wire, &at, Some(&token), None)?)?;
        let mut older = false;
        for post in answer["value"].as_array().into_iter().flatten() {
            let id = post["id"].as_str().unwrap_or_default();
            take(&mut news, post, id);
            let replies: Vec<&Value> = post["replies"].as_array().into_iter().flatten().collect();
            let moved =
                std::iter::once(post).chain(replies.iter().copied()).flat_map(|message| [&message["createdDateTime"], &message["lastModifiedDateTime"]]).filter_map(|at| time(at.as_str()?)).max();
            // Graph sorts by the last change in a post and its replies: after one without news come only such.
            older |= moved <= from;
            for reply in replies {
                take(&mut news, reply, id);
            }
            let mut more = same_host(&post["replies@odata.nextLink"]).filter(|_| moved > from);
            for _ in 0..PAGES {
                let Some(at) = more.take() else { break };
                let answer = parsed(&http(wire, &at, Some(&token), None)?)?;
                for reply in answer["value"].as_array().into_iter().flatten() {
                    take(&mut news, reply, id);
                }
                more = same_host(&answer["@odata.nextLink"]);
            }
        }
        if !older {
            url = same_host(&answer["@odata.nextLink"]);
        }
    }
    news.messages.sort_by_key(|message| time(&message.cursor));
    Ok(news)
}

/// The text of a little HTML.
fn plain(html: &str) -> String {
    let mut text = String::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        text.push_str(&rest[..at]);
        let tag = &rest[at..];
        let end = tag.find('>').map_or(tag.len(), |end| end + 1);
        let name = tag[1..end].trim_start_matches('/').to_lowercase();
        if ["br", "p", "div", "li", "tr"].iter().any(|block| name.strip_prefix(block).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric()))) && !text.ends_with('\n') {
            text.push('\n');
        }
        rest = &tag[end..];
    }
    text.push_str(rest);
    unescaped(&text).trim().to_string()
}

fn unescaped(text: &str) -> String {
    text.replace("&nbsp;", " ").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

fn imap(channel: &Channel, password: &str, path: &str, request: &str) -> String {
    let mut config = format!("url = \"imaps://{}/{path}\"\nproto = \"=imaps\"\nuser = \"{}:{}\"\n", quoted(&channel.imap), quoted(&channel.account), quoted(password));
    if !request.is_empty() {
        config.push_str(&format!("request = \"{}\"\n", quoted(request)));
    }
    config
}

fn email(wire: &dyn Wire, channel: &Channel, cursor: &str) -> Result<News, Trouble> {
    let password = wire.secret(&channel.secret)?;
    let folder = encoded(if channel.target.trim().is_empty() { "INBOX" } else { channel.target.trim() });
    let last = cursor.parse::<u64>().ok();
    let range = last.map_or("*".into(), |last| format!("{}:*", last + 1));
    let found = wire.call(&imap(channel, &password, &folder, &format!("UID SEARCH UID {range}")), None)?;
    let mut ids: Vec<u64> = found.lines().filter_map(|line| line.trim().strip_prefix("* SEARCH")).flat_map(str::split_whitespace).filter_map(|id| id.parse().ok()).collect();
    ids.sort_unstable();
    let mut news = News { cursor: ids.last().or(last.as_ref()).copied().unwrap_or(0).to_string(), ..News::default() };
    let Some(last) = last else { return Ok(news) };
    let mut refused = 0;
    // A range that ends in `*` always names the last message, a read one too.
    let new: Vec<u64> = ids.into_iter().filter(|id| *id > last).collect();
    for id in new.iter().take(EMAILS) {
        let raw = wire.call(&imap(channel, &password, &format!("{folder};UID={id}"), ""), None)?;
        news.cursor = id.to_string();
        let Some(mail) = read_mail(&raw) else { continue };
        // Anybody can write any name in From: the receiving server's word says whether the domain stands behind it.
        if !mail.vouched {
            refused += 1;
            continue;
        }
        news.messages.push(Incoming { id: mail.id.clone(), from: mail.from, title: mail.subject, text: mail.text, cursor: id.to_string(), thread: mail.id });
    }
    if refused > 0 {
        news.note = format!(" Left out: {refused} whose sender the mail server did not confirm.");
    }
    Ok(news)
}

#[derive(Debug, Default, PartialEq)]
struct Mail {
    id: String,
    from: String,
    subject: String,
    text: String,
    vouched: bool,
}

/// Headers with their continuation lines joined, and the body.
fn split(raw: &str) -> (Vec<(String, String)>, String) {
    let raw = raw.replace("\r\n", "\n");
    let (head, body) = raw.split_once("\n\n").unwrap_or((&raw, ""));
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        if line.starts_with([' ', '\t']) {
            if let Some((_, value)) = headers.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().into()));
        }
    }
    (headers, body.into())
}

fn read_mail(raw: &str) -> Option<Mail> {
    let (headers, body) = split(raw);
    let header = |name: &str| headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).unwrap_or_default();
    // An automatic answer answered automatically never ends.
    if !matches!(header("auto-submitted").to_lowercase().as_str(), "" | "no") || matches!(header("precedence").to_lowercase().as_str(), "bulk" | "junk" | "auto_reply") {
        return None;
    }
    let from = header("from");
    let from = from.rsplit_once('<').map_or(from, |(_, address)| address.split('>').next().unwrap_or_default()).trim().to_lowercase();
    // The first of these headers is the receiving server's own; a sender can only add ones below it.
    let results = header("authentication-results").to_lowercase();
    Some(Mail {
        id: header("message-id").into(),
        from,
        subject: words(header("subject")),
        text: part_text(&headers, &body, 0).unwrap_or_default().trim().to_string(),
        vouched: results.contains("dmarc=pass"),
    })
}

/// The text of a mail or of the first part of it that has one.
fn part_text(headers: &[(String, String)], body: &str, depth: usize) -> Option<String> {
    let header = |name: &str| headers.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str()).unwrap_or_default();
    let kind = header("content-type");
    let lower = kind.to_lowercase();
    if lower.starts_with("multipart/") {
        if depth > 5 {
            return None;
        }
        let at = lower.find("boundary=")? + "boundary=".len();
        let boundary = kind[at..].trim_start_matches('"').split(['"', ';']).next()?.trim();
        let parts: Vec<(Vec<(String, String)>, String)> =
            body.split(&format!("--{boundary}")).skip(1).filter(|part| !part.starts_with("--")).map(|part| split(part.trim_start_matches('\n'))).collect();
        let html = |headers: &[(String, String)]| headers.iter().any(|(key, value)| key == "content-type" && value.to_lowercase().starts_with("text/html"));
        return parts.iter().filter(|(headers, _)| !html(headers)).chain(parts.iter().filter(|(headers, _)| html(headers))).find_map(|(headers, body)| part_text(headers, body, depth + 1));
    }
    if !(lower.is_empty() || lower.starts_with("text/")) || header("content-disposition").to_lowercase().starts_with("attachment") {
        return None;
    }
    let bytes = match header("content-transfer-encoding").to_lowercase().as_str() {
        "base64" => base64::engine::general_purpose::STANDARD.decode(body.split_whitespace().collect::<String>()).ok()?,
        "quoted-printable" => unquoted(&body.replace("=\n", "")),
        _ => body.as_bytes().to_vec(),
    };
    let text = in_charset(&bytes, &lower);
    Some(if lower.starts_with("text/html") { plain(&text) } else { text })
}

/// UTF-8, or one byte for one letter. shortcut: other charsets lose their letters; a decoder once somebody's mail needs it.
fn in_charset(bytes: &[u8], kind: &str) -> String {
    if kind.contains("iso-8859-1") || kind.contains("windows-1252") { bytes.iter().map(|byte| char::from(*byte)).collect() } else { String::from_utf8_lossy(bytes).into_owned() }
}

fn unquoted(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let byte = (bytes[at] == b'=').then(|| bytes.get(at + 1..at + 3)).flatten().and_then(|hex| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok());
        out.push(byte.unwrap_or(bytes[at]));
        at += if byte.is_some() { 3 } else { 1 };
    }
    out
}

/// A header's `=?utf-8?B?...?=` words as text.
fn words(value: &str) -> String {
    let mut text = String::new();
    let mut rest = value;
    while let Some(at) = rest.find("=?") {
        let mut parts = rest[at + 2..].splitn(4, '?');
        let (Some(charset), Some(how), Some(said), Some(after)) = (parts.next(), parts.next(), parts.next(), parts.next()) else { break };
        let bytes = match how {
            "B" | "b" => base64::engine::general_purpose::STANDARD.decode(said).ok(),
            "Q" | "q" => Some(unquoted(&said.replace('_', " "))),
            _ => None,
        };
        let (Some(bytes), Some(after)) = (bytes, after.strip_prefix('=')) else { break };
        // Spaces between two encoded words are not part of the text.
        text.push_str(if rest[..at].trim().is_empty() && !text.is_empty() { "" } else { &rest[..at] });
        text.push_str(&in_charset(&bytes, &charset.to_lowercase()));
        rest = after;
    }
    text.push_str(rest);
    text
}

/// An answer as an email. A line break in a header would add headers of the sender's choice, so it is refused.
fn letter(from: &str, to: &str, subject: &str, thread: &str, text: &str) -> Result<String, Trouble> {
    if [from, to, thread].iter().any(|value| value.contains(['\r', '\n'])) || !to.contains('@') {
        return Err(Trouble::Other("The email has no address to go to.".into()));
    }
    let base64 = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
    let subject = if subject.to_lowercase().starts_with("re:") || thread.is_empty() { subject.to_string() } else { format!("Re: {subject}") };
    // One encoded word holds 75 characters, so 45 bytes of text.
    let mut encoded: Vec<String> = Vec::new();
    let mut piece = String::new();
    for letter in subject.chars() {
        if piece.len() + letter.len_utf8() > 45 {
            encoded.push(format!("=?UTF-8?B?{}?=", base64(&std::mem::take(&mut piece))));
        }
        piece.push(letter);
    }
    encoded.push(format!("=?UTF-8?B?{}?=", base64(&piece)));
    let answers = if thread.is_empty() { String::new() } else { format!("In-Reply-To: {thread}\r\nReferences: {thread}\r\n") };
    let date = jiff::ZonedDateTime::now().strftime("%a, %d %b %Y %H:%M:%S %z");
    let body: Vec<String> = base64(text).as_bytes().chunks(76).map(|line| String::from_utf8_lossy(line).into_owned()).collect();
    Ok(format!(
        "From: <{from}>\r\nTo: <{to}>\r\nSubject: {}\r\nDate: {date}\r\n{answers}Auto-Submitted: auto-replied\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}\r\n",
        encoded.join("\r\n "),
        body.join("\r\n")
    ))
}

/// The transcripts that were finished since the last look.
fn meetings(folder: &Path, cursor: &str, now: u64) -> Result<News, Trouble> {
    let since = cursor.parse::<u64>().unwrap_or(now);
    let mut news = News { cursor: since.to_string(), ..News::default() };
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        let entries = std::fs::read_dir(&folder).map_err(|error| Trouble::Other(format!("{} cannot be read: {error}", folder.display())))?;
        for entry in entries.flatten() {
            let (path, Ok(kind)) = (entry.path(), entry.file_type()) else { continue };
            // Zoom makes a folder for each meeting.
            if kind.is_dir() && depth < 2 {
                folders.push((path, depth + 1));
                continue;
            }
            let ending = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            if !kind.is_file() || !matches!(ending.as_str(), "vtt" | "srt" | "txt" | "md") {
                continue;
            }
            let written = entry.metadata().ok().and_then(|meta| meta.modified().ok()).and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |at| at.as_millis() as u64);
            if written <= since || written + SETTLED > now {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            // Zoom's files all have one name: the meeting's is its folder's.
            let title = if depth > 0 { format!("{} / {name}", folder.file_name().unwrap_or_default().to_string_lossy()) } else { name };
            news.messages.push(Incoming { id: path.to_string_lossy().into_owned(), from: String::new(), title, text: spoken(&text), cursor: written.to_string(), thread: String::new() });
        }
    }
    news.messages.sort_by_key(|message| message.cursor.parse::<u64>().unwrap_or(0));
    if let Some(last) = news.messages.last() {
        news.cursor.clone_from(&last.cursor);
    }
    Ok(news)
}

/// A transcript without its numbers and times: `<v Ola>Hi</v>` reads `Ola: Hi`.
fn spoken(text: &str) -> String {
    let lines =
        text.lines().map(str::trim).filter(|line| !line.is_empty() && *line != "WEBVTT" && !line.contains("-->") && !line.bytes().all(|byte| byte.is_ascii_digit()) && !line.starts_with("NOTE"));
    let said = lines.map(|line| match line.strip_prefix("<v ").and_then(|line| line.split_once('>')) {
        Some((who, said)) => format!("{who}: {}", said.trim_end_matches("</v>")),
        None => line.to_string(),
    });
    said.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIL: &str = "Authentication-Results: mx.example.com;\r\n dkim=pass; dmarc=pass (p=REJECT)\r\nFrom: \"Ola N\" <Ola@Example.com>\r\nSubject: =?UTF-8?B?UGlsbmU=?= =?UTF-8?Q?_=C5=BC?=\r\nMessage-ID: <1@example.com>\r\nContent-Type: multipart/alternative; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/html\r\n\r\n<p>No</p>\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nZr=C3=B3b to =\r\ndzi=C5=9B\r\n--b1--\r\n";

    #[test]
    fn a_mail_reads_as_its_text_and_only_a_confirmed_sender_counts() {
        let mail = read_mail(MAIL).unwrap();
        assert_eq!(mail, Mail { id: "<1@example.com>".into(), from: "ola@example.com".into(), subject: "Pilne ż".into(), text: "Zrób to dziś".into(), vouched: true });
        // The sender's own header comes after the server's.
        let forged = MAIL.replacen("dmarc=pass", "dmarc=fail", 1).replacen("\r\nFrom:", "\r\nAuthentication-Results: x; dmarc=pass\r\nFrom:", 1);
        assert!(!read_mail(&forged).unwrap().vouched);
        assert!(read_mail(&MAIL.replacen("From:", "Auto-Submitted: auto-replied\r\nFrom:", 1)).is_none());
    }

    #[test]
    fn an_answer_is_a_whole_mail_and_takes_no_header_from_outside() {
        let mail = letter("bot@example.com", "ola@example.com", "Plan ż", "<1@example.com>", "Gotowe").unwrap();
        assert!(mail.contains("In-Reply-To: <1@example.com>\r\n") && mail.contains("Auto-Submitted: auto-replied"));
        let (headers, _) = split(&mail);
        let subject = headers.iter().find(|(name, _)| name == "subject").unwrap();
        assert_eq!(words(&subject.1), "Re: Plan ż");
        assert!(letter("bot@example.com", "a@b.c\r\nBcc: x@y.z", "s", "", "t").is_err());
    }

    #[test]
    fn a_transcript_is_read_once_it_is_finished() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("2026-06-01 Weekly")).unwrap();
        std::fs::write(folder.path().join("2026-06-01 Weekly/closed_caption.vtt"), "WEBVTT\n\n1\n00:00:01.000 --> 00:00:02.000\n<v Ola>I will write it</v>\n").unwrap();
        let now = ade_core::store::now_ms();
        assert!(meetings(folder.path(), &(now - 60_000).to_string(), now).unwrap().messages.is_empty(), "it may still be written to");
        let news = meetings(folder.path(), &(now - 60_000).to_string(), now + 120_000).unwrap();
        assert_eq!((news.messages[0].title.as_str(), news.messages[0].text.as_str()), ("2026-06-01 Weekly / closed_caption", "Ola: I will write it"));
        assert!(meetings(folder.path(), &news.cursor, now + 240_000).unwrap().messages.is_empty());
    }

    #[test]
    fn html_reads_as_text() {
        assert_eq!(plain("<div>Hi <b>Ola</b></div><p>a &lt; b &amp; c</p>"), "Hi Ola\na < b & c");
    }

    /// Each request with its answer, in order.
    struct Script(std::cell::RefCell<Vec<(&'static str, String)>>);

    impl Wire for Script {
        fn secret(&self, _: &str) -> Result<String, Trouble> {
            Ok("s3cret".into())
        }
        fn call(&self, config: &str, _: Option<&[u8]>) -> Result<String, Trouble> {
            let (part, answer) = self.0.borrow_mut().remove(0);
            assert!(config.contains(part), "{part} is not in {config}");
            Ok(answer)
        }
    }

    #[test]
    fn a_mailbox_is_read_from_where_it_was_left() {
        let channel = Channel { kind: ChannelKind::Email, account: "bot@example.com".into(), imap: "imap.example.com".into(), ..Channel::default() };
        let wire = Script(vec![("UID SEARCH UID *", "* SEARCH 7\r\n".into())].into());
        assert_eq!(fetch(&wire, &channel, "", 0).unwrap().cursor, "7");
        let wire = Script(vec![("UID SEARCH UID 8:*", "* SEARCH 9 8\r\n".into()), ("INBOX;UID=8", MAIL.into()), ("INBOX;UID=9", MAIL.replace("dmarc=pass", "dmarc=none"))].into());
        let news = fetch(&wire, &channel, "7", 0).unwrap();
        assert_eq!((news.messages.len(), news.messages[0].from.as_str(), news.cursor.as_str()), (1, "ola@example.com", "9"));
        assert!(news.note.contains("did not confirm"));
        let wire = Script(vec![("UID SEARCH UID 10:*", "* SEARCH 9\r\n".into())].into());
        assert!(fetch(&wire, &channel, "9", 0).unwrap().messages.is_empty());
    }

    #[test]
    fn teams_takes_a_new_token_and_reads_what_people_wrote() {
        let channel = Channel { kind: ChannelKind::Teams, account: "tenant/client".into(), target: "t/c".into(), ..Channel::default() };
        let page = json!({"value": [
            {"id": "3", "messageType": "message", "createdDateTime": "2026-06-01T08:00:02Z", "from": {"application": {"id": "bot"}}, "body": {"contentType": "text", "content": "mine"}},
            {"id": "2", "messageType": "message", "createdDateTime": "2026-06-01T08:00:01Z", "from": {"user": {"id": "u1"}}, "body": {"contentType": "html", "content": "<p>Do it</p>"},
             "replies": [{"id": "5", "messageType": "message", "createdDateTime": "2026-06-01T08:00:04Z", "from": {"user": {"id": "u1"}}, "body": {"contentType": "text", "content": "and this"}}]},
            {"id": "1", "messageType": "message", "createdDateTime": "2026-06-01T07:00:00Z", "from": {"user": {"id": "u1"}}, "body": {"contentType": "text", "content": "old"}}]});
        let wire = Script(vec![("refresh_token=s3cret", json!({"access_token": "a"}).to_string()), ("messages?$top=50&$expand=replies", page.to_string())].into());
        let now = ade_core::store::now_ms();
        let news = fetch(&wire, &channel, "2026-06-01T08:00:00Z", now).unwrap();
        assert_eq!(news.messages.iter().map(|message| (message.text.as_str(), message.thread.as_str())).collect::<Vec<_>>(), [("Do it", "2"), ("and this", "2")]);
        assert_eq!(news.cursor, "2026-06-01T08:00:04Z");
    }

    #[test]
    fn slack_reads_an_old_thread_that_went_on_and_leaves_the_present_second() {
        let channel = Channel { kind: ChannelKind::Slack, target: "C1".into(), ..Channel::default() };
        let history = json!({"ok": true, "messages": [{"ts": "2000099.500000", "user": "U1", "text": "just now"}, {"ts": "2000050.000000", "user": "U1", "text": "new"}, {"ts": "1999000.000000", "user": "U1", "text": "old", "latest_reply": "2000060.000000"}, {"ts": "1998000.000000", "user": "U1", "text": "quiet", "latest_reply": "1998001.000000"}]});
        let replies = json!({"ok": true, "messages": [{"ts": "1999000.000000", "thread_ts": "1999000.000000", "user": "U1", "text": "old"}, {"ts": "2000060.000000", "thread_ts": "1999000.000000", "user": "U1", "text": "go on"}]});
        let wire = Script(vec![("oldest=1395200&", history.to_string()), ("conversations.replies?channel=C1&ts=1999000.000000&oldest=2000000.000000", replies.to_string())].into());
        let news = fetch(&wire, &channel, "2000000.000000", 2_000_100_000).unwrap();
        assert_eq!(news.messages.iter().map(|message| (message.text.as_str(), message.thread.as_str())).collect::<Vec<_>>(), [("new", "2000050.000000"), ("go on", "1999000.000000")]);
        assert_eq!(news.cursor, "2000060.000000");
    }
}
