// The design system's hover card, which gives way to a menu.
import { HoverCardContent as Content, useHoverCard } from "@rokartur/ui/hover-card";
import { useLayoutEffect, type ComponentProps } from "react";

export { HoverCardRoot, HoverCardTrigger } from "@rokartur/ui/hover-card";

/**
 * The card opens after the pointer rested on its trigger for a while. A right-click in that time opens the trigger's
 * menu at the pointer, and the card would then cover the menu's items.
 */
export function HoverCardContent(props: ComponentProps<typeof Content>) {
  const { state, actions } = useHoverCard();
  const covering = state.open && !!document.querySelector('[role="menu"]');
  useLayoutEffect(() => {
    if (covering) actions.hide();
  });
  return covering ? null : <Content {...props} />;
}
