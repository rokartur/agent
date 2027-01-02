import { useLayoutEffect, type RefObject } from "react";

/** Tells the composer's rules in index.css the size of the chat. Were the chat a size container, WebKit would style the
 * whole transcript anew at each change of that size: 100 ms a frame in a long thread. */
export function useChatSize(composer: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const element = composer.current!;
    const chat = element.closest(".chat-body");
    if (!chat) return;
    const tell = () => {
      const { clientWidth: width, clientHeight: height } = chat;
      if (!width) return;
      element.style.setProperty("--chat-width", `${width}px`);
      element.style.setProperty("--chat-height", `${height}px`);
      element.toggleAttribute("data-narrow-chat", width < 460);
      element.toggleAttribute("data-short-chat", height < 350);
    };
    tell();
    const observer = new ResizeObserver(tell);
    observer.observe(chat);
    return () => observer.disconnect();
  }, [composer]);
}
