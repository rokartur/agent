//! Images from the Codex images API behind a ChatGPT login, or OpenAI's images API behind an API key (`gpt-image-2`),
//! which the agent's catalog never lists.
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use super::Client;
use super::accounts::{Account, Secret};

/// The Codex images API's model; the model list behind a ChatGPT login does not name it.
const CODEX_MODEL: &str = "gpt-image-2";
const CODEX: &str = "openai-codex";
/// An image answer comes whole once drawn, 20 s for a small one; `Client::http` gives up on headers after 2 minutes.
const IMAGE_TIMEOUT: Duration = Duration::from_secs(300);

impl Client {
    /// Whether an `openai-codex` account can draw, which is when the ImageGenerate tool is offered.
    pub fn generates_images(&self) -> bool {
        self.state.lock().unwrap().accounts.iter().any(|a| a.provider == CODEX)
    }

    /// The bytes of the image `prompt` describes, or with `inputs` (image blocks) an edit of them. Setting `abort` ends
    /// the wait with `ABORTED`.
    pub fn generate_image(&self, image_model: &str, prompt: &str, inputs: &[Value], abort: &AtomicBool) -> Result<Vec<u8>, String> {
        let model = match image_model {
            "" => CODEX_MODEL,
            model => model.strip_prefix("openai-codex/").unwrap_or(model),
        };
        let account = super::likely_account(&self.state.lock().unwrap(), CODEX).cloned().ok_or(format!("No {CODEX} account. Use /login."))?;
        let account = self.fresh(account)?;
        // The request blocks until the image is drawn, so it runs on its own thread and Esc ends the wait, not the thread.
        let (client, model, prompt, inputs) = (self.clone(), model.to_string(), prompt.to_string(), inputs.to_vec());
        let (sent, received) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sent.send(client.codex_image(&account, &model, &prompt, &inputs));
        });
        loop {
            match received.recv_timeout(Duration::from_millis(100)) {
                Ok(image) => return image,
                Err(RecvTimeoutError::Timeout) if abort.load(Ordering::Relaxed) => return Err(crate::agent::ABORTED.into()),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err("The image request thread panicked.".into()),
            }
        }
    }

    /// `POST /codex/images/generations`, or `/edits` with the input images, as the Codex CLI's image extension sends them;
    /// an API key sends the same body to `/images/...` on the OpenAI API.
    fn codex_image(&self, account: &Account, model: &str, prompt: &str, inputs: &[Value]) -> Result<Vec<u8>, String> {
        let mut body = json!({"model": model, "prompt": prompt});
        let endpoint = if inputs.is_empty() { "generations" } else { "edits" };
        if !inputs.is_empty() {
            body["images"] = inputs.iter().map(|block| json!({"image_url": super::codex::data_url(block)})).collect();
        }
        let call = match &account.secret {
            Secret::OAuth(tokens) => image_http()
                .post(format!("{}/codex/images/{endpoint}", self.chatgpt_base))
                .header("authorization", format!("Bearer {}", tokens.access))
                .header("chatgpt-account-id", tokens.account_id.as_deref().unwrap_or_default())
                .header("originator", "pi"),
            Secret::ApiKey(key) => image_http().post(format!("{}/images/{endpoint}", self.openai_base)).header("authorization", format!("Bearer {key}")),
            Secret::Pool { .. } => unreachable!("a usagefleet pool is its own provider, never {CODEX}"),
            Secret::Agy(_) => unreachable!("an Antigravity account is its own provider, never {CODEX}"),
        };
        let call = call.header("content-type", "application/json");
        let mut response = call.send(body.to_string()).map_err(|e| format!("Image request failed: {e}."))?;
        let status = response.status().as_u16();
        // ureq stops a body at 10 MB by default, and a large PNG passes that in base64.
        let text = response.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string().map_err(|e| format!("Image request failed: {e}."))?;
        if status != 200 {
            // An error page (Cloudflare answers HTML) would otherwise land in the model's context whole.
            return Err(format!("API error {status}: {}", super::shown(&text)));
        }
        let answer: Value = serde_json::from_str(&text).map_err(|e| format!("The image response is not JSON: {e}."))?;
        let data = answer["data"][0]["b64_json"].as_str().ok_or("The image response has no image.")?;
        crate::image::unbase64(data).ok_or("The image is not valid base64.".into())
    }
}

fn image_http() -> ureq::Agent {
    ureq::Agent::config_builder().http_status_as_error(false).timeout_connect(Some(Duration::from_secs(30))).timeout_global(Some(IMAGE_TIMEOUT)).build().into()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::api::oauth::Tokens;
    use crate::image::tests::PIXEL;
    use std::io::Write;
    use std::io::{BufRead, BufReader, Read};
    use std::sync::mpsc::Receiver;

    /// A server answering its requests with `replies` in order, the last one from then on; each request arrives on the
    /// receiver as its path, its headers and its JSON body.
    fn fake_server(replies: &[(u16, &str)]) -> (String, Receiver<(String, Value, Value)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (sent, received) = std::sync::mpsc::channel();
        let mut replies: Vec<(u16, String)> = replies.iter().map(|(status, body)| (*status, body.to_string())).collect();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut request_line = String::new();
                reader.read_line(&mut request_line).unwrap();
                let path = request_line.split(' ').nth(1).unwrap_or_default().to_string();
                let mut headers = serde_json::Map::new();
                let mut header = String::new();
                while reader.read_line(&mut header).unwrap() > 2 {
                    if let Some((name, value)) = header.split_once(':') {
                        headers.insert(name.to_lowercase(), json!(value.trim()));
                    }
                    header.clear();
                }
                // A GET, such as the Codex usage check, has no body.
                let length = headers.get("content-length").map_or(0, |length| length.as_str().unwrap().parse().unwrap());
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let _ = sent.send((path, Value::Object(headers), serde_json::from_slice(&body).unwrap_or_default()));
                let (status, reply) = if replies.len() > 1 { replies.remove(0) } else { replies[0].clone() };
                write!(stream, "HTTP/1.1 {status} X\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len()).unwrap();
                // Close only after the client does: on windows-latest a close with an 11 MB reply still queued cut it short (run 43406986213).
                stream.shutdown(std::net::Shutdown::Write).unwrap();
                std::io::copy(&mut reader, &mut std::io::sink()).ok();
            }
        });
        (base, received)
    }

    /// A client whose ChatGPT login talks to a `fake_server` answering with `replies`.
    pub(crate) fn fake_codex_client(home: &std::path::Path, replies: &[(u16, &str)]) -> (Client, Receiver<(String, Value, Value)>) {
        let (base, received) = fake_server(replies);
        let mut client = Client::new(home).unwrap();
        client.chatgpt_base = base;
        let tokens = Tokens { access: "acc3ss".into(), refresh: "r".into(), expires: u64::MAX, account_id: Some("acct-1".into()), enterprise: None };
        client.reload(vec![Account { provider: CODEX.into(), name: "work".into(), secret: Secret::OAuth(tokens) }]);
        // As if just asked: the background usage check would take a reply, and write to `home` while a test removes it.
        client.state.lock().unwrap().usage.insert(format!("{CODEX}/work"), (crate::process::now_ms(), None));
        (client, received)
    }

    /// A client whose Anthropic API key talks to a `fake_server` answering with `replies`.
    pub(crate) fn fake_anthropic_client(home: &std::path::Path, replies: &[(u16, &str)]) -> (Client, Receiver<(String, Value, Value)>) {
        let (base, received) = fake_server(replies);
        let mut client = Client::new(home).unwrap();
        client.anthropic_base = base;
        client.reload(vec![Account { provider: "anthropic".into(), name: "work".into(), secret: Secret::ApiKey("sk".into()) }]);
        (client, received)
    }

    pub(crate) fn pixel_reply() -> String {
        json!({"created": 1, "data": [{"b64_json": crate::image::base64(&PIXEL), "generation_id": "g1"}], "output_format": "png"}).to_string()
    }

    #[test]
    fn a_chatgpt_login_generates_on_gpt_image_2_and_returns_the_png() {
        let home = std::env::temp_dir().join(format!("agent-image-gen-{}", std::process::id()));
        let (client, requests) = fake_codex_client(&home, &[(200, &pixel_reply())]);
        let offered = client.generates_images();

        let bytes = client.generate_image("", "a red dot", &[], &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).ok();

        assert!(offered);
        assert_eq!(bytes.unwrap(), PIXEL);
        let (path, headers, body) = requests.recv().unwrap();
        assert_eq!(path, "/codex/images/generations");
        assert_eq!(body, json!({"model": "gpt-image-2", "prompt": "a red dot"}));
        assert_eq!((&headers["authorization"], &headers["chatgpt-account-id"], &headers["originator"]), (&json!("Bearer acc3ss"), &json!("acct-1"), &json!("pi")));
    }

    #[test]
    fn an_openai_api_key_generates_on_the_openai_images_api() {
        let home = std::env::temp_dir().join(format!("agent-image-key-{}", std::process::id()));
        let (base, requests) = fake_server(&[(200, &pixel_reply())]);
        let mut client = Client::new(&home).unwrap();
        client.openai_base = format!("{base}/v1");
        client.reload(vec![Account { provider: CODEX.into(), name: "api".into(), secret: Secret::ApiKey("sk-proj".into()) }]);
        let offered = client.generates_images();

        let bytes = client.generate_image("", "a red dot", &[], &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).ok();

        assert!(offered);
        assert_eq!(bytes.unwrap(), PIXEL);
        let (path, headers, body) = requests.recv().unwrap();
        assert_eq!(path, "/v1/images/generations");
        assert_eq!(body, json!({"model": "gpt-image-2", "prompt": "a red dot"}));
        assert_eq!(headers["authorization"], json!("Bearer sk-proj"));
        assert!(headers.get("chatgpt-account-id").is_none());
    }

    #[test]
    fn input_images_make_it_an_edit_with_data_urls_on_the_named_model() {
        let home = std::env::temp_dir().join(format!("agent-image-edit-{}", std::process::id()));
        let (client, requests) = fake_codex_client(&home, &[(200, &pixel_reply())]);
        let input = json!({"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": "iVBO"}});

        let bytes = client.generate_image("openai-codex/gpt-image-1.5", "add a hat", &[input], &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).ok();

        assert_eq!(bytes.unwrap(), PIXEL);
        let (path, _, body) = requests.recv().unwrap();
        assert_eq!(path, "/codex/images/edits");
        assert_eq!(body, json!({"model": "gpt-image-1.5", "prompt": "add a hat", "images": [{"image_url": "data:image/png;base64,iVBO"}]}));
    }

    #[test]
    fn a_rejected_request_and_a_missing_account_are_errors() {
        let home = std::env::temp_dir().join(format!("agent-image-errors-{}", std::process::id()));
        let (client, _requests) = fake_codex_client(&home, &[(400, r#"{"error": {"message": "nope"}}"#), (200, "{}")]);
        let rejected = client.generate_image("", "x", &[], &AtomicBool::new(false));
        let no_image = client.generate_image("", "x", &[], &AtomicBool::new(false));
        client.reload(Vec::new());
        let no_account = client.generate_image("", "x", &[], &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).ok();

        assert_eq!(rejected.unwrap_err(), r#"API error 400: {"error": {"message": "nope"}}"#);
        assert_eq!(no_image.unwrap_err(), "The image response has no image.");
        assert!(!client.generates_images());
        assert_eq!(no_account.unwrap_err(), "No openai-codex account. Use /login.");
    }

    #[test]
    fn an_image_over_ten_megabytes_in_base64_still_arrives() {
        let home = std::env::temp_dir().join(format!("agent-image-large-{}", std::process::id()));
        let large = vec![7; 8 << 20];
        let (client, _requests) = fake_codex_client(&home, &[(200, &json!({"data": [{"b64_json": crate::image::base64(&large)}]}).to_string())]);

        let bytes = client.generate_image("", "a huge red dot", &[], &AtomicBool::new(false));
        std::fs::remove_dir_all(&home).ok();

        assert_eq!(bytes.unwrap().len(), large.len());
    }

    #[test]
    fn esc_ends_the_wait_for_an_image_that_is_still_being_drawn() {
        let home = std::env::temp_dir().join(format!("agent-image-abort-{}", std::process::id()));
        // Bound but never accepting: the request goes out and no answer ever comes.
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (mut client, _requests) = fake_codex_client(&home, &[(200, "{}")]);
        client.chatgpt_base = format!("http://{}", silent.local_addr().unwrap());
        let started = std::time::Instant::now();

        let aborted = client.generate_image("", "a red dot", &[], &AtomicBool::new(true));
        std::fs::remove_dir_all(&home).ok();

        assert_eq!(aborted.unwrap_err(), crate::agent::ABORTED);
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
