// Broadcast mode: while it is on, emails, IP addresses, API keys and amounts of money on screen are painted over, so
// the window can be shared or recorded. Only the paint changes: the text in the page, what is sent and what is copied
// stay as they are. Detection is by pattern, so some details may still be visible.
// Adapted from T3 Code, apps/web/src/hooks/useBroadcastMode.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import broadcastCss from "./broadcast.css?inline";
import { devicePreferences, type DevicePreferencesStore } from "./settings-store";

const textBlock = "p, .line, [data-line], li, td, th, h1, h2, h3, h4, h5, h6, blockquote";

/** `instanceof Element` for an element of any window: a detached tab's markup is made by its own window. */
function isElement(target: EventTarget | null): target is Element {
  return target !== null && "nodeType" in target && target.nodeType === 1;
}

function inlineText(root: Node) {
  const block = isElement(root) && root.matches(textBlock);
  const parts: Array<{ node: Node; start: number; end: number }> = [];
  let text = "";
  function collect(node: Node) {
    if (node.nodeType === 3) {
      const start = text.length;
      text += node.nodeValue;
      parts.push({ node, start, end: text.length });
    } else if (node !== root && isElement(node) && (!block || node.matches(textBlock))) {
      // Outside rich text, join only adjacent text siblings. Nested blocks own their ranges.
      text += "\n";
    } else {
      for (let child = node.firstChild; child; child = child.nextSibling) collect(child);
    }
  }
  collect(root);
  return { text, parts };
}

const sensitive = new RegExp(
  [
    /[\w.+%-]{1,64}@[\w.-]+\.[a-z]{2,}/,
    /\b(?:\d{1,3}\.){3}\d{1,3}\b/,
    /(?:[\da-f]{0,4}:){3,7}[\da-f]{0,4}|[\da-f]{0,4}::[\da-f]{1,4}\b/,
    /\b(?:sk[-_]|gh[pousr]_|github_pat_|glpat-|xox[baprs]-|AIza|AKIA|npm_|hf_)[\w-]{8,}/,
    // A JSON Web Token: base64 of `{"`, with nothing around it to say what it is.
    /\beyJ[\w-]{8,}[\w.-]*/,
    /\b(?:bearer\s+|[\w-]{0,64}(?:api[_-]?key|token|password|secret)\b["']?\s*[:=]\s*["']?)[\w.+/%=~-]{6,}/,
    /(?:US\$|[$€£])\s?\d[\d,.\u00a0\u202f]*|\b\d[\d,.\u00a0\u202f]{0,32}\s?(?:US\$|\$US\b|[$€£]|USD\b)/,
  ]
    .map((pattern) => pattern.source)
    .join("|"),
  "gi",
);

/** The spans of `text` Broadcast mode hides, as `[start, end)` offsets in order. */
export function findSensitive(text: string): Array<[start: number, end: number]> {
  return Array.from(text.matchAll(sensitive), (match): [number, number] => [
    match.index,
    match.index + match[0].length,
  ]);
}

/** Paints over the sensitive text of `doc` and keeps doing so as the page changes. Returns how to stop. */
export function maskBroadcastText(doc: Document): (() => void) | undefined {
  const view = doc.defaultView;
  if (!view) return undefined;
  const { ShadowRoot, StaticRange } = view;
  const registry = view.CSS?.highlights;
  const mask = registry && new view.Highlight();
  if (mask) {
    mask.priority = 2147483647;
    registry.set("broadcast", mask);
  }
  const sheet = new view.CSSStyleSheet();
  sheet.replaceSync(broadcastCss);
  const observers = new Map<Document | ShadowRoot, MutationObserver>();
  type MaskedRange = { range: StaticRange; owner: Element | null };
  const ranges = new Map<Node, MaskedRange[]>();

  // Rich text and syntax highlighting can split a single credential across inline spans.
  const dirty = new Set<Node>();
  function queue(container: Node | null) {
    if (!container) return;
    const block = isElement(container) && container.closest(textBlock);
    dirty.add(block || container);
  }

  function clearRanges(root: Node) {
    for (const { range, owner } of ranges.get(root) ?? []) {
      mask?.delete(range);
      owner?.removeAttribute("data-broadcast-highlight");
    }
    ranges.delete(root);
  }

  function flush() {
    for (const root of dirty) clearRanges(root);
    for (const root of dirty) {
      if (!root.isConnected) continue;
      const { text, parts } = inlineText(root);
      if (!mask) {
        if (isElement(root) && !root.matches("input, textarea")) {
          root.toggleAttribute("data-broadcast-mask", text.search(sensitive) >= 0);
        }
        continue;
      }
      const painted: MaskedRange[] = [];
      let index = 0;
      for (const match of text.matchAll(sensitive)) {
        const end = match.index + match[0].length;
        while (index < parts.length) {
          const part = parts[index]!;
          if (part.start >= end) break;
          if (part.end > match.index && part.end > part.start) {
            const range = new StaticRange({
              startContainer: part.node,
              startOffset: Math.max(0, match.index - part.start),
              endContainer: part.node,
              endOffset: Math.min(part.end, end) - part.start,
            });
            mask.add(range);
            const owner = part.node.parentElement ?? (root instanceof ShadowRoot ? root.host : null);
            owner?.toggleAttribute("data-broadcast-highlight", true);
            painted.push({ range, owner });
          }
          if (part.end >= end) break;
          index++;
        }
      }
      if (painted.length) ranges.set(root, painted);
    }
    dirty.clear();
  }

  function scanField(node: Node) {
    if (
      isElement(node) &&
      (node.localName === "input" || node.localName === "textarea") &&
      "value" in node &&
      typeof node.value === "string"
    ) {
      node.toggleAttribute("data-broadcast-mask", node.value.search(sensitive) >= 0);
    }
  }
  function visit(root: Node) {
    const walker = doc.createTreeWalker(root, 5 /* NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT */);
    let node: Node | null = root;
    while (node) {
      if (node.nodeType === 3) queue(node.parentNode);
      else if (isElement(node)) {
        if (ranges.has(node)) dirty.add(node);
        scanField(node);
        const shadow = node.shadowRoot;
        if (shadow && node.isConnected && !observers.has(shadow)) observe(shadow);
        if (shadow && !node.isConnected && observers.has(shadow)) {
          disconnect(shadow);
          visit(shadow);
        }
      }
      node = walker.nextNode();
    }
  }
  function input(event: Event) {
    if (isElement(event.target)) scanField(event.target);
  }

  function onChanges(changes: MutationRecord[]) {
    for (const change of changes) {
      if (change.type === "characterData") queue(change.target.parentNode);
      else if (change.type === "attributes") scanField(change.target);
      else {
        queue(change.target);
        change.removedNodes.forEach(visit);
        change.addedNodes.forEach(visit);
        scanField(change.target);
      }
    }
    flush();
  }

  function observe(root: Document | ShadowRoot) {
    const observer = new view!.MutationObserver(onChanges);
    observers.set(root, observer);
    root.adoptedStyleSheets.push(sheet);
    const container = root === doc ? doc.body : root;
    visit(container);
    observer.observe(container, {
      subtree: true,
      childList: true,
      characterData: true,
      attributeFilter: ["value", "type"],
    });
    root.addEventListener("input", input, true);
    // React blur handlers may restore an uncontrolled input's value without an input event.
    root.addEventListener("focusout", input);
  }

  function disconnect(root: Document | ShadowRoot) {
    observers.get(root)?.disconnect();
    observers.delete(root);
    root.adoptedStyleSheets = root.adoptedStyleSheets.filter((value) => value !== sheet);
    root.removeEventListener("input", input, true);
    root.removeEventListener("focusout", input);
    for (const field of root.querySelectorAll("[data-broadcast-mask]")) field.removeAttribute("data-broadcast-mask");
  }

  observe(doc);
  flush();
  return () => {
    for (const root of observers.keys()) disconnect(root);
    for (const root of ranges.keys()) clearRanges(root);
    registry?.delete("broadcast");
  };
}

const installed = new WeakMap<Document, () => void>();

/**
 * Keeps `doc` masked while this device has Broadcast mode on, and unmasked while it is off. Calling it again for the
 * same document changes nothing, so every window's entry point may call it. Returns how to stop following.
 */
export function installBroadcastMode(
  doc: Document | undefined = typeof document === "undefined" ? undefined : document,
  preferences: DevicePreferencesStore = devicePreferences,
): () => void {
  if (!doc) return () => undefined;
  const known = installed.get(doc);
  if (known) return known;
  let stop: (() => void) | undefined;
  const apply = () => {
    const on = preferences.get().broadcastMode;
    if (on && !stop) stop = maskBroadcastText(doc);
    if (!on && stop) {
      stop();
      stop = undefined;
    }
    doc.documentElement.toggleAttribute("data-broadcast-mode", on);
  };
  const start = () => {
    apply();
    return preferences.subscribe(apply);
  };
  let unsubscribe: (() => void) | undefined;
  // The body holds the text to scan: wait for it when the script runs in the head.
  if (doc.body) unsubscribe = start();
  else doc.addEventListener("DOMContentLoaded", () => (unsubscribe = start()), { once: true });
  const uninstall = () => {
    unsubscribe?.();
    stop?.();
    stop = undefined;
    doc.documentElement.removeAttribute("data-broadcast-mode");
    installed.delete(doc);
  };
  installed.set(doc, uninstall);
  return uninstall;
}
