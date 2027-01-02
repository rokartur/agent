// A group conversation. The bots named with @ answer, each in a session of its own, and their results come back here.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { RowLight } from "@rokartur/ui/row-light";
import { Textarea } from "@rokartur/ui/textarea";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { folderName, relativeTime } from "./automations-model";
import { useArrivals } from "./bots-arrivals";
import { Figure } from "./bots-figure";
import { saveRoomFile, type Bot, type Room } from "./bots-ipc";
import { JOB_LABEL, jobTone, mentionAt } from "./bots-model";
import { BotName, Empty, Notices, PageHead, Text, type PageProps } from "./bots-parts";
import { useTranslation } from "./internationalization";
import { checkAttachments } from "./media";

export function RoomPage(props: PageProps & { id: string }) {
  const room = props.view.rooms.find((one) => one.id === props.id);
  const [editing, setEditing] = useState(false);
  const t = useTranslation();
  if (!props.id || editing) return <RoomForm {...props} room={room} onDone={() => setEditing(false)} />;
  if (!room)
    return (
      <section aria-label={t("Group conversation")} className="bots-page">
        <Empty title={t("This conversation no longer exists.")} />
      </section>
    );
  return <Conversation {...props} room={room} onEdit={() => setEditing(true)} />;
}

function RoomForm({ view, room, go, close, acts, onDone }: PageProps & { room: Room | undefined; onDone: () => void }) {
  const t = useTranslation();
  const [name, setName] = useState(room?.name ?? "");
  const [members, setMembers] = useState(room?.members ?? []);
  const bots = view.bots.filter((bot) => bot.state !== "archived" || members.includes(bot.id));
  const title = room ? t("Edit {name}", { name: room.name }) : t("New group conversation");
  return (
    <section aria-label={title} className="bots-page">
      <PageHead title={title} note={t("You name who should answer with @name.")} />
      <Notices acts={acts} />
      <form
        className="bots-scroll bots-form"
        onSubmit={(event) => {
          event.preventDefault();
          void acts.change({ type: "room", id: room?.id ?? "", name, members }).then((made) => {
            if (made === null) return;
            onDone();
            go({ page: "room", id: made });
          });
        }}
      >
        <fieldset>
          <Input label={t("Name")} value={name} maxLength={60} onChange={(event) => setName(event.target.value)} />
          <div role="group" aria-label={t("Bots")} className="bots-checks">
            {bots.map((bot) => (
              <Checkbox
                key={bot.id}
                label={bot.name}
                description={bot.role}
                checked={members.includes(bot.id)}
                onCheckedChange={(on) =>
                  setMembers(on === true ? [...members, bot.id] : members.filter((one) => one !== bot.id))
                }
              />
            ))}
          </div>
          {!bots.length && <p className="bots-quiet">{t("Make a bot first.")}</p>}
        </fieldset>
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={room ? onDone : close}>
            {t("Cancel")}
          </Button>
          <Button type="submit" disabled={!name.trim() || !members.length} loading={acts.busy === "room"}>
            {t("Save")}
          </Button>
        </div>
      </form>
    </section>
  );
}

function Conversation({
  room,
  view,
  now,
  go,
  openSession,
  acts,
  onEdit,
}: PageProps & { room: Room; onEdit: () => void }) {
  const t = useTranslation();
  const members = room.members.map((id) => view.bots.find((bot) => bot.id === id)).filter((bot): bot is Bot => !!bot);
  const names = new Map(view.bots.map((bot) => [bot.id, bot]));
  const jobs = view.jobs.filter((job) => job.room === room.id && !["done", "cancelled"].includes(job.state));
  const scroll = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    scroll.current?.scrollTo(0, scroll.current.scrollHeight);
  }, [room.id, room.messages.length]);
  const messages = useRef<HTMLOListElement>(null);
  const mine = new Set(room.messages.filter(({ author }) => !author).map(({ id }) => id));
  useArrivals(
    messages,
    room.messages.map(({ id }) => id),
    (id) => (mine.has(id) ? 8 : 4),
  );
  return (
    <section aria-label={room.name} className="bots-page">
      <PageHead title={room.name} note={members.map((bot) => bot.name).join(", ")}>
        <Button size="sm" variant="secondary" onClick={onEdit}>
          {t("Edit")}
        </Button>
      </PageHead>
      <Notices acts={acts} />
      <div ref={scroll} className="bots-scroll">
        {!room.messages.length && <Empty title={t("Write the first message and name a bot with @.")} />}
        <ol ref={messages} aria-label={t("Messages")} className="bots-messages">
          {room.messages.map((message) => (
            <li key={message.id} data-mine={!message.author || undefined}>
              <header>
                {message.author ? (
                  <BotName bot={names.get(message.author)} onOpen={() => go({ page: "bot", id: message.author })} />
                ) : (
                  <span>{t("You")}</span>
                )}
                <time className="bots-quiet">{relativeTime(message.at, now, t)}</time>
              </header>
              <Text text={message.text} />
              {message.attachments.map((path) => (
                <p key={path} className="bots-quiet" title={path}>
                  {folderName(path)}
                </p>
              ))}
            </li>
          ))}
        </ol>
        {jobs.map((job) => (
          <p key={job.id} className="bots-line-row">
            <BotName bot={names.get(job.bot)} />
            <Badge size="sm" tone={jobTone(job.state)}>
              {t(JOB_LABEL[job.state])}
            </Badge>
            <span className="flex-1" />
            {job.session && (
              <Button size="sm" variant="ghost" onClick={() => openSession(job.session)}>
                {t("Open thread")}
              </Button>
            )}
          </p>
        ))}
      </div>
      <Message room={room} members={members} acts={acts} locked={view.read_only} />
    </section>
  );
}

function Message({
  room,
  members,
  acts,
  locked,
}: {
  room: Room;
  members: Bot[];
  acts: PageProps["acts"];
  locked: boolean;
}) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const [cursor, setCursor] = useState(0);
  const [at, setAt] = useState(0);
  const [files, setFiles] = useState<File[]>([]);
  const [refused, setRefused] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const chooser = useRef<HTMLInputElement>(null);
  const list = useId();
  const mention = mentionAt(text, cursor);
  const found = mention
    ? members
        .filter((bot) => bot.name.toLowerCase().startsWith(mention.query.toLowerCase()) && bot.name !== mention.query)
        .slice(0, 8)
    : [];
  const pick = (bot: Bot) => {
    const next = `${text.slice(0, mention!.from)}@${bot.name} ${text.slice(cursor)}`;
    const end = mention!.from + bot.name.length + 2;
    setText(next);
    setCursor(end);
    requestAnimationFrame(() => {
      field.current?.focus();
      field.current?.setSelectionRange(end, end);
    });
  };
  const send = async () => {
    if (!text.trim() || acts.busy || locked) return;
    const attachments = files.length ? await acts.run(() => Promise.all(files.map(saveRoomFile)), "", "post") : [];
    if (!attachments) return;
    if ((await acts.change({ type: "post", room: room.id, text, attachments })) === null) return;
    // What was written and attached while it left stays.
    setText((now) => (now.startsWith(text) ? now.slice(text.length).trimStart() : now));
    setFiles((now) => now.filter((file) => !files.includes(file)));
  };
  return (
    <form
      className="bots-compose"
      onSubmit={(event) => {
        event.preventDefault();
        void send();
      }}
    >
      {found.length > 0 && (
        <ul id={list} role="listbox" aria-label={t("Bots")} className="bots-mentions panel">
          <RowLight />
          {found.map((bot, index) => (
            // oxlint-disable-next-line jsx-a11y/click-events-have-key-events -- the field's keys pick it
            <li
              key={bot.id}
              id={`${list}-${index}`}
              role="option"
              aria-selected={index === at % found.length}
              data-active={index === at % found.length || undefined}
              className="row"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => pick(bot)}
            >
              <Figure avatar={bot.avatar} size={14} /> {bot.name} <span className="bots-quiet">{bot.role}</span>
            </li>
          ))}
        </ul>
      )}
      <Textarea
        ref={field}
        hideLabel
        label={t("Message")}
        placeholder={locked ? t("Bots are read-only") : t("Message, @name to ask a bot")}
        rows={3}
        value={text}
        aria-controls={found.length ? list : undefined}
        aria-activedescendant={found.length ? `${list}-${at % found.length}` : undefined}
        onChange={(event) => {
          setText(event.target.value);
          setCursor(event.target.selectionStart);
          setAt(0);
        }}
        onSelect={(event) => setCursor(event.currentTarget.selectionStart)}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (found.length && (event.key === "ArrowDown" || event.key === "ArrowUp"))
            setAt((at + (event.key === "ArrowDown" ? 1 : found.length - 1)) % found.length);
          else if (found.length && (event.key === "Enter" || event.key === "Tab")) pick(found[at % found.length]!);
          else if (event.key === "Enter" && !event.shiftKey) void send();
          else return;
          event.preventDefault();
        }}
      />
      {refused && <p role="alert">{refused}</p>}
      <footer>
        <input
          ref={chooser}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            const { accepted, rejected } = checkAttachments(files, [...(event.target.files ?? [])]);
            setFiles([...files, ...accepted]);
            setRefused(rejected.map((one) => one.reason).join(" "));
            event.target.value = "";
          }}
        />
        <Button type="button" size="sm" variant="ghost" onClick={() => chooser.current?.click()}>
          {t("Attach")}
        </Button>
        {files.map((file, index) => (
          <button
            key={`${file.name}:${index}`}
            type="button"
            className="bots-link"
            aria-label={t("Remove {name}", { name: file.name })}
            onClick={() => setFiles(files.filter((_, at) => at !== index))}
          >
            {file.name} ×
          </button>
        ))}
        <span className="flex-1" />
        <Button type="submit" size="sm" disabled={!text.trim() || locked} loading={acts.busy === "post"}>
          {t("Send")}
        </Button>
      </footer>
    </form>
  );
}
