//! The consent page of a sign-in, served by this computer under the address the request used. It is three static
//! files, the same for every sign-in: nothing a request says is written into them, the page asks for what it shows
//! (`oauth::approval`) and sets it as text. Its policy lets it load its own script and style and talk to its own
//! origin, and nothing else; it cannot be framed, and it posts no form anywhere.

use super::access::Request;
use crate::client_access::Response;

const HTML: &str = include_str!("connect.html");
const SCRIPT: &str = include_str!("connect.js");
const STYLE: &str = concat!(include_str!("../standalone.css"), include_str!("connect.css"));
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'";
/// A page that only says something: it runs no script at all.
const QUIET_POLICY: &str = "default-src 'none'; style-src 'self'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'";

fn served(request: &Request, mime: &str, body: &str) -> Response {
    if request.method != "GET" {
        return Response::error(405, "method_not_allowed", "This address is read with GET.").with("Allow", "GET");
    }
    Response::bytes(mime, body.as_bytes().to_vec()).with("Cache-Control", "no-store").with("Content-Security-Policy", POLICY)
}

/// `/connect-agent`.
pub fn consent(request: &Request) -> Response {
    served(request, "text/html; charset=utf-8", HTML)
}

/// `/connect-agent/app.js`.
pub fn script(request: &Request) -> Response {
    served(request, "text/javascript; charset=utf-8", SCRIPT)
}

/// `/connect-agent/app.css`.
pub fn style(request: &Request) -> Response {
    served(request, "text/css; charset=utf-8", STYLE)
}

fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A sign-in that cannot go on, told to the person at the browser. `reason` is this module's own words: nothing the
/// request said is repeated, and the browser is not sent anywhere.
pub fn refusal(reason: &str) -> Response {
    let html = format!(
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"referrer\" content=\"no-referrer\">\n<meta name=\"color-scheme\" content=\"light dark\">\n<title>Agent could not start this sign-in</title>\n<link rel=\"stylesheet\" href=\"/connect-agent/app.css\">\n</head>\n<body>\n<main>\n<h1>Agent could not start this sign-in</h1>\n<p>{}</p>\n<p class=\"hint\">Nothing was approved and nothing was sent to the app. You can close this page.</p>\n</main>\n</body>\n</html>\n",
        escaped(reason)
    );
    Response::bytes("text/html; charset=utf-8", html.into_bytes()).status(400).with("Cache-Control", "no-store").with("Content-Security-Policy", QUIET_POLICY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_runs_only_its_own_script_and_a_refusal_runs_none() {
        // Negative: nothing inline, nothing from another origin, no way to be framed or to post a form.
        for file in [HTML, SCRIPT, STYLE] {
            assert!(!file.contains("http://") && !file.contains("https://") && !file.contains("//cdn"), "nothing is loaded from elsewhere");
        }
        for inline in ["<script>", "javascript:", "onclick", "onerror", "onload", "style=\"", "<iframe", "<form action"] {
            assert!(!HTML.contains(inline), "{inline}");
        }
        assert!(!SCRIPT.contains("innerHTML") && !SCRIPT.contains("eval(") && !SCRIPT.contains("document.write") && !SCRIPT.contains("document.cookie") && !SCRIPT.contains("localStorage"));
        assert!(!POLICY.contains("unsafe") && !POLICY.contains('*') && !QUIET_POLICY.contains("script-src"));
        let refused = refusal("<img src=x onerror=alert(1)> \"quoted\" & 'more'");
        let html = String::from_utf8(refused.body.clone()).unwrap();
        assert_eq!(refused.status, 400);
        assert!(!html.contains("<img") && html.contains("&lt;img src=x onerror=alert(1)&gt; &quot;quoted&quot; &amp; &#39;more&#39;"), "{html}");
        assert!(!html.contains("<script"), "a refusal has no script");
    }
}
