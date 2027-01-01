import { Button } from "@rokartur/ui/button";
import { Popover, PopoverTrigger, PopoverContent } from "@rokartur/ui/popover";
import { cn } from "cn";
import { useRef } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { items, moveItem, type Item, useDetailsItems } from "./thread-details-prefs";

export function DetailsItems({ settings = false }: { settings?: boolean }) {
  const t = useTranslation();
  const prefs = useDetailsItems();
  const dragging = useRef<Item | null>(null);
  const move = (id: Item, to: number) => {
    const from = prefs.order.indexOf(id);
    if (from === to || from < 0 || to < 0 || to >= prefs.order.length) return;
    prefs.reorder(moveItem(prefs.order, id, prefs.order[to]!));
  };
  return (
    <Popover>
      <PopoverTrigger
        aria-label={t("Customize thread details")}
        title={t("Customize")}
        disabled={!prefs.ready}
        className={cn("thread-action shrink-0 text-secondary", !settings && "w-8 justify-center px-0!")}
      >
        {settings ? t("Customize") : <Icon name="settings-2" className="size-4" />}
      </PopoverTrigger>
      <PopoverContent
        align="end"
        className="flex w-80 max-w-[90vw] flex-col gap-2 p-2 text-sm"
        onKeyDown={(event) => event.stopPropagation()}
      >
        <h3 className="px-1 font-medium">{t("Customize thread details")}</h3>
        <ol aria-label={t("Thread details items")} className="max-h-[min(60vh,32rem)] overflow-y-auto">
          {prefs.order.map((id, index) => (
            <li
              key={id}
              data-details-option={id}
              draggable
              className="flex cursor-grab items-center gap-1 rounded-md px-1 hover:bg-hover"
              onDragStart={(event) => {
                dragging.current = id;
                event.dataTransfer.effectAllowed = "move";
                event.dataTransfer.setData("text/plain", items[id]);
              }}
              onDragOver={(event) => {
                if (dragging.current) event.preventDefault();
              }}
              onDragEnd={() => {
                dragging.current = null;
              }}
              onDrop={(event) => {
                event.preventDefault();
                if (dragging.current) move(dragging.current, index);
                dragging.current = null;
              }}
            >
              <label className="flex min-h-8 flex-1 items-center gap-2">
                <input type="checkbox" checked={prefs.visible(id)} onChange={() => prefs.toggle(id)} />
                {t(items[id])}
              </label>
              {([-1, 1] as const).map((offset) => (
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  key={offset}
                  disabled={!prefs.order[index + offset]}
                  aria-label={`Move ${t(items[id])} ${offset < 0 ? "up" : "down"}`}
                  onClick={() => move(id, index + offset)}
                >
                  <Icon name={offset < 0 ? "chevron-up" : "chevron-down"} className="size-3.5" />
                </Button>
              ))}
            </li>
          ))}
        </ol>
        <Button type="button" variant="ghost" size="sm" className="self-start" onClick={prefs.reset}>
          Reset to defaults
        </Button>
      </PopoverContent>
    </Popover>
  );
}
