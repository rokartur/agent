// What the tools of an agent's browser ask of a page. It runs in an isolated world: the page's scripts see neither it
// nor the refs it hands out. `seq` stands for the document and for who has the tab, so a ref from before a navigation
// or a takeover never names another element.
function (seq, op, args) {
  const KEY = "__adeAgentBrowser";
  let state = globalThis[KEY];
  if (!state || state.seq !== seq) state = globalThis[KEY] = { seq, next: 1, refs: new Map(), known: new WeakMap() };
  const squeeze = (text) => (text || "").replace(/\s+/g, " ").trim();
  const tag = (e) => e.localName;

  /** The document, its open shadow roots and its frames of the same origin, theirs included. */
  const roots = () => {
    const found = [];
    const walk = (root) => {
      found.push(root);
      for (const e of root.querySelectorAll("*")) {
        if (e.shadowRoot) walk(e.shadowRoot);
        else if (tag(e) === "iframe" || tag(e) === "frame") {
          const inner = frameOf(e);
          if (inner) walk(inner);
        }
      }
    };
    walk(document);
    return found;
  };
  const frameOf = (e) => {
    try {
      return e.contentDocument;
    } catch {
      return null;
    }
  };
  const shown = (e) => {
    const style = e.ownerDocument.defaultView.getComputedStyle(e);
    if (style.visibility !== "visible" || style.display === "none") return false;
    const box = e.getBoundingClientRect();
    if (box.width > 0 && box.height > 0) return true;
    return style.display === "contents" && [...e.children].some(shown);
  };
  const attached = (e) => e.isConnected && (!e.ownerDocument.defaultView || e.ownerDocument.defaultView.document === e.ownerDocument);

  const INPUT_ROLES = { button: "button", submit: "button", reset: "button", image: "button", checkbox: "checkbox", radio: "radio", range: "slider", number: "spinbutton", search: "searchbox", file: "button" };
  const TAG_ROLES = { button: "button", select: "combobox", option: "option", optgroup: "group", textarea: "textbox", summary: "button", h1: "heading", h2: "heading", h3: "heading", h4: "heading", h5: "heading", h6: "heading", ul: "list", ol: "list", li: "listitem", nav: "navigation", main: "main", aside: "complementary", table: "table", thead: "rowgroup", tbody: "rowgroup", tfoot: "rowgroup", tr: "row", td: "cell", th: "columnheader", dialog: "dialog", form: "form", fieldset: "group", progress: "progressbar", meter: "meter", output: "status", article: "article", p: "paragraph", hr: "separator", iframe: "iframe", frame: "iframe", blockquote: "blockquote", code: "code", figure: "figure", video: "video", audio: "audio", menu: "list", details: "group" };
  const roleOf = (e) => {
    const given = squeeze(e.getAttribute("role")).split(" ")[0];
    if (given) return given === "none" || given === "presentation" ? "" : given;
    const name = tag(e);
    if (name === "a" || name === "area") return e.hasAttribute("href") ? "link" : "";
    if (name === "img") return e.getAttribute("alt") === "" ? "" : "img";
    if (name === "svg") return e.getAttribute("aria-label") ? "img" : "";
    if (name === "input") return e.type === "hidden" ? "" : INPUT_ROLES[e.type] || "textbox";
    if (name === "select" && (e.multiple || e.size > 1)) return "listbox";
    if (e.isContentEditable && !(e.parentElement && e.parentElement.isContentEditable)) return "textbox";
    if (name === "header" || name === "footer") return e.closest("article,aside,main,nav,section") ? "" : name === "header" ? "banner" : "contentinfo";
    if (name === "section") return e.getAttribute("aria-label") || e.getAttribute("aria-labelledby") ? "region" : "";
    return TAG_ROLES[name] || "";
  };
  const FROM_CONTENT = new Set(["button", "link", "heading", "option", "cell", "columnheader", "rowheader", "gridcell", "tab", "menuitem", "menuitemcheckbox", "menuitemradio", "treeitem", "checkbox", "radio", "switch", "tooltip"]);
  const nameOf = (e) => {
    const byId = (e.getAttribute("aria-labelledby") || "").split(/\s+/).filter(Boolean).map((id) => e.getRootNode().getElementById?.(id)).filter(Boolean);
    const label = squeeze(byId.map((node) => node.textContent).join(" ")) || squeeze(e.getAttribute("aria-label"));
    if (label) return label;
    if (e.labels && e.labels.length) return squeeze([...e.labels].map((node) => node.innerText).join(" "));
    if (tag(e) === "input" && ["button", "submit", "reset"].includes(e.type)) return squeeze(e.value) || (e.type === "submit" ? "Submit" : e.type === "reset" ? "Reset" : "");
    if (tag(e) === "input" && e.type === "file") return "Choose File";
    if (tag(e) === "fieldset") return squeeze(e.querySelector("legend")?.innerText);
    const own = squeeze(e.getAttribute("alt")) || (FROM_CONTENT.has(roleOf(e)) ? squeeze(e.innerText ?? e.textContent) || squeeze(e.querySelector?.("img[alt]")?.alt) : "");
    return own || squeeze(e.getAttribute("title")) || squeeze(e.getAttribute("placeholder"));
  };
  const secret = (e) => tag(e) === "input" && e.type === "password";
  const refOf = (e) => {
    let ref = state.known.get(e);
    if (!ref) state.known.set(e, (ref = `s${state.seq}e${state.next++}`));
    state.refs.set(ref, new WeakRef(e));
    return ref;
  };

  const MAX_LINES = 1500;
  const tree = () => {
    state.refs.clear();
    const lines = [];
    const quote = (text) => JSON.stringify(text.slice(0, 200));
    const children = (e) => {
      if (tag(e) === "iframe" || tag(e) === "frame") {
        const inner = frameOf(e);
        return inner && inner.body ? [inner.body] : [];
      }
      if (e.shadowRoot) return e.shadowRoot.childNodes;
      if (tag(e) === "slot") return e.assignedNodes().length ? e.assignedNodes() : e.childNodes;
      return e.childNodes;
    };
    const walk = (node, depth) => {
      if (lines.length >= MAX_LINES) return;
      if (node.nodeType === Node.TEXT_NODE) {
        const text = squeeze(node.data);
        if (text) lines.push(`${"  ".repeat(depth)}- text: ${text.slice(0, 500)}`);
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE || ["script", "style", "noscript", "template", "head"].includes(tag(node))) return;
      if (node.getAttribute("aria-hidden") === "true" || node.ownerDocument.defaultView.getComputedStyle(node).display === "none") return;
      const role = roleOf(node);
      const visible = shown(node);
      if (!role || !visible) {
        for (const child of children(node)) if (visible || child.nodeType !== Node.TEXT_NODE) walk(child, depth);
        return;
      }
      const name = nameOf(node);
      let line = `${"  ".repeat(depth)}- ${role}${name ? ` ${quote(name)}` : ""} [ref=${refOf(node)}]`;
      if (/^h[1-6]$/.test(tag(node))) line += ` [level=${tag(node)[1]}]`;
      if (node.disabled || node.getAttribute("aria-disabled") === "true") line += " [disabled]";
      if (node.checked || node.getAttribute("aria-checked") === "true") line += " [checked]";
      if (node.selected || node.getAttribute("aria-selected") === "true") line += " [selected]";
      const open = node.getAttribute("aria-expanded");
      if (open) line += open === "true" ? " [expanded]" : " [collapsed]";
      if (node.getRootNode().activeElement === node) line += " [focused]";
      if (role === "link") line += ` [url=${node.href.startsWith("data:") ? "data:" : node.href.slice(0, 300)}]`;
      if (["input", "textarea", "select"].includes(tag(node)) && !["button", "checkbox", "radio"].includes(role)) {
        const value = secret(node) ? (node.value ? "••••••••" : "") : tag(node) === "select" ? [...node.selectedOptions].map((o) => o.text.trim()).join(", ") : node.value;
        if (value) line += `: ${value.slice(0, 500)}`;
      }
      lines.push(line);
      if (tag(node) === "select" || tag(node) === "textarea") {
        if (tag(node) === "select") for (const option of node.options) walk(option, depth + 1);
        return;
      }
      const inner = [...children(node)];
      // A name read from the content says it all when nothing else is inside.
      if (FROM_CONTENT.has(role) && name && !node.querySelector("*:not(br):not(b):not(i):not(em):not(strong):not(span):not(svg):not(svg *)")) return;
      for (const child of inner) walk(child, depth + 1);
    };
    if (document.body) walk(document.body, 0);
    if (lines.length >= MAX_LINES) lines.push("- text: [cut]");
    return lines.join("\n");
  };
  const text = () => {
    const parts = [];
    const read = (doc) => {
      if (!doc || !doc.body) return;
      parts.push(doc.body.innerText);
      for (const frame of doc.querySelectorAll("iframe,frame")) if (shown(frame)) read(frameOf(frame));
    };
    read(document);
    return parts.join("\n");
  };

  /** The elements a locator names, or why it names none. */
  const all = (locator) => {
    const ref = /^aria-ref=(.+)$/.exec(locator);
    if (ref) {
      const e = state.refs.get(ref[1].trim())?.deref();
      return e && attached(e) ? { found: [e] } : { stale: true };
    }
    const query = (selector) => {
      try {
        return { found: roots().flatMap((root) => [...root.querySelectorAll(selector)]) };
      } catch {
        return { invalid: true };
      }
    };
    const role = /^role=([\w-]+)\s*(?:\[\s*name\s*=\s*("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')\s*(i)?\s*\])?$/.exec(locator);
    if (role) {
      const wanted = role[2] === undefined ? undefined : squeeze(role[2].slice(1, -1).replace(/\\(.)/g, "$1"));
      const same = (name) => (role[3] ? name.toLowerCase() === wanted.toLowerCase() : name === wanted);
      const every = query("*").found.filter((e) => roleOf(e) === role[1] && shown(e));
      return { found: wanted === undefined ? every : every.filter((e) => same(nameOf(e))) };
    }
    if (locator.startsWith("role=")) return { invalid: true };
    if (locator.startsWith("text=")) {
      const raw = locator.slice(5).trim();
      const exact = /^(["']).*\1$/.test(raw) && raw.length > 1;
      const wanted = squeeze(exact ? raw.slice(1, -1) : raw);
      if (!wanted) return { invalid: true };
      const has = (e) => {
        const own = squeeze(tag(e) === "input" && ["button", "submit", "reset"].includes(e.type) ? e.value : e.textContent);
        return exact ? own === wanted : own.toLowerCase().includes(wanted.toLowerCase());
      };
      const every = query("body *").found.filter((e) => !["script", "style", "noscript"].includes(tag(e)) && has(e));
      return { found: every.filter((e) => ![...e.children].some(has)) };
    }
    if (locator.startsWith("xpath=") || locator.startsWith("//")) {
      try {
        const found = document.evaluate(locator.replace(/^xpath=/, ""), document, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
        return { found: Array.from({ length: found.snapshotLength }, (_, at) => found.snapshotItem(at)).filter((node) => node.nodeType === Node.ELEMENT_NODE) };
      } catch {
        return { invalid: true };
      }
    }
    return query(locator.replace(/^css=/, ""));
  };
  /** The one element a locator names: of several, the only one that shows. */
  const one = (locator) => {
    const named = all(locator);
    if (!named.found) return named;
    const seen = named.found.length > 1 ? named.found.filter(shown) : named.found;
    if (seen.length > 1) return { many: seen.length };
    return seen.length ? { e: seen[0] } : { missing: true };
  };
  const focused = () => {
    let e = document.activeElement;
    for (;;) {
      const inner = e?.shadowRoot?.activeElement || ((tag(e || document.documentElement) === "iframe" && frameOf(e)?.activeElement) || null);
      if (!inner) return e;
      e = inner;
    }
  };
  /** The middle of what shows of the element, in the page's own viewport. */
  const place = (e) => {
    const box = e.getClientRects().length > 1 ? e.getClientRects()[0] : e.getBoundingClientRect();
    let [x, y] = [box.left + box.width / 2, box.top + box.height / 2];
    for (let view = e.ownerDocument.defaultView; view && view !== window; view = view.parent) {
      const frame = view.frameElement;
      if (!frame) break;
      const outer = frame.getBoundingClientRect();
      x += outer.left + frame.clientLeft;
      y += outer.top + frame.clientTop;
    }
    return { x, y, width: box.width, height: box.height };
  };
  const hit = (x, y) => {
    let [root, e] = [document, null];
    for (;;) {
      const at = root.elementFromPoint(x, y);
      if (!at || at === e) return e;
      e = at;
      if (at.shadowRoot) root = at.shadowRoot;
      else if (tag(at) === "iframe" && frameOf(at)) {
        const box = at.getBoundingClientRect();
        [x, y] = [x - box.left - at.clientLeft, y - box.top - at.clientTop];
        root = frameOf(at);
      } else return e;
    }
  };
  /** `inner` is in `outer`, through shadow roots too. */
  const within = (inner, outer) => {
    for (let node = inner; node; node = node.parentNode || node.host) if (node === outer) return true;
    return false;
  };
  const EDITABLE = (e) => e && (e.isContentEditable || tag(e) === "textarea" || (tag(e) === "input" && !["button", "submit", "checkbox", "radio", "file", "image", "reset"].includes(e.type)));
  const TYPED_WHOLE = ["date", "time", "datetime-local", "month", "week", "color", "range"];
  const changed = (e) => {
    e.dispatchEvent(new Event("input", { bubbles: true, composed: true }));
    e.dispatchEvent(new Event("change", { bubbles: true }));
  };

  switch (op) {
    case "ready":
      return document.readyState;
    case "size":
      return { width: innerWidth, height: innerHeight, scale: devicePixelRatio };
    case "snapshot":
      return { url: location.href, title: document.title, text: text().slice(0, 100000), tree: tree(), width: innerWidth, height: innerHeight, scale: devicePixelRatio };
    case "matches": {
      if (args.locator) {
        const named = all(args.locator);
        if (named.invalid || named.stale) return named;
        if (!named.found.some(shown)) return false;
      }
      if (args.url && !location.href.includes(args.url)) return false;
      return !args.text || squeeze(text()).includes(squeeze(args.text));
    }
    case "point": {
      const named = one(args.locator);
      if (!named.e) return named;
      const { e } = named;
      if (!shown(e)) return { hidden: true };
      if (args.enabled && (e.disabled || e.closest?.("[aria-disabled=true]"))) return { disabled: true };
      e.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      const at = place(e);
      if (args.open) {
        const top = hit(at.x, at.y);
        const label = top?.closest?.("label");
        if (top && !within(top, e) && !within(e, top) && label?.control !== e) return { covered: `<${tag(top)}>${squeeze(top.innerText).slice(0, 60)}` };
      }
      return at;
    }
    case "edit": {
      const named = args.locator ? one(args.locator) : { e: focused() };
      if (!named.e) return named;
      const { e } = named;
      if (!EDITABLE(e)) return { uneditable: true };
      if (e.disabled || e.readOnly) return { disabled: true };
      if (args.locator && !shown(e)) return { hidden: true };
      if (args.locator) {
        e.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
        e.focus();
      }
      if (TYPED_WHOLE.includes(e.type)) {
        Object.getOwnPropertyDescriptor(e.ownerDocument.defaultView.HTMLInputElement.prototype, "value").set.call(e, args.text);
        changed(e);
        return e.value ? { done: true } : { refused: true };
      }
      if (args.clear) {
        if (e.select) e.select();
        else e.ownerDocument.defaultView.getSelection().selectAllChildren(e);
        return { empty: !(e.value ?? e.textContent) };
      }
      if (args.locator) {
        try {
          if (e.setSelectionRange) e.setSelectionRange(e.value.length, e.value.length);
        } catch {
          // An email or number field keeps its own caret.
        }
        if (e.isContentEditable) {
          const selection = e.ownerDocument.defaultView.getSelection();
          selection.selectAllChildren(e);
          selection.collapseToEnd();
        }
      }
      return { empty: true };
    }
    case "select": {
      const named = one(args.locator);
      if (!named.e) return named;
      const { e } = named;
      if (tag(e) !== "select") return { unlisted: true };
      if (e.disabled) return { disabled: true };
      if (args.values.length > 1 && !e.multiple) return { single: true };
      const wanted = args.values.map((value) => [...e.options].find((o) => o.value === value) || [...e.options].find((o) => squeeze(o.text) === squeeze(value)));
      const lost = wanted.indexOf(undefined);
      if (lost >= 0) return { lost: args.values[lost], options: [...e.options].slice(0, 50).map((o) => squeeze(o.text)) };
      if (wanted.some((o) => o.disabled)) return { disabled: true };
      if (e.multiple) for (const o of e.options) o.selected = wanted.includes(o);
      else if (wanted.length) wanted[0].selected = true;
      else e.selectedIndex = -1;
      changed(e);
      return { selected: [...e.selectedOptions].map((o) => o.value) };
    }
    case "scroll": {
      const named = args.locator ? one(args.locator) : { e: document.scrollingElement || document.documentElement };
      if (!named.e) return named;
      const moves = (e) => {
        const root = e === e.ownerDocument.scrollingElement;
        const style = e.ownerDocument.defaultView.getComputedStyle(e);
        const free = (way) => root || ["auto", "scroll", "overlay"].includes(way);
        return (args.x && e.scrollWidth > e.clientWidth && free(style.overflowX)) || (args.y && e.scrollHeight > e.clientHeight && free(style.overflowY));
      };
      let e = named.e;
      if (args.locator) while (!moves(e) && (e.parentElement || e.getRootNode().host)) e = e.parentElement || e.getRootNode().host;
      // A page that scrolls inside a pane of its own has nothing to scroll at its root.
      else if (!moves(e)) e = [...document.querySelectorAll("*")].filter((other) => shown(other) && moves(other)).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0] || e;
      const before = [e.scrollLeft, e.scrollTop];
      e.scrollBy({ left: args.x, top: args.y, behavior: "instant" });
      return { moved: before[0] !== e.scrollLeft || before[1] !== e.scrollTop };
    }
    case "quiet":
      // The browser's own menu would hold the app until the user closed it; the page's handlers have run by then.
      addEventListener("contextmenu", (event) => event.preventDefault(), { once: true });
      return null;
    case "file": {
      const named = one(args.locator);
      return named.e && tag(named.e) === "input" && named.e.type === "file" ? named.e : null;
    }
  }
  return null;
}
