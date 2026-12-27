// The element under the pointer, highlighted as DevTools does, until one is clicked. Runs in the app's own world, whose
// listeners join the window before the page's; `__adePick(colors)` turns it on, `__adePick(null)` off.
(() => {
  if (globalThis.__adePick) return;
  let colors = null;
  let host = null;
  let parts = null;
  let under = null;
  let frame = 0;
  const color = ({ r, g, b, a }) => `rgba(${r},${g},${b},${a})`;
  const side = (styles, name) =>
    ["top", "right", "bottom", "left"].map((edge) => parseFloat(styles.getPropertyValue(name.replace("*", edge))) || 0);
  const draw = () => {
    if (!colors) return;
    frame = requestAnimationFrame(draw);
    if (!under?.isConnected) {
      host.style.visibility = "hidden";
      return;
    }
    const box = under.getBoundingClientRect();
    const styles = getComputedStyle(under);
    const margin = side(styles, "margin-*");
    const border = side(styles, "border-*-width");
    const padding = side(styles, "padding-*");
    host.style.visibility = "visible";
    const place = (part, around, by, tint) =>
      Object.assign(part.style, {
        left: `${box.left - around[3]}px`,
        top: `${box.top - around[0]}px`,
        width: `${Math.max(0, box.width + around[1] + around[3])}px`,
        height: `${Math.max(0, box.height + around[0] + around[2])}px`,
        borderStyle: "solid",
        borderColor: tint,
        borderWidth: by.map((edge) => `${Math.max(0, edge)}px`).join(" "),
      });
    place(parts.margin, margin.map((edge) => Math.max(0, edge)), margin, color(colors.marginColor));
    place(parts.border, [0, 0, 0, 0], border, color(colors.borderColor));
    const inner = border.map((edge) => -edge);
    place(parts.padding, inner, padding, color(colors.paddingColor));
    parts.padding.firstChild.style.background = color(colors.contentColor);
    const name = under.tagName.toLowerCase();
    const id = under.id ? `#${under.id}` : "";
    const classes = [...under.classList].map((one) => `.${one}`).join("");
    parts.name.textContent = name;
    parts.rest.textContent = `${id}${classes}`.slice(0, 120);
    parts.size.textContent = `${+box.width.toFixed(2)} × ${+box.height.toFixed(2)}`;
    const label = parts.label.getBoundingClientRect();
    const below = box.bottom + 8;
    const top = below + label.height <= innerHeight ? below : box.top - 8 - label.height >= 0 ? box.top - 8 - label.height : 8;
    Object.assign(parts.label.style, {
      top: `${top}px`,
      left: `${Math.min(Math.max(8, box.left), Math.max(8, innerWidth - label.width - 8))}px`,
    });
  };
  const show = () => {
    host = document.createElement("div");
    host.setAttribute("popover", "manual");
    Object.assign(host.style, {
      all: "initial",
      position: "fixed",
      inset: "0",
      width: "100vw",
      height: "100vh",
      pointerEvents: "none",
      background: "transparent",
      visibility: "hidden",
      zIndex: "2147483647",
    });
    const shadow = host.attachShadow({ mode: "closed" });
    const make = (parent, css) => {
      const part = document.createElement("div");
      part.style.cssText = css;
      parent.append(part);
      return part;
    };
    const quad = "position:fixed;box-sizing:border-box;";
    parts = { margin: make(shadow, quad), border: make(shadow, quad), padding: make(shadow, quad) };
    make(parts.padding, "width:100%;height:100%");
    parts.label = make(
      shadow,
      "position:fixed;display:flex;gap:12px;max-width:calc(100vw - 16px);padding:6px 8px;border-radius:3px;background:#fff;color:#202124;font:12px/16px system-ui,sans-serif;box-shadow:0 0 0 1px rgba(0,0,0,.1),0 2px 8px rgba(0,0,0,.25);white-space:nowrap;overflow:hidden",
    );
    const said = make(parts.label, "overflow:hidden;text-overflow:ellipsis;font-weight:600");
    parts.name = document.createElement("span");
    parts.name.style.color = "#881280";
    parts.rest = document.createElement("span");
    parts.rest.style.color = "#1a1aa6";
    said.append(parts.name, parts.rest);
    parts.size = make(parts.label, "color:#5f6368;flex:none");
    (document.documentElement ?? document).append(host);
    try {
      host.showPopover();
    } catch {
      // Without a top layer it still lies over all but the page's own top layer.
    }
    frame = requestAnimationFrame(draw);
  };
  const hide = () => {
    cancelAnimationFrame(frame);
    host?.remove();
    host = parts = under = null;
  };
  const at = (event) => {
    let found = event.composedPath?.()[0] ?? event.target;
    while (found && found.nodeType !== 1) found = found.parentNode;
    return found && found !== host ? found : null;
  };
  const taken = (event) => {
    if (!colors) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.type === "pointermove" || event.type === "pointerdown") under = at(event);
    if (event.type !== "click" || event.button !== 0) return;
    const picked = at(event);
    if (!picked) return;
    globalThis.__adePick(null);
    const kept = (globalThis.__adeKept ??= { next: 1, all: new Map() });
    const number = kept.next++;
    kept.all.set(number, { value: picked, group: "ade-pick" });
    globalThis.__adeTell?.(JSON.stringify({ picked: number }));
  };
  for (const type of ["pointermove", "pointerdown", "pointerup", "mousedown", "mouseup", "mousemove", "click", "auxclick", "dblclick", "contextmenu"]) {
    addEventListener(type, taken, { capture: true, passive: false });
  }
  globalThis.__adePick = (next) => {
    if (colors) hide();
    colors = next;
    if (colors) show();
  };
})();
