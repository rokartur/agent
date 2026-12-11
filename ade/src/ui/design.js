// Design mode: outlines the element under the pointer; a click on it posts its selector, HTML, computed styles and
// box to the window as {"design": {...}} and ends design mode; `window.__adeDesign.stop()` ends it without a pick.
(() => {
  if (window.__adeDesign) {
    window.__adeDesign.start();
    return;
  }
  const PROPERTIES = [
    "display", "position", "top", "right", "bottom", "left", "width", "height", "margin", "padding", "border",
    "border-radius", "box-sizing", "color", "background-color", "background-image", "font-family", "font-size",
    "font-weight", "line-height", "letter-spacing", "text-align", "opacity", "z-index", "overflow", "flex-direction",
    "justify-content", "align-items", "gap", "grid-template-columns", "box-shadow", "transform",
  ];
  const outline = document.createElement("div");
  outline.style.cssText =
    "position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #3b82f6;background:rgba(59,130,246,.12);display:none";
  const selector = (element) => {
    const parts = [];
    while (element && element.nodeType === 1 && element !== document.documentElement) {
      if (element.id) {
        parts.unshift("#" + CSS.escape(element.id));
        break;
      }
      let part = element.tagName.toLowerCase();
      const same = Array.from(element.parentNode.children).filter((child) => child.tagName === element.tagName);
      if (same.length > 1) part += `:nth-of-type(${same.indexOf(element) + 1})`;
      parts.unshift(part);
      element = element.parentElement;
    }
    return parts.join(" > ");
  };
  const over = (event) => {
    const box = event.target.getBoundingClientRect();
    Object.assign(outline.style, { display: "block", left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
  };
  const click = (event) => {
    event.preventDefault();
    event.stopPropagation();
    const element = event.target;
    const box = element.getBoundingClientRect();
    const computed = getComputedStyle(element);
    const styles = {};
    for (const property of PROPERTIES) styles[property] = computed.getPropertyValue(property);
    stop();
    const design = {
      url: location.href,
      selector: selector(element),
      html: element.outerHTML.slice(0, 4000),
      styles,
      rect: { x: box.left, y: box.top, width: box.width, height: box.height },
    };
    window.ipc.postMessage(JSON.stringify({ design }));
  };
  const start = () => {
    document.documentElement.appendChild(outline);
    addEventListener("mouseover", over, true);
    addEventListener("click", click, true);
  };
  const stop = () => {
    outline.remove();
    removeEventListener("mouseover", over, true);
    removeEventListener("click", click, true);
  };
  window.__adeDesign = { start, stop };
  start();
})();
