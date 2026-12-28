//! HTML an agent wrote, made safe to show (`file-html.tsx`): no scripts, forms, links or addresses to fetch. The page
//! gets what is left in a sandboxed frame without scripts, under a policy that lets nothing load either.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{BufferQueue, Tag, TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};

const POLICY: &str = "default-src 'none'; base-uri 'none'; form-action 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:";
/// Dropped with everything inside them.
const GONE: [&str; 15] = ["script", "iframe", "frame", "object", "embed", "portal", "textarea", "select", "foreignobject", "template", "noscript", "noembed", "noframes", "xmp", "title"];
/// Dropped while what stands inside them stays.
const UNWRAPPED: [&str; 10] = ["base", "link", "meta", "form", "input", "button", "html", "head", "body", "plaintext"];
/// Of `GONE`, those without an end tag.
const VOID: [&str; 2] = ["embed", "frame"];
const ATTRIBUTES: [&str; 14] = ["autoplay", "srcset", "background", "poster", "action", "formaction", "ping", "href", "xlink:href", "srcdoc", "target", "download", "http-equiv", "is"];

const MAX_PICTURES: usize = 12;
const MAX_PATH: usize = 4096;

/// The pictures of the session's folder that the page names, at most twelve.
pub fn local_images(html: &str) -> Vec<String> {
    let found = Pictures::default();
    let found = read(html, found);
    found.0.into_inner()
}

/// The document of `html`: `dark` paints it as the window is, `images` holds the data of its local pictures.
pub fn document(html: &str, dark: Option<bool>, images: &HashMap<String, String>) -> String {
    let clean = read(html, Clean { out: RefCell::default(), skipped: RefCell::default(), images }).out.into_inner();
    let theme = dark.map_or_else(String::new, |dark| {
        let scheme = if dark { "dark" } else { "light" };
        format!("<style>:root{{color-scheme:{scheme}}}body{{color:CanvasText;background:Canvas}}img,svg,video{{max-width:100%}}</style>")
    });
    format!("<!doctype html><html><head><meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">{theme}</head><body>{clean}</body></html>")
}

/// The page around the document: a frame whose sandbox allows nothing. Its own policy keeps scripts out of the page and,
/// inherited, out of the frame. The web view may not switch them off: WebKit then takes `srcdoc` away as it reads it.
///
/// The page is far higher than what it shows, with the frame fixed in the view: a turn of the wheel the document has no
/// use for scrolls the page, unseen, as it would the transcript around a browser's frame. `ROLLS` tells of it.
pub fn framed(document: &str) -> String {
    let source = document.replace('&', "&amp;").replace('"', "&quot;");
    format!(
        "<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'; object-src 'none'; connect-src 'none'; base-uri 'none'; form-action 'none'\"><meta name=\"color-scheme\" content=\"light dark\"><style>html{{overscroll-behavior:none}}::-webkit-scrollbar{{display:none}}body{{margin:0;height:200000px}}iframe{{position:fixed;inset:0;width:100%;height:100%;border:0}}</style><iframe sandbox=\"\" referrerpolicy=\"no-referrer\" srcdoc=\"{source}\"></iframe>"
    )
}

/// Posts how far `framed` was scrolled, in px, and brings it back to its middle once it rests.
pub const ROLLS: &str = r#"addEventListener("load", () => {
  let at, rest;
  const home = () => { scrollTo(0, 100000); at = scrollY; };
  home();
  addEventListener("scroll", () => {
    const by = scrollY - at;
    if (!by) return;
    at = scrollY;
    ipc.postMessage(String(by));
    clearTimeout(rest);
    rest = setTimeout(home, 300);
  });
});"#;

fn read<S: TokenSink>(html: &str, sink: S) -> S {
    let mut input = BufferQueue::default();
    input.push_back(StrTendril::from(html));
    let mut reader = Tokenizer::new(sink, TokenizerOpts::default());
    // A sink that never blocks lets the reader take all of it at once.
    let _ = reader.feed(&mut input);
    reader.end();
    reader.sink
}

/// How the text inside an element reads: as the parser of a page would take it, so that no tag hides in it.
fn content<H>(tag: &Tag) -> TokenSinkResult<H> {
    match (&tag.kind, tag.name.as_ref()) {
        (TagKind::StartTag, "title" | "textarea") => TokenSinkResult::RawData(RawKind::Rcdata),
        (TagKind::StartTag, "style" | "xmp" | "iframe" | "noembed" | "noframes") => TokenSinkResult::RawData(RawKind::Rawtext),
        (TagKind::StartTag, "script") => TokenSinkResult::RawData(RawKind::ScriptData),
        _ => TokenSinkResult::Continue,
    }
}

#[derive(Default)]
struct Pictures(RefCell<Vec<String>>);

impl TokenSink for Pictures {
    type Handle = ();

    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        let Token::TagToken(tag) = token else { return TokenSinkResult::Continue };
        if &*tag.name == "img" && tag.kind == TagKind::StartTag {
            let source = tag.attrs.iter().find(|attribute| &*attribute.name.local == "src").map(|attribute| attribute.value.to_string()).unwrap_or_default();
            let named = [".png", ".jpg", ".jpeg", ".gif", ".webp"].iter().any(|end| source.to_ascii_lowercase().ends_with(end));
            let mut found = self.0.borrow_mut();
            if named && source.len() <= MAX_PATH && !source.starts_with("//") && !source.contains(['\\', ':']) && found.len() < MAX_PICTURES && !found.contains(&source) {
                found.push(source);
            }
        }
        content(&tag)
    }
}

struct Clean<'a> {
    out: RefCell<String>,
    /// The element whose content is dropped, and how many of its kind are open.
    skipped: RefCell<Option<(String, Cell<usize>)>>,
    images: &'a HashMap<String, String>,
}

impl Clean<'_> {
    fn tag(&self, tag: &Tag) {
        let name = tag.name.to_string().to_ascii_lowercase();
        let starts = tag.kind == TagKind::StartTag;
        let mut skipped = self.skipped.borrow_mut();
        if let Some((within, depth)) = skipped.as_ref() {
            if *within == name && !(starts && tag.self_closing) {
                depth.set(if starts { depth.get() + 1 } else { depth.get() - 1 });
            }
            if depth.get() == 0 {
                *skipped = None;
            }
            return;
        }
        if GONE.contains(&name.as_str()) {
            if starts && !tag.self_closing && !VOID.contains(&name.as_str()) {
                *skipped = Some((name, Cell::new(1)));
            }
            return;
        }
        // A name with other characters could end the tag early when written out.
        if UNWRAPPED.contains(&name.as_str()) || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') {
            return;
        }
        let mut out = self.out.borrow_mut();
        if !starts {
            out.push_str(&format!("</{name}>"));
            return;
        }
        out.push_str(&format!("<{name}"));
        for attribute in &tag.attrs {
            let key = attribute.name.local.to_string().to_ascii_lowercase();
            if key.starts_with("on") || ATTRIBUTES.contains(&key.as_str()) || !key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':')) {
                continue;
            }
            let mut value = attribute.value.to_string();
            if key == "src" {
                if let Some(data) = self.images.get(&value).filter(|_| name == "img") {
                    value = data.clone();
                }
                let start = value.get(..11).unwrap_or(&value).to_ascii_lowercase();
                if !["data:image/", "data:video/", "data:audio/"].iter().any(|kind| start.starts_with(kind)) {
                    continue;
                }
            }
            out.push_str(&format!(" {key}=\"{}\"", value.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")));
        }
        out.push_str(if tag.self_closing { "/>" } else { ">" });
    }
}

impl TokenSink for Clean<'_> {
    type Handle = ();

    fn process_token(&mut self, token: Token, _: u64) -> TokenSinkResult<()> {
        match token {
            Token::TagToken(tag) => {
                self.tag(&tag);
                return content(&tag);
            }
            Token::CharacterTokens(text) if self.skipped.borrow().is_none() => {
                let mut out = self.out.borrow_mut();
                // Inside a style the text is CSS, where `<` never starts a tag and an entity would not be read.
                let css = out.rfind("<style").is_some_and(|start| !out[start..].contains("</style"));
                if css { out.push_str(&text) } else { out.push_str(&text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")) }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(html: &str) -> String {
        let page = document(html, None, &HashMap::new());
        let (_, body) = page.split_once("<body>").unwrap();
        body.strip_suffix("</body></html>").unwrap().to_string()
    }

    #[test]
    fn nothing_that_runs_or_loads_is_left() {
        assert_eq!(body("<p onclick=\"go()\" class=a>Hi<script>alert('<b>')</script></p>"), "<p class=\"a\">Hi</p>");
        assert_eq!(body("<a href=\"https://example.com\" target=_blank>link</a><base href=x><meta http-equiv=refresh content=0>"), "<a>link</a>");
        assert_eq!(body("<iframe src=x><b>in</b></iframe><object data=x><object></object>in</object>out"), "out");
        assert_eq!(body("<form action=x><input name=a><button>Send</button></form>"), "Send");
        assert_eq!(body("<img src=\"https://example.com/a.png\" srcset=x alt='\"quoted\"'>"), "<img alt=\"&quot;quoted&quot;\">");
        assert_eq!(body("<img src=\"DATA:image/png;base64,AA==\"><video src=\"data:text/html,x\"></video>"), "<img src=\"DATA:image/png;base64,AA==\"><video></video>");
    }

    #[test]
    fn text_and_styles_read_as_they_were() {
        assert_eq!(body("1 &lt; 2 &amp; 3"), "1 &lt; 2 &amp; 3");
        assert_eq!(body("<style>p > b { color: red }</style><p>a</p>"), "<style>p > b { color: red }</style><p>a</p>");
        assert_eq!(body("<svg viewBox=\"0 0 1 1\"><path d=\"M0 0\"/></svg>"), "<svg viewbox=\"0 0 1 1\"><path d=\"M0 0\"/></svg>");
    }

    #[test]
    fn local_pictures_are_named_and_filled_in() {
        let html = "<img src=a.png><img src=a.png><img src='sub/b.JPG'><img src=https://x.example/c.png><img src='//d.png'><img src='e.svg'>";
        assert_eq!(local_images(html), ["a.png", "sub/b.JPG"]);
        assert_eq!(local_images(&(0..20).map(|ix| format!("<img src={ix}.png>")).collect::<String>()).len(), 12);
        let images = HashMap::from([("a.png".to_string(), "data:image/png;base64,AA==".to_string())]);
        assert!(document("<img src=a.png>", Some(true), &images).contains("<img src=\"data:image/png;base64,AA==\">"));
    }

    #[test]
    fn the_policy_stands_before_the_page_and_the_frame_allows_nothing() {
        let page = document("<p>x</p>", Some(true), &HashMap::new());
        assert!(page.starts_with("<!doctype html><html><head><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'"));
        assert!(page.contains("color-scheme:dark"));
        let framed = framed(&page);
        assert!(framed.starts_with("<!doctype html><meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'; object-src 'none'"));
        assert!(framed.contains("<iframe sandbox=\"\""));
        assert!(!framed.contains("srcdoc=\"<!doctype html><html><head><meta http-equiv=\"Content"));
    }
}
