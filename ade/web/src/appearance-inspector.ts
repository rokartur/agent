// The live inspector of the theme editor (T3-145): point at a part of the interface and learn which theme tokens
// paint it. The tokens are compared by what the browser computes for them, so a color-mix() token and the
// element that uses it agree on the string.
import { KIT_TOKENS } from "./appearance-themes";

export type Picked = {
  /** `tag[data-slot=x]` of what was clicked. */
  element: string;
  /** The tokens whose computed color is the element's text, background or border color. */
  tokens: { token: string; part: "text" | "background" | "border" }[];
};

const transparent = (color: string) =>
  color === "transparent" || /^rgba?\([^)]*[,/]\s*0\)$/.test(color) || /\/\s*0(?:\.0+)?\)$/.test(color);

/** The computed color each token resolves to, found by painting a probe with it. */
function tokenColors(doc: Document): Map<string, string> {
  const probe = doc.createElement("span");
  probe.style.cssText = "position:absolute;visibility:hidden;pointer-events:none";
  doc.body.appendChild(probe);
  const colors = new Map<string, string>();
  for (const [token, variable] of KIT_TOKENS) {
    probe.style.color = "";
    probe.style.color = `var(${variable})`;
    const value = getComputedStyle(probe).color;
    if (value) colors.set(token, value);
  }
  probe.remove();
  return colors;
}

const describe = (element: Element) => {
  const slot = element.getAttribute("data-slot");
  return `${element.localName}${slot ? `[data-slot=${slot}]` : ""}`;
};

/** Which tokens paint `target`: its own text and border, and the first background behind it. */
export function inspect(target: Element, doc: Document = document): Picked {
  const colors = tokenColors(doc);
  const found: Picked["tokens"] = [];
  const match = (color: string, part: Picked["tokens"][number]["part"]) => {
    if (!color || transparent(color)) return;
    for (const [token, value] of colors)
      if (value === color && !found.some((item) => item.token === token && item.part === part))
        found.push({ token, part });
  };
  const own = getComputedStyle(target);
  match(own.color, "text");
  if (parseFloat(own.borderTopWidth) > 0) match(own.borderTopColor, "border");
  for (let node: Element | null = target; node; node = node.parentElement) {
    const { color, backgroundColor } = getComputedStyle(node);
    // An icon is a mask over `currentColor`: the surface is behind it.
    if (!transparent(backgroundColor) && backgroundColor !== color) {
      match(backgroundColor, "background");
      break;
    }
  }
  return { element: describe(target), tokens: found };
}
