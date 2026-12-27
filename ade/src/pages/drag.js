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
  /** One step of the drag at a point: `dragEnter`, `dragOver` or `drop`. */
  globalThis.__adeDragged = (kind, x, y, data) => {
    const transfer = new DataTransfer();
    for (const { mimeType, data: text } of data?.items ?? []) transfer.setData(mimeType, text);
    let target = document.elementFromPoint(x, y);
    while (target?.shadowRoot?.elementFromPoint(x, y)) {
      const inner = target.shadowRoot.elementFromPoint(x, y);
      if (inner === target) break;
      target = inner;
    }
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
