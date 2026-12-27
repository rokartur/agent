// A drag the host carries out itself: the page starts it, this world keeps the system from taking the pointer and hands
// over what is dragged. `__adeDrag(true)` turns it on.
(() => {
  if (globalThis.__adeDrag) return;
  let on = false;
  const drag = { source: null, over: null };
  addEventListener("dragstart", (event) => {
    if (!on || !event.isTrusted) return;
    const begun = event.dataTransfer;
    drag.source = event.target;
    drag.over = null;
    const items = [...(begun?.types ?? [])]
      .filter((type) => type !== "Files")
      .map((type) => ({ mimeType: type, data: begun.getData(type) }));
    const stopped = event.defaultPrevented;
    event.preventDefault();
    if (!stopped) globalThis.__adeTell?.(JSON.stringify({ drag: { items, files: [], dragOperationsMask: 1 } }));
  });
  globalThis.__adeDrag = (next) => {
    on = next;
  };
  /** The deepest element at a point, inside open shadow trees too. */
  const under = (x, y) => {
    let target = document.elementFromPoint(x, y);
    while (target?.shadowRoot?.elementFromPoint(x, y)) {
      const inner = target.shadowRoot.elementFromPoint(x, y);
      if (inner === target) break;
      target = inner;
    }
    return target;
  };
  let hovered = null;
  /** The pointer at a point, for a page whose engine leaves the pointer alone while its window is not in front. */
  globalThis.__adeHover = (x, y) => {
    const target = under(x, y);
    const before = hovered?.isConnected ? hovered : null;
    const tell = (type, on, related, bubbles) => {
      const Kind = type.startsWith("pointer") ? PointerEvent : MouseEvent;
      const init = { bubbles, cancelable: bubbles, composed: true, view: window, clientX: x, clientY: y, relatedTarget: related };
      on.dispatchEvent(new Kind(type, Kind === PointerEvent ? { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true } : init));
    };
    const path = (from) => {
      const all = [];
      for (let node = from; node; node = node.parentNode ?? node.host) if (node instanceof Element) all.push(node);
      return all;
    };
    if (target !== before) {
      const [left, entered] = [path(before), path(target)];
      if (before) for (const type of ["pointerout", "mouseout"]) tell(type, before, target, true);
      for (const node of left) if (!entered.includes(node)) for (const type of ["pointerleave", "mouseleave"]) tell(type, node, target, false);
      if (target) for (const type of ["pointerover", "mouseover"]) tell(type, target, before, true);
      for (const node of entered.reverse()) if (!left.includes(node)) for (const type of ["pointerenter", "mouseenter"]) tell(type, node, before, false);
      hovered = target;
    }
    if (target) for (const type of ["pointermove", "mousemove"]) tell(type, target, null, true);
  };
  /** One step of the drag at a point: `dragEnter`, `dragOver` or `drop`. */
  globalThis.__adeDragged = (kind, x, y, data) => {
    const transfer = new DataTransfer();
    for (const { mimeType, data: text } of data?.items ?? []) transfer.setData(mimeType, text);
    const target = under(x, y);
    const tell = (type, on) =>
      on?.dispatchEvent(
        new DragEvent(type, { bubbles: true, cancelable: type !== "dragleave" && type !== "dragend", composed: true, clientX: x, clientY: y, dataTransfer: transfer }),
      );
    if (kind === "dragEnter") {
      if (drag.over && drag.over !== target) tell("dragleave", drag.over);
      drag.over = target;
      tell("dragenter", target);
    } else if (kind === "dragOver") {
      drag.takes = tell("dragover", target) === false;
    } else if (kind === "drop") {
      if (drag.takes) tell("drop", target);
      else tell("dragleave", target);
      tell("dragend", drag.source);
      Object.assign(drag, { source: null, over: null, takes: false });
    }
  };
})();
