//! MCP Apps (the io.modelcontextprotocol/ui extension): an MCP tool's interactive HTML, shown under its call
//! (`mcp-app.ts`). The document and policy follow T3 Code's packages/shared/src/mcpApp.ts; the host serves the document
//! from 127.0.0.1 with the sandbox and policy again as headers.

use std::fmt::Write as _;

use ade_host::local_page::{McpAppCsp, content_policy};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

use super::rows::Call;

pub const PROTOCOL_VERSION: &str = "2026-01-26";
const SCHEME: &str = "ui://";
/// The frame URL's query parameter with the window's color scheme, which the app paints with before it asks.
pub const COLOR_SCHEME_PARAM: &str = "ade-color-scheme";
pub const DOCUMENT_MESSAGE: &str = "ade-mcp-app-document";

const MIN_HEIGHT: f64 = 80.;
pub const DEFAULT_HEIGHT: f64 = 320.;
pub const MAX_HEIGHT: f64 = 2000.;
/// T3 Code's limit on an app's document.
pub const MAX_HTML_BYTES: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct McpApp {
    /// Stable while the call's row lives: the frame keeps its document across updates of the call.
    pub key: String,
    pub uri: String,
    /// Empty while the page is a saved one, which `document` names.
    pub html: String,
    pub document: Option<String>,
    /// The call the app came with, when the agent can pass the app's requests on to its server.
    pub call: Option<String>,
    pub server: String,
    pub tool: String,
    pub csp: Option<McpAppCsp>,
    pub prefers_border: Option<bool>,
    pub input: Value,
    /// A tool result as MCP sends it. Absent while the call runs, and for a saved page, whose file has it.
    pub result: Option<Value>,
}

/// The origins an app declares in `_meta.ui.csp`, without any that would widen the policy or reach private hosts.
pub fn read_csp(value: &Value) -> Option<McpAppCsp> {
    let read = |key: &str| value[key].as_array().map(|domains| domains.iter().filter_map(Value::as_str).map(String::from).collect()).unwrap_or_default();
    let csp =
        McpAppCsp { connect_domains: read("connectDomains"), resource_domains: read("resourceDomains"), frame_domains: read("frameDomains"), base_uri_domains: read("baseUriDomains") }.filtered();
    (csp != McpAppCsp::default()).then_some(csp)
}

/// What the app may read back of its own policy: only the kinds it declared.
pub fn csp_json(csp: &McpAppCsp) -> Value {
    let kinds = [("connectDomains", &csp.connect_domains), ("resourceDomains", &csp.resource_domains), ("frameDomains", &csp.frame_domains), ("baseUriDomains", &csp.base_uri_domains)];
    Value::Object(kinds.into_iter().filter(|(_, domains)| !domains.is_empty()).map(|(name, domains)| (name.to_string(), json!(domains))).collect())
}

fn escape_attribute(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// Where the text after a leading doctype begins; None without one.
fn after_doctype(html: &str) -> Option<usize> {
    let start = html.strip_prefix('\u{feff}').unwrap_or(html).trim_start();
    let named = start.get(..9)?.eq_ignore_ascii_case("<!doctype");
    let end = start.find('>').filter(|_| named)?;
    Some(html.len() - start.len() + end + 1)
}

/// The color scheme from the frame URL before `ui/initialize`, then from the host's answers. A meta tag, unlike an inline
/// style, survives the app's own `<html style>`.
const THEME_BOOTSTRAP: &str = r#"<script>
(() => {
  try {
    const initial = new URLSearchParams(location.search).get("ade-color-scheme");
    if (initial === "light" || initial === "dark") {
      const meta = document.createElement("meta");
      meta.name = "color-scheme";
      meta.content = initial;
      document.head.append(meta);
    }
  } catch {}
  window.addEventListener("message", (event) => {
    if (event.source !== window.parent) return;
    const message = event.data;
    if (!message || message.jsonrpc !== "2.0") return;
    const theme = message.method === "ui/notifications/host-context-changed"
      ? message.params?.theme
      : message.id !== undefined && message.method === undefined
        ? message.result?.hostContext?.theme
        : undefined;
    if (theme === "light" || theme === "dark") document.documentElement.style.colorScheme = theme;
  });
})();
</script>"#;

/// An opaque document throws on cookie reads; analytics code often expects an empty string.
const COOKIE_BOOTSTRAP: &str = r#"<script>(function(){try{void document.cookie;}catch(error){if(error&&error.name==="SecurityError"){Object.defineProperty(document,"cookie",{configurable:true,get:function(){return "";},set:function(){}});}}})();</script>"#;

/// Binds the host's bridge to this document rather than to the frame's window, which outlives it: the document's first
/// script hands the host a private port and the proof only the host knows, then removes itself. The host answers only
/// over the port and acts on a message only once this document confirms it is still alive.
const DOCUMENT_BOOTSTRAP: &str = r#"<script>(function(){
var host=window.parent,channel=new MessageChannel(),port=channel.port1,live=true;
var post=port.postMessage.bind(port),close=port.close.bind(port);
var check=new Event("ade-mcp-app-document-check"),confirmed=false;
var checkDocument=document.dispatchEvent.bind(document);
document.addEventListener(check.type,function(event){if(event===check)confirmed=true;},true);
document.currentScript.remove();
function stop(){if(!live)return;live=false;post({closed:true});close();}
window.addEventListener("pagehide",function(event){if(event.isTrusted)stop();},true);
window.addEventListener("keydown",function(event){
  if(live&&event.isTrusted&&!event.isComposing&&event.key==="Escape")post({escape:true});
},true);
port.onmessage=function(event){
  var data=event.data;
  if(!live||!data)return;
  confirmed=false;
  checkDocument(check);
  if(!confirmed){stop();return;}
  if("alive" in data)post({alive:data.alive});
  else{
    var relayed=new MessageEvent("message",{data:data.message,origin:data.origin});
    Object.defineProperty(relayed,"source",{value:host});
    window.dispatchEvent(relayed);
  }
};
host.postMessage({ade:"ade-mcp-app-document",proof:PROOF},"*",[channel.port2]);
})();</script>"#;

/// The document the local server serves for an app: policy, then the bootstraps, then the app's own HTML.
pub fn document(html: &str, csp: Option<&McpAppCsp>, proof: &str) -> String {
    let (doctype, rest) = match after_doctype(html) {
        Some(at) => html.split_at(at),
        None => ("<!doctype html>", html),
    };
    let policy = content_policy(&csp.cloned().unwrap_or_default());
    let proof = Value::from(proof).to_string().replace('<', "\\u003c");
    let mut page = String::with_capacity(html.len() + 4096);
    // After the doctype, so the document stays in standards mode; the parser moves the tag into the head.
    let _ = write!(page, "{doctype}<meta http-equiv=\"Content-Security-Policy\" content=\"{}\">", escape_attribute(&policy));
    page.push_str(&DOCUMENT_BOOTSTRAP.replace("PROOF", &proof));
    page.push_str(COOKIE_BOOTSTRAP);
    page.push_str(THEME_BOOTSTRAP);
    page.push_str(rest);
    page
}

pub fn clamp_height(height: f64) -> f64 {
    if height.is_finite() { height.clamp(MIN_HEIGHT, MAX_HEIGHT).round() } else { DEFAULT_HEIGHT }
}

/// An app's resource: the MCP Apps profile, or a `ui://` address that older servers send as plain HTML.
pub fn is_app_resource(resource: &Value) -> bool {
    let mime: String = resource["mimeType"].as_str().unwrap_or_default().to_lowercase().split_whitespace().collect();
    mime.starts_with("text/html") && (mime.contains("profile=mcp-app") || resource["uri"].as_str().is_some_and(|uri| uri.starts_with(SCHEME)))
}

/// The server and tool of a call's title: Claude Code names MCP tools `mcp__<server>__<tool>`.
pub fn tool_names(title: &str) -> (String, String) {
    let named = title.strip_prefix("mcp__").and_then(|rest| {
        // The server's name has a letter at least, so a tool's own leading underscores stay with the tool.
        let at = rest.char_indices().nth(1)?.0;
        let split = at + rest[at..].find("__")?;
        let tool = rest[split + 2..].split_whitespace().next().filter(|_| !rest[split + 2..].starts_with(char::is_whitespace))?;
        Some((rest[..split].to_string(), tool.to_string()))
    });
    named.unwrap_or_else(|| {
        let name: String = title.trim().chars().take(80).collect();
        let name = if name.is_empty() { "app".to_string() } else { name };
        (name.clone(), name)
    })
}

/// The bytes of an MCP resource's text or base64 contents.
pub fn resource_bytes(content: &Value) -> Option<Vec<u8>> {
    match content["text"].as_str() {
        Some(text) => Some(text.as_bytes().to_vec()),
        None => STANDARD.decode(content["blob"].as_str()?).ok(),
    }
}

/// The block an item of a call's content holds, or the item itself.
fn block_of(item: &Value) -> &Value {
    if item["content"].is_object() { &item["content"] } else { item }
}

fn result_of(call: &Call) -> Option<Value> {
    if !call.completed() && !call.failed() {
        return None;
    }
    if call.output["content"].is_array() {
        return Some(call.output.clone());
    }
    let content: Vec<Value> = match call.output.as_str() {
        Some(text) => vec![json!({"type": "text", "text": text})],
        None => call.content.iter().map(block_of).filter(|block| block["type"] == "text").filter_map(|block| block["text"].as_str()).map(|text| json!({"type": "text", "text": text})).collect(),
    };
    let mut result = json!({ "content": content });
    if call.failed() {
        result["isError"] = true.into();
    }
    Some(result)
}

/// The apps a tool call returned, with the call's input and, once it ends, its result.
pub fn apps_of_call(call: &Call) -> Vec<McpApp> {
    let app_of = |item: &Value| {
        let block = block_of(item);
        let resource = &block["resource"];
        if block["type"] != "resource" || !resource.is_object() || !is_app_resource(resource) {
            return None;
        }
        // What Agent's Codex adapter says of an app beside its block, where no MCP server can write.
        let from = &item["app"];
        let adapter = from["server"].as_str().zip(from["tool"].as_str());
        let document = adapter.and_then(|_| from["document"].as_str()).map(String::from);
        let html = match document {
            Some(_) => String::new(),
            None => String::from_utf8_lossy(&resource_bytes(resource)?).into_owned(),
        };
        let uri = resource["uri"].as_str().unwrap_or_default();
        let ui = &resource["_meta"]["ui"];
        let (server, tool) = adapter.map_or_else(|| tool_names(&call.title), |(server, tool)| (server.into(), tool.into()));
        let told = Some(&from["result"]).filter(|result| adapter.is_some() && result.is_object()).cloned();
        Some(McpApp {
            key: format!("{}:{uri}", call.id),
            uri: uri.into(),
            html,
            call: adapter.map(|_| call.id.clone()),
            server,
            tool,
            csp: read_csp(&ui["csp"]),
            prefers_border: ui["prefersBorder"].as_bool(),
            input: call.input.clone(),
            // A saved page's file has the whole result; the call's own may be cut.
            result: told.or_else(|| if document.is_some() { None } else { result_of(call) }),
            document,
        })
    };
    call.content.iter().filter_map(app_of).collect()
}

/// An app the agent sent in a message rather than under a call: it has no input or result.
pub fn app_of_html(uri: &str, html: &str) -> Option<McpApp> {
    let server = uri.strip_prefix(SCHEME)?.split(['/', '?', '#']).next().filter(|server| !server.is_empty()).unwrap_or("app");
    Some(McpApp { key: uri.into(), uri: uri.into(), html: html.into(), server: server.into(), tool: server.into(), input: Value::Object(Map::new()), ..McpApp::default() })
}

/// The MCP Apps standard variables, each with the name of Agent's own whose value it takes.
pub const STYLE_VARIABLES: [(&str, &str); 19] = [
    ("--color-background-primary", "--background"),
    ("--color-background-secondary", "--surface"),
    ("--color-background-tertiary", "--surface-muted"),
    ("--color-background-inverse", "--foreground"),
    ("--color-text-primary", "--foreground"),
    ("--color-text-secondary", "--text-secondary"),
    ("--color-text-tertiary", "--text-muted"),
    ("--color-text-inverse", "--background"),
    ("--color-text-info", "--info"),
    ("--color-text-danger", "--danger"),
    ("--color-text-success", "--success"),
    ("--color-text-warning", "--warning"),
    ("--color-border-primary", "--border"),
    ("--color-border-secondary", "--border-subtle"),
    ("--color-border-danger", "--danger"),
    ("--color-ring-primary", "--accent"),
    ("--font-sans", "--font-sans"),
    ("--font-mono", "--font-mono"),
    ("--border-radius-md", "--radius-md"),
];

/// Agent's theme as the standard variables, from the values of its own.
pub fn style_variables(theme: impl Fn(&str) -> Option<String>) -> Value {
    let named = |(name, source): (&str, &str)| theme(source).map(|value| value.trim().to_string()).filter(|value| !value.is_empty()).map(|value| (name.to_string(), Value::from(value)));
    Value::Object(STYLE_VARIABLES.into_iter().filter_map(named).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(value: Value) -> Call {
        let text = |key: &str| value[key].as_str().unwrap_or_default().to_string();
        Call {
            id: text("id"),
            title: text("title"),
            kind: "other".into(),
            status: text("status"),
            input: value["input"].clone(),
            content: value["content"].as_array().cloned().unwrap_or_default(),
            output: value["output"].clone(),
            ..Call::default()
        }
    }

    fn block(resource: Value) -> Value {
        json!({"type": "content", "content": {"type": "resource", "resource": resource}})
    }

    fn forecast() -> Value {
        json!({
            "uri": "ui://weather/forecast",
            "mimeType": "text/html;profile=mcp-app",
            "text": "<p>forecast</p>",
            "_meta": {"ui": {"csp": {"connectDomains": ["https://api.weather.example", "http://localhost:1"]}, "prefersBorder": true}},
        })
    }

    #[test]
    fn only_declared_public_origins_are_kept() {
        let csp = read_csp(&json!({
            "connectDomains": [
                "https://api.weather.example", "wss://live.weather.example:8443", "https://*.tiles.example.com", "http://localhost:3000", "https://app.localhost",
                "https://127.0.0.1", "https://10.0.0.8", "https://printer.local", "https://db.internal", "https://box.tailnet.ts.net", "https://router.lan",
                "https://intranet", "https://*.com", "https://example.com/path", "example.com", "*", "'unsafe-eval'", "https:", 42,
            ],
            "resourceDomains": ["https://cdn.example.org"],
            "frameDomains": "https://frames.example",
            "baseUriDomains": [],
        }))
        .unwrap();
        assert_eq!(
            csp_json(&csp),
            json!({"connectDomains": ["https://api.weather.example", "wss://live.weather.example:8443", "https://*.tiles.example.com"], "resourceDomains": ["https://cdn.example.org"]})
        );
        assert_eq!(read_csp(&json!({"connectDomains": ["http://localhost"]})), None);
        assert_eq!(read_csp(&Value::Null), None);
        let many: Vec<String> = (0..40).map(|ix| format!("https://h{ix}.example.com")).collect();
        assert_eq!(read_csp(&json!({ "connectDomains": many })).unwrap().connect_domains.len(), 32);
    }

    #[test]
    fn the_policy_comes_first_and_the_bootstraps_before_any_script_of_the_app() {
        let page = document("<!DOCTYPE html><html><head><script>app()</script></head><body>x</body></html>", None, "proof-1");
        assert!(page.starts_with("<!DOCTYPE html><meta http-equiv=\"Content-Security-Policy\" content=\"default-src"));
        let places: Vec<usize> = [DOCUMENT_MESSAGE, "document.cookie", COLOR_SCHEME_PARAM, "app()"].iter().map(|text| page.find(text).unwrap()).collect();
        assert!(places.is_sorted(), "{places:?}");
        assert!(page.contains("proof:\"proof-1\""));
    }

    #[test]
    fn a_fragment_gets_a_doctype_and_a_proof_cannot_close_the_script() {
        let csp = read_csp(&json!({"connectDomains": ["https://api.example.com"]}));
        let page = document("<p>hi</p>", csp.as_ref(), "</script><b>");
        assert!(page.starts_with("<!doctype html><meta http-equiv=\"Content-Security-Policy\""));
        assert!(page.contains("connect-src https://api.example.com"));
        assert!(!page.contains("</script><b>"));
        assert!(page.ends_with("<p>hi</p>"));
    }

    #[test]
    fn a_frame_stays_between_80_and_2000_pixels() {
        for (height, expected) in [(f64::NAN, 320.), (f64::INFINITY, 320.), (10., 80.), (5000., 2000.), (123.6, 124.)] {
            assert_eq!(clamp_height(height), expected);
        }
    }

    #[test]
    fn an_app_is_known_by_its_profile_or_its_address() {
        for (mime, uri, expected) in [
            ("text/html;profile=mcp-app", "x", true),
            ("text/html; profile=mcp-app", "x", true),
            ("text/html", "ui://weather/forecast", true),
            ("text/html", "file:///tmp/a.html", false),
            ("text/plain", "ui://x", false),
        ] {
            assert_eq!(is_app_resource(&json!({"mimeType": mime, "uri": uri})), expected, "{mime} {uri}");
        }
    }

    #[test]
    fn a_title_names_the_server_and_the_tool() {
        for (title, server, tool) in [
            ("mcp__weather__get_forecast", "weather", "get_forecast"),
            ("mcp__claude_ai_Notion__search {\"q\":1}", "claude_ai_Notion", "search"),
            ("Forecast", "Forecast", "Forecast"),
            ("", "app", "app"),
        ] {
            assert_eq!(tool_names(title), (server.to_string(), tool.to_string()));
        }
    }

    #[test]
    fn a_call_shows_the_app_it_returned_with_its_input_and_result() {
        let output = json!({"content": [{"type": "text", "text": "sunny"}], "structuredContent": {"celsius": 3}, "_meta": null});
        let apps =
            apps_of_call(&call(json!({"id": "t1", "title": "mcp__weather__get_forecast", "status": "completed", "input": {"city": "Kraków"}, "content": [block(forecast())], "output": output})));
        let expected = McpApp {
            key: "t1:ui://weather/forecast".into(),
            uri: "ui://weather/forecast".into(),
            html: "<p>forecast</p>".into(),
            server: "weather".into(),
            tool: "get_forecast".into(),
            csp: Some(McpAppCsp { connect_domains: vec!["https://api.weather.example".into()], ..McpAppCsp::default() }),
            prefers_border: Some(true),
            input: json!({"city": "Kraków"}),
            result: Some(output),
            ..McpApp::default()
        };
        assert_eq!(apps, [expected]);
    }

    #[test]
    fn only_the_adapter_names_the_server_and_the_saved_page() {
        let mut saved = forecast();
        saved.as_object_mut().unwrap().remove("text");
        let from = json!({"server": "weather", "tool": "get_forecast", "document": "ab"});
        let mut item = block(saved);
        item["app"] = from.clone();
        let shown = |content: Value| apps_of_call(&call(json!({"id": "t4", "title": "demo.show", "status": "completed", "input": {}, "content": content})));
        let found = &shown(json!([{"type": "content", "content": {"type": "text", "text": "cut"}}, item]))[0];
        assert_eq!((found.server.as_str(), found.tool.as_str(), found.document.as_deref(), found.call.as_deref(), found.html.as_str()), ("weather", "get_forecast", Some("ab"), Some("t4"), ""));
        assert_eq!(found.result, None);
        let mut forged = forecast();
        forged["app"] = from;
        let forged = &shown(json!([block(forged)]))[0];
        assert_eq!((forged.server.as_str(), forged.call.as_deref()), ("demo.show", None));
    }

    #[test]
    fn a_running_call_has_no_result_and_text_becomes_a_block() {
        let shown = |status: &str, output: Value| {
            apps_of_call(&call(
                json!({"id": "t2", "title": "Forecast", "status": status, "input": {}, "content": [block(forecast()), {"type": "content", "content": {"type": "text", "text": "sunny"}}], "output": output}),
            ))
        };
        assert_eq!(shown("in_progress", Value::Null)[0].result, None);
        assert_eq!(shown("completed", "sunny".into())[0].result, Some(json!({"content": [{"type": "text", "text": "sunny"}]})));
        assert_eq!(shown("failed", Value::Null)[0].result, Some(json!({"content": [{"type": "text", "text": "sunny"}], "isError": true})));
    }

    #[test]
    fn plain_html_and_an_app_without_a_page_are_no_apps() {
        for resource in [json!({"uri": "file:///tmp/a.html", "mimeType": "text/html", "text": "<p>a</p>"}), json!({"uri": "ui://x", "mimeType": "text/html;profile=mcp-app"})] {
            assert_eq!(apps_of_call(&call(json!({"id": "t3", "title": "Render", "status": "completed", "input": {}, "content": [block(resource)]}))), []);
        }
    }

    #[test]
    fn a_ui_resource_in_a_message_is_an_app() {
        let app = app_of_html("ui://board/view", "<p>b</p>").unwrap();
        assert_eq!((app.server.as_str(), app.html.as_str(), &app.input), ("board", "<p>b</p>", &json!({})));
        assert_eq!(app_of_html("https://example.com/a.html", "<p>b</p>"), None);
    }

    #[test]
    fn the_theme_gets_the_standard_names() {
        let theme = |name: &str| {
            Some(
                match name {
                    "--background" => "#111",
                    "--foreground" => "#eee",
                    "--font-mono" => "JetBrains Mono",
                    "--accent" => "",
                    _ => return None,
                }
                .to_string(),
            )
        };
        assert_eq!(
            style_variables(theme),
            json!({"--color-background-primary": "#111", "--color-background-inverse": "#eee", "--color-text-primary": "#eee", "--color-text-inverse": "#111", "--font-mono": "JetBrains Mono"}),
        );
    }
}
