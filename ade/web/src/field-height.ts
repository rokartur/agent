import { useLayoutEffect, type RefObject } from "react";

// Safari before 26.2, so macOS 15 and older, has no `field-sizing`.
const sizesItself = typeof CSS === "undefined" || CSS.supports("field-sizing", "content");

/** Gives a field with `field-sizing-content` the height of its text where the web view cannot. */
export function useFieldHeight(ref: RefObject<HTMLTextAreaElement | null>, text: string) {
  useLayoutEffect(() => {
    const field = ref.current;
    if (sizesItself || !field) return;
    let width = -1;
    const fit = () => {
      if (field.clientWidth === width) return;
      width = field.clientWidth;
      field.style.height = "auto";
      const borders = field.offsetHeight - field.clientHeight;
      field.style.height = width ? `${field.scrollHeight + borders}px` : "";
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(field);
    return () => observer.disconnect();
  }, [ref, text]);
}
