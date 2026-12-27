//! An HTML file as a page that can do nothing: no script, form, frame, link or address to fetch (`file-html.tsx`).

use std::cell::RefCell;

use html5ever::serialize::{SerializeOpts, TraversalScope, serialize};
use html5ever::tendril::TendrilSink as _;
use html5ever::{Attribute, LocalName, ParseOpts, QualName, namespace_url, ns, parse_fragment};
use markup5ever_rcdom::{Handle, NodeData, RcDom, SerializableHandle};

/// Before every byte of the file, also of one with a malformed head.
const POLICY: &str = "default-src 'none'; base-uri 'none'; form-action 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:";
/// Goes with all that is in it.
const GONE: [&str; 18] = [
    "animate",
    "base",
    "embed",
    "foreignobject",
    "frame",
    "iframe",
    "input",
    "link",
    "meta",
    "noembed",
    "noframes",
    "noscript",
    "plaintext",
    "script",
    "set",
    "template",
    "use",
    "xmp",
];
/// Gives its place to what is in it.
const OPENED: [&str; 7] = ["button", "form", "frameset", "object", "portal", "select", "textarea"];
const FORBIDDEN: [&str; 11] = ["action", "autoplay", "background", "download", "formaction", "href", "ping", "poster", "srcdoc", "srcset", "target"];

fn harmless(attribute: &Attribute) -> bool {
    let name = attribute.name.local.to_ascii_lowercase();
    if &*name == "src" {
        let value = attribute.value.to_ascii_lowercase();
        return ["data:image/", "data:video/", "data:audio/"].iter().any(|start| value.starts_with(start));
    }
    !name.starts_with("on") && !FORBIDDEN.contains(&&*name)
}

/// What may show of the children of `parent`, in their order.
fn keep(parent: &Handle, open: &mut Vec<Handle>) {
    let take = |children: &RefCell<Vec<Handle>>| children.take().into_iter().rev();
    let mut kept = Vec::new();
    let mut waiting: Vec<Handle> = take(&parent.children).collect();
    while let Some(node) = waiting.pop() {
        match &node.data {
            NodeData::Element { name, attrs, .. } => {
                let name = name.local.to_ascii_lowercase();
                if OPENED.contains(&&*name) {
                    waiting.extend(take(&node.children));
                } else if !GONE.contains(&&*name) {
                    attrs.borrow_mut().retain(harmless);
                    open.push(node.clone());
                    kept.push(node);
                }
            }
            NodeData::Text { .. } => kept.push(node),
            _ => {}
        }
    }
    parent.children.replace(kept);
}

/// The page of a file's `text`.
pub fn inert(text: &str) -> String {
    let context = QualName::new(None, ns!(html), LocalName::from("body"));
    let dom = parse_fragment(RcDom::default(), ParseOpts::default(), context, Vec::new()).one(text);
    let root = dom.document.children.borrow().first().cloned().unwrap_or_else(|| dom.document.clone());
    // Without a call for each level: a file may nest as deep as it likes.
    let mut open = vec![root.clone()];
    while let Some(node) = open.pop() {
        keep(&node, &mut open);
    }
    let mut body = Vec::new();
    let how = SerializeOpts { traversal_scope: TraversalScope::ChildrenOnly(None), ..SerializeOpts::default() };
    serialize(&mut body, &SerializableHandle::from(root), how).expect("memory takes what is written to it");
    format!(r#"<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="{POLICY}"></head><body>{}</body></html>"#, String::from_utf8_lossy(&body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        let page = inert(text);
        page.split_once("<body>").unwrap().1.strip_suffix("</body></html>").unwrap().into()
    }

    #[test]
    fn only_what_shows_is_left_of_a_page() {
        let page = "<!doctype html><html><head><title>T</title><base href='https://example.invalid'><style>p{color:red}</style></head><body onload='x()'>\
            <h1 onclick='x()' class=a>Document</h1><a href='https://example.invalid/path' target=_blank>A link</a><script>document.body.innerText='Changed'</script>\
            <form action='/post'><input><button formaction='/other'>Send</button></form><img src='./page.png' alt=one><img src='DATA:image/png;base64,AA' srcset='b 2x'>\
            <iframe src='/frame'>inside</iframe><svg><a xlink:href='/x'><text>drawn</text></a><foreignObject><p>no</p></foreignObject><use href='#a'/></svg>\
            <template><p>hidden</p></template><!-- note --></body></html>";
        assert_eq!(
            body(page),
            "<title>T</title><style>p{color:red}</style><h1 class=\"a\">Document</h1><a>A link</a>Send<img alt=\"one\"><img src=\"DATA:image/png;base64,AA\"><svg><a><text>drawn</text></a></svg>"
        );
    }

    #[test]
    fn the_policy_stands_before_every_byte_of_the_file() {
        let page = inert("</head><script>alert(1)</script><base href='https://example.com'><p>text");
        assert!(page.find("Content-Security-Policy").unwrap() < page.find("</head>").unwrap());
        assert!(page.ends_with("<body><p>text</p></body></html>"));
    }

    #[test]
    fn a_page_may_nest_as_deep_as_it_likes() {
        assert!(body(&"<div>".repeat(4_000)).starts_with("<div><div>"));
    }
}
