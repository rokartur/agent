// The bots' pages. A bot and a group conversation take the place of the conversation, beside the panel; the lists and
// the forms open in a modal.
import { Button } from "@rokartur/ui/button";
import { useEffect, useRef } from "react";
import { useNow } from "./automations-tasks";
import { BotPage } from "./bots-bot";
import { CalendarPage } from "./bots-calendar";
import { BotForm } from "./bots-form";
import { ImportPage } from "./bots-import";
import { InboxPage, WorkPage } from "./bots-inbox";
import { useBots } from "./bots-ipc";
import type { BotPlace } from "./bots-model";
import { useActs, type PageProps } from "./bots-parts";
import { RoomPage } from "./bots-room";
import { Icon } from "./icon";
import { Tip } from "./tooltip";
import "./bots.css";
import { useTranslation } from "./internationalization";

export function BotsPages({
  place,
  go,
  close,
  openSession,
}: {
  place: BotPlace;
  go: (place: BotPlace) => void;
  close: () => void;
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const bots = useBots();
  const now = useNow();
  const pages = useRef<HTMLDivElement>(null);
  const key = keyOf(place);
  const ready = !!bots.data;
  useEffect(() => {
    if (!pages.current?.contains(document.activeElement)) pages.current?.focus({ preventScroll: true });
  }, [key, ready]);
  if (!bots.data)
    return (
      <div className="bots-pages">
        {bots.isError ? (
          <p role="alert" className="p-6">
            The bots could not be read. {String(bots.error)}{" "}
            <Button size="sm" variant="secondary" onClick={() => void bots.refetch()}>
              {t("Try again")}
            </Button>
          </p>
        ) : (
          <p role="status" className="p-6">
            Reading the bots…
          </p>
        )}
      </div>
    );
  return (
    <div
      ref={pages}
      tabIndex={-1}
      className="bots-pages"
      onKeyDown={(event) => {
        // A field, a menu or a dialog in the page takes its own Escape first.
        if (event.key !== "Escape" || event.defaultPrevented) return;
        if (
          (event.target as HTMLElement).closest("input, textarea, select, [role=dialog], [role=menu], [role=listbox]")
        )
          return;
        close();
      }}
    >
      <div className="bots-close">
        <Tip label={t("Close")} keys="escape">
          <button
            aria-label={t("Close")}
            onClick={close}
            className="rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground"
          >
            <Icon name="close" />
          </button>
        </Tip>
      </div>
      <Page key={key} place={place} view={bots.data} now={now} go={go} close={close} openSession={openSession} />
    </div>
  );
}

/** A page keeps its state while its tab changes, and starts over for another bot, room or import. */
const keyOf = (place: BotPlace) =>
  `${place.page}:${"id" in place ? place.id : ""}:${"project" in place ? place.project : ""}`;

function Page({ place, ...rest }: Omit<PageProps, "acts"> & { place: BotPlace }) {
  const props: PageProps = { ...rest, acts: useActs() };
  switch (place.page) {
    case "inbox":
      return <InboxPage {...props} />;
    case "work":
      return <WorkPage {...props} />;
    case "calendar":
      return <CalendarPage {...props} />;
    case "bot":
      return <BotPage {...props} id={place.id} tab={place.tab ?? "chats"} />;
    case "edit":
      return <BotForm {...props} id={place.id} project={place.project} />;
    case "room":
      return <RoomPage {...props} id={place.id} />;
    case "import":
      return <ImportPage {...props} id={place.id} />;
  }
}
