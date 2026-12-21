// The bots' pages, beside their panel. They take the place of the conversation, so the panel stays in sight.
import { Button } from "@rokartur/ui/button";
import { useNow } from "./automations-tasks";
import { BotPage } from "./bots-bot";
import { CalendarPage } from "./bots-calendar";
import { ChannelsPage } from "./bots-channels";
import { BotForm } from "./bots-form";
import { ImportPage } from "./bots-import";
import { InboxPage, WorkPage } from "./bots-inbox";
import { useBots } from "./bots-ipc";
import type { BotPlace } from "./bots-model";
import { useActs, type PageProps } from "./bots-parts";
import { RoomPage } from "./bots-room";
import { IconButton } from "./icon";
import "./bots.css";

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
  const bots = useBots();
  const now = useNow();
  if (!bots.data)
    return (
      <div className="bots-pages">
        {bots.isError ? (
          <p role="alert" className="p-6">
            The bots could not be read. {String(bots.error)}{" "}
            <Button size="sm" variant="secondary" onClick={() => void bots.refetch()}>
              Try again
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
        <IconButton label="Close" icon="close" onClick={close} />
      </div>
      <Page key={keyOf(place)} place={place} view={bots.data} now={now} go={go} openSession={openSession} />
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
    case "channels":
      return <ChannelsPage {...props} />;
  }
}
