/** Runs in the page: a line for each element that shows, with its box, type, colors, corners and shadow. */
export function boxes() {
  const rows: string[] = [];
  const walk = (element: Element, depth: number) => {
    const style = getComputedStyle(element);
    const box = element.getBoundingClientRect();
    if (style.display === "none" || style.visibility === "hidden") return;
    const own = [...element.childNodes]
      .filter((node) => node.nodeType === Node.TEXT_NODE)
      .map((node) => node.nodeValue!.trim())
      .join(" ")
      .trim();
    const name = element.getAttribute("data-testid") ?? element.getAttribute("data-slot") ?? element.getAttribute("aria-label");
    const say = (label: string, value: string, none: string[]) => (none.includes(value) ? "" : ` ${label}=${value}`);
    if (box.width || box.height)
      rows.push(
        `${" ".repeat(depth)}${element.tagName.toLowerCase()}${name ? `[${name}]` : ""} ${[box.x, box.y, box.width, box.height].map((n) => +n.toFixed(2)).join(" ")}` +
          (own
            ? ` "${own.slice(0, 60)}" font=${style.fontWeight} ${style.fontSize}/${style.lineHeight} ${style.fontFamily.split(",")[0]} ls=${style.letterSpacing} color=${style.color}`
            : "") +
          say("bg", style.backgroundColor, ["rgba(0, 0, 0, 0)"]) +
          say("border", style.borderWidth === "0px" ? "0px" : `${style.borderWidth} ${style.borderColor}`, ["0px"]) +
          say("radius", style.borderRadius, ["0px"]) +
          say("shadow", style.boxShadow, ["none"]) +
          say("opacity", style.opacity, ["1"]),
      );
    for (const child of element.children) walk(child, depth + 1);
  };
  walk(document.body, 0);
  return rows.join("\n");
}
