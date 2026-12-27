//! The scripts the app runs in a tab's page through the DevTools protocol. They run in an isolated world, `ade`,
//! which shares the page's DOM but none of its JavaScript: the page cannot see them, call the binding they report
//! through, or change the functions they use. Only the element description runs in the page's own world, on the
//! element the user picked.

use serde::Serialize;

/// The isolated world the app's scripts run in.
pub const WORLD: &str = "ade";
/// The binding the world reports keys through; `Runtime.addBinding` gives it to the `ade` world only.
pub const BINDING: &str = "__adeBrowser";

/// Keys the app handles while the page has focus, as T3 Code's preview forwards them. Find and zoom go to the page
/// first and reach the app only when the page did not take them (`preventDefault`), so a page with its own find keeps
/// it. Reload, the address bar and the window's keys (the preview's toggle, back and forward, F6 between the panes)
/// never reach the page. Escape is reported and left to the page: it ends a pick. A held key repeats only zoom.
pub const KEYS_SCRIPT: &str = r#"(() => {
  if (globalThis.__adeKeys) return;
  globalThis.__adeKeys = true;
  const mac = /Mac|iPhone|iPad/.test(navigator.platform);
  const pageFirst = new Set(["find", "zoomIn", "zoomOut", "zoomReset"]);
  const repeats = new Set(["zoomIn", "zoomOut"]);
  const commandOf = (event) => {
    if (event.key === "F6") return event.altKey ? null : event.shiftKey ? "focusPrevious" : "focusNext";
    const command = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!command || event.altKey) return null;
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
    switch (key) {
      case "r": return event.shiftKey ? "hardReload" : "reload";
      case "=": case "+": return "zoomIn";
      case "-": case "_": return "zoomOut";
      case "j": return event.shiftKey ? "toggle" : null;
      case "f": return event.shiftKey ? null : "find";
      case "l": return event.shiftKey ? null : "address";
      case "0": return event.shiftKey ? null : "zoomReset";
      case "[": return event.shiftKey ? null : "back";
      case "]": return event.shiftKey ? null : "forward";
      default: return null;
    }
  };
  // In the capture phase on the window, which the app's world joined before the page's first script ran.
  addEventListener("keydown", (event) => {
    if (!event.isTrusted || event.isComposing) return;
    const send = globalThis.__adeBrowser;
    if (typeof send !== "function") return;
    if (event.key === "Escape") {
      send(JSON.stringify({ key: "escape" }));
      return;
    }
    const command = commandOf(event);
    if (!command) return;
    const report = !event.repeat || repeats.has(command);
    if (pageFirst.has(command)) {
      // Once every listener of the page has run.
      setTimeout(() => {
        if (report && !event.defaultPrevented) send(JSON.stringify({ key: command }));
      });
      return;
    }
    event.preventDefault();
    event.stopImmediatePropagation();
    if (report) send(JSON.stringify({ key: command }));
  }, true);
})();"#;

/// Whether the page sounds, for the tab's speaker: reports `{ audible }` through the binding when a media element of
/// the document starts or stops playing with sound. CEF tells an app no such thing short of taking the page's audio
/// stream away from the speakers, so this is the document's own view: it misses Web Audio, an element that was never
/// in the document, one inside a shadow tree and a frame of another site. Muting the tab does not change it, as the
/// page plays on, unheard.
pub const AUDIO_SCRIPT: &str = r#"(() => {
  if (globalThis.__adeAudio) return;
  const playing = new Set();
  let audible = false;
  let timer = 0;
  const sounds = (media) => {
    if (media.paused || media.ended || media.muted || !(media.volume > 0) || media.readyState < 3) return false;
    const stream = media.srcObject;
    if (stream && typeof stream.getAudioTracks === "function") {
      return stream.getAudioTracks().some((track) => track.enabled && !track.muted && track.readyState === "live");
    }
    // Chromium counts the audio it decoded: a video without a sound track decodes none.
    const decoded = media.webkitAudioDecodedByteCount;
    return typeof decoded !== "number" || decoded > 0;
  };
  const send = () => {
    const report = globalThis.__adeBrowser;
    if (typeof report === "function") report(JSON.stringify({ audible }));
  };
  const check = () => {
    let now = false;
    for (const media of playing) {
      if (media.paused || media.ended) playing.delete(media);
      else if (sounds(media)) now = true;
    }
    if (now !== audible) {
      audible = now;
      send();
    }
    // Decoded audio and a stream's tracks change without an event; only a playing element is asked again.
    if (playing.size && !timer) timer = setInterval(check, 1000);
    if (!playing.size && timer) {
      clearInterval(timer);
      timer = 0;
    }
  };
  const isMedia = (target) => target instanceof HTMLMediaElement;
  for (const type of ["play", "playing"]) {
    document.addEventListener(type, (event) => {
      if (!isMedia(event.target)) return;
      playing.add(event.target);
      check();
    }, true);
  }
  // Media events do not bubble; the capture phase sees those of every element in the document.
  for (const type of ["pause", "ended", "emptied", "volumechange", "waiting", "canplay"]) {
    document.addEventListener(type, (event) => {
      if (isMedia(event.target)) check();
    }, true);
  }
  for (const media of document.querySelectorAll("audio, video")) {
    if (!media.paused) playing.add(media);
  }
  // The window asks again once the world has its binding: a page may play before that.
  globalThis.__adeAudio = send;
  check();
})();"#;

/// Asks `AUDIO_SCRIPT`'s world to report again.
pub const AUDIO_REPORT: &str = "typeof globalThis.__adeAudio === \"function\" && globalThis.__adeAudio()";

/// Find in page: marks every match with the CSS Custom Highlight API, the current one apart, and scrolls to it.
/// Called with `(query, forward, next)` in the `ade` world, which keeps its state between calls. Text split across
/// elements is not found; frames other than the main one are not searched.
pub const FIND_FUNCTION: &str = r#"function (query, forward, next) {
  const state = (globalThis.__adeFind ??= { query: "", ranges: [], index: -1, sheet: null });
  const registry = globalThis.CSS && CSS.highlights;
  const paint = () => {
    if (!registry || typeof Highlight !== "function") return;
    registry.set("ade-find", new Highlight(...state.ranges));
    const current = state.ranges[state.index];
    if (!current) {
      registry.delete("ade-find-active");
      return;
    }
    const active = new Highlight(current);
    active.priority = 1;
    registry.set("ade-find-active", active);
    current.startContainer.parentElement?.scrollIntoView({ block: "center", inline: "nearest" });
  };
  if (!query) {
    registry?.delete("ade-find");
    registry?.delete("ade-find-active");
    Object.assign(state, { query: "", ranges: [], index: -1 });
    return { matches: 0, active: 0 };
  }
  if (!state.sheet && typeof CSSStyleSheet === "function") {
    state.sheet = new CSSStyleSheet();
    state.sheet.replaceSync(
      "::highlight(ade-find){background-color:#fde047;color:#000}::highlight(ade-find-active){background-color:#f97316;color:#000}",
    );
  }
  if (state.sheet && !document.adoptedStyleSheets.includes(state.sheet)) {
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, state.sheet];
  }
  const stale = state.ranges.some((range) => range.collapsed);
  if (query !== state.query || !next || stale) {
    const needle = query.toLowerCase();
    const ranges = [];
    const root = document.body ?? document.documentElement;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const parent = node.parentElement;
        if (!parent || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|TEXTAREA)$/.test(parent.tagName)) return NodeFilter.FILTER_REJECT;
        if (parent.checkVisibility && !parent.checkVisibility({ checkVisibilityCSS: true })) return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_ACCEPT;
      },
    });
    for (let node = walker.nextNode(); node && ranges.length < 1000; node = walker.nextNode()) {
      const haystack = node.data.toLowerCase();
      for (let at = haystack.indexOf(needle); at !== -1 && ranges.length < 1000; at = haystack.indexOf(needle, at + needle.length)) {
        const range = document.createRange();
        range.setStart(node, Math.min(at, node.length));
        range.setEnd(node, Math.min(at + needle.length, node.length));
        ranges.push(range);
      }
    }
    const keep = query === state.query && !next ? state.index : 0;
    Object.assign(state, { query, ranges, index: ranges.length ? Math.min(Math.max(keep, 0), ranges.length - 1) : -1 });
    if (next && !forward && ranges.length) state.index = ranges.length - 1;
  } else if (state.ranges.length) {
    const count = state.ranges.length;
    state.index = (state.index + (forward ? 1 : -1) + count) % count;
  }
  paint();
  return { matches: state.ranges.length, active: state.index + 1 };
}"#;

/// What the chat gets about the element the user picked, called on the element in its page's world.
pub const DESCRIBE_FUNCTION: &str = r##"function () {
  const element = this.nodeType === 1 ? this : this.parentElement;
  if (!element) return null;
  const PROPERTIES = [
    "display", "position", "top", "right", "bottom", "left", "width", "height", "margin", "padding", "border",
    "border-radius", "box-sizing", "color", "background-color", "background-image", "font-family", "font-size",
    "font-weight", "line-height", "letter-spacing", "text-align", "opacity", "z-index", "overflow", "flex-direction",
    "justify-content", "align-items", "gap", "grid-template-columns", "box-shadow", "transform",
  ];
  const selector = (node) => {
    const parts = [];
    while (node && node.nodeType === 1 && node !== document.documentElement) {
      if (node.id) {
        parts.unshift("#" + CSS.escape(node.id));
        break;
      }
      let part = node.tagName.toLowerCase();
      const parent = node.parentElement;
      const same = parent ? Array.from(parent.children).filter((child) => child.tagName === node.tagName) : [];
      if (same.length > 1) part += ":nth-of-type(" + (same.indexOf(node) + 1) + ")";
      parts.unshift(part);
      node = parent;
    }
    return parts.join(" > ");
  };
  const box = element.getBoundingClientRect();
  const computed = getComputedStyle(element);
  const styles = {};
  for (const property of PROPERTIES) {
    const value = computed.getPropertyValue(property);
    if (value) styles[property] = value;
  }
  const attributes = {};
  for (const attribute of Array.from(element.attributes).slice(0, 40)) attributes[attribute.name] = attribute.value.slice(0, 300);
  return {
    url: location.href,
    title: document.title,
    tag: element.tagName.toLowerCase(),
    selector: selector(element),
    text: String(element.innerText ?? element.textContent ?? "").trim().slice(0, 1000),
    html: element.outerHTML.slice(0, 4000),
    attributes,
    styles,
    rect: { x: box.left, y: box.top, width: box.width, height: box.height },
  };
}"##;

/// The highlight the page shows while the user picks an element, in DevTools' colours.
pub fn inspect_highlight() -> serde_json::Value {
    serde_json::json!({
        "showInfo": true,
        "showStyles": false,
        "showAccessibilityInfo": false,
        "contentColor": { "r": 111, "g": 168, "b": 220, "a": 0.66 },
        "paddingColor": { "r": 147, "g": 196, "b": 125, "a": 0.55 },
        "borderColor": { "r": 255, "g": 229, "b": 153, "a": 0.66 },
        "marginColor": { "r": 246, "g": 178, "b": 107, "a": 0.66 },
    })
}

/// A command the page's keys ask of the window's tab, as `browser-key` names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub enum BrowserKey {
    Find,
    Address,
    /// The window's key that shows or hides the browser.
    Toggle,
    /// The window's back and forward.
    Back,
    Forward,
    /// The window's keys that move focus between its parts.
    FocusNext,
    FocusPrevious,
    Reload,
    HardReload,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl BrowserKey {
    pub const ALL: [BrowserKey; 12] = [
        BrowserKey::Find,
        BrowserKey::Address,
        BrowserKey::Toggle,
        BrowserKey::Back,
        BrowserKey::Forward,
        BrowserKey::FocusNext,
        BrowserKey::FocusPrevious,
        BrowserKey::Reload,
        BrowserKey::HardReload,
        BrowserKey::ZoomIn,
        BrowserKey::ZoomOut,
        BrowserKey::ZoomReset,
    ];

    /// The name `KEYS_SCRIPT` sends and `browser-key` carries.
    pub fn name(self) -> &'static str {
        match self {
            BrowserKey::Find => "find",
            BrowserKey::Address => "address",
            BrowserKey::Toggle => "toggle",
            BrowserKey::Back => "back",
            BrowserKey::Forward => "forward",
            BrowserKey::FocusNext => "focusNext",
            BrowserKey::FocusPrevious => "focusPrevious",
            BrowserKey::Reload => "reload",
            BrowserKey::HardReload => "hardReload",
            BrowserKey::ZoomIn => "zoomIn",
            BrowserKey::ZoomOut => "zoomOut",
            BrowserKey::ZoomReset => "zoomReset",
        }
    }

    /// Whether the window takes the keyboard back first: the find field, the address bar and the window's own keys
    /// need it, while reload and zoom leave it in the page.
    pub fn leaves_page(self) -> bool {
        !matches!(self, BrowserKey::Reload | BrowserKey::HardReload | BrowserKey::ZoomIn | BrowserKey::ZoomOut | BrowserKey::ZoomReset)
    }
}

/// A key the page reported: Escape, or a command for the window's tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageKey {
    Escape,
    Command(BrowserKey),
}

/// What a name `KEYS_SCRIPT` sent asks for. Only the app's own world has the binding; any other name is dropped.
pub fn page_key(name: &str) -> Option<PageKey> {
    if name == "escape" {
        return Some(PageKey::Escape);
    }
    BrowserKey::ALL.into_iter().find(|key| key.name() == name).map(PageKey::Command)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_names_map_to_the_windows_commands() {
        assert_eq!(page_key("escape"), Some(PageKey::Escape));
        assert_eq!(page_key("find"), Some(PageKey::Command(BrowserKey::Find)));
        assert_eq!(page_key("focusPrevious"), Some(PageKey::Command(BrowserKey::FocusPrevious)));
        assert_eq!(page_key("hardReload"), Some(PageKey::Command(BrowserKey::HardReload)));
        assert_eq!(page_key("zoomIn"), Some(PageKey::Command(BrowserKey::ZoomIn)));
        for name in ["", "Escape", "close", "devTools", "__proto__", "find "] {
            assert_eq!(page_key(name), None, "{name}");
        }
        let leaving: Vec<&str> = BrowserKey::ALL.into_iter().filter(|key| key.leaves_page()).map(BrowserKey::name).collect();
        assert_eq!(leaving, ["find", "address", "toggle", "back", "forward", "focusNext", "focusPrevious"]);
    }

    #[test]
    fn a_keys_name_is_the_one_the_event_carries() {
        for key in BrowserKey::ALL {
            assert_eq!(serde_json::to_value(key).unwrap(), key.name(), "{key:?}");
        }
    }

    #[test]
    fn the_key_script_sends_only_names_the_window_knows() {
        assert!(KEYS_SCRIPT.contains("!event.isTrusted || event.isComposing"));
        assert!(KEYS_SCRIPT.contains(BINDING));
        // Every name page_key reads is one the script can send.
        for name in BrowserKey::ALL.into_iter().map(BrowserKey::name).chain(["escape"]) {
            assert!(KEYS_SCRIPT.contains(&format!("\"{name}\"")), "{name}");
            assert!(page_key(name).is_some(), "{name}");
        }
    }
}
