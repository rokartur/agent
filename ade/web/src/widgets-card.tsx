// The card of a Home Screen widget an agent set (MOB-07, MOB-08), where its call sits in the conversation, as T3's
// home-widget row; `widgets-call.ts` reads the widget from the call. The computer's own window only says where the
// widget goes; a paired device's page puts its card here instead (`WidgetCardOnDevice`): the widget as it is now,
// with a way to add it to Home.

import { createContext, useContext, type ComponentType } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { WidgetCall } from "./widgets-call";

/** What a paired device's page draws in place of the computer's card. */
export const WidgetCardOnDevice = createContext<ComponentType<{ id: string }> | null>(null);

export function WidgetCallCard({ widget }: { widget: WidgetCall }) {
  const t = useTranslation();
  const Device = useContext(WidgetCardOnDevice);
  if (Device) return <Device id={widget.id} />;
  return (
    <section
      aria-label={t("Home Screen widget")}
      className="my-2 flex items-center gap-3 rounded-control border border-border px-3 py-2 text-sm"
    >
      <Icon name="layout-dashboard" className="shrink-0 text-secondary" />
      <div className="min-w-0">
        <p className="truncate font-medium">
          {widget.title ? `${t("Home Screen widget")}: ${widget.title}` : t("Home Screen widget")}
        </p>
        <p className="text-xs text-secondary">
          {t("A paired phone or tablet adds it to Home: open this thread there, or Settings → Widgets.")}
        </p>
      </div>
    </section>
  );
}
