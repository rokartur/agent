// Channels: where orders come in from outside Agent and results go back to. A secret is named here, never typed: Rust
// reads it from the keychain or 1Password when it needs it.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useState } from "react";
import { channelRemove, channelSave, channelTest, NEW_CHANNEL, type Channel, type ChannelKind } from "./bots-ipc";
import { OpenBotCard } from "./bots-openbot";
import { BotName, botOptions, Choice, Empty, Notices, PageHead, type PageProps } from "./bots-parts";

type Words = {
  label: string;
  target: string;
  account?: string;
  hosts?: boolean;
  secret?: string;
  allow?: string;
  /** What it needs and what it does not do. */
  note: string;
};
export const CHANNELS: Record<ChannelKind, Words> = {
  slack: {
    label: "Slack",
    target: "Channel id, such as C0123ABCD",
    secret: "Bot token",
    allow: "Slack user ids, such as U0123ABCD",
    note: "The token needs channels:history (groups:history for a private channel) and chat:write, and the app must be in the channel. A reply under an order goes on in the same session.",
  },
  teams: {
    label: "Microsoft Teams",
    target: "Team id/channel id",
    account: "Tenant/client id, when the secret is a refresh token",
    secret: "Access or refresh token of Microsoft Graph",
    allow: "Entra user ids",
    note: "The token needs ChannelMessage.Read.All and ChannelMessage.Send. A reply under an order goes on in the same session.",
  },
  email: {
    label: "Email",
    target: "Folder, INBOX when empty",
    account: "Address",
    hosts: true,
    secret: "Password or app password",
    allow: "Email addresses",
    note: "Only a message whose sender passed DMARC counts as an order. What it takes is marked as read.",
  },
  calendar: {
    label: "Calendar",
    target: "",
    secret: "Private address of the calendar (.ics)",
    note: "Read only. A new event with the word becomes a job, and so does each time a repeating one comes.",
  },
  meetings: {
    label: "Meetings (Meet, Zoom, Teams)",
    target: "Folder with transcripts on this computer",
    note: "Each new transcript goes to the captain, who hands the agreed tasks to the right bot. Google Meet saves them to Drive, Zoom to its recordings folder.",
  },
};

export function ChannelsPage(props: PageProps) {
  const { view, go, acts } = props;
  const [form, setForm] = useState<Channel | null>(null);
  const names: [string, string][] = view.channels.map(({ channel }) => [channel.id, channel.name]);
  return (
    <section aria-label="Channels" className="bots-page">
      <PageHead
        title="Channels"
        note="Read every 30 seconds while Agent runs; Settings → Background activity keeps it running without its window. Only people on the list can give orders; everything else is ignored."
      >
        <Button size="sm" onClick={() => setForm({ ...NEW_CHANNEL })}>
          New channel
        </Button>
      </PageHead>
      <Notices acts={acts} />
      <div className="bots-scroll">
        {form && (
          <ChannelForm
            key={form.id}
            initial={form}
            view={view}
            names={names}
            busy={!!acts.busy}
            onClose={() => setForm(null)}
            onSave={(channel) =>
              void acts.run(() => channelSave(channel), "Saved.").then((done) => done && setForm(null))
            }
          />
        )}
        {!view.channels.length && !form && <Empty title="No channels yet." />}
        <ul className="bots-stacked">
          {view.channels.map(({ channel, problem, stopped, waiting }) => (
            <li key={channel.id}>
              <article className="bots-card" aria-label={channel.name}>
                <header>
                  <h2>{channel.name}</h2>
                  <Badge size="sm">{CHANNELS[channel.kind].label}</Badge>
                  <Badge
                    size="sm"
                    tone={!channel.on ? "neutral" : stopped ? "danger" : problem ? "warning" : "success"}
                  >
                    {!channel.on ? "Off" : stopped ? "Stopped" : problem ? "Trouble" : "On"}
                  </Badge>
                  <span className="flex-1" />
                  <Switch
                    aria-label={`${channel.name} on`}
                    checked={channel.on}
                    disabled={!!acts.busy}
                    onCheckedChange={(on) => void acts.run(() => channelSave({ ...channel, on: !!on }))}
                  />
                </header>
                <p className="bots-quiet">
                  Orders go to{" "}
                  <BotName
                    bot={view.bots.find((bot) => bot.id === channel.bot)}
                    onOpen={() => go({ page: "bot", id: channel.bot })}
                  />
                  {channel.report
                    ? `, results to ${names.find(([id]) => id === channel.report)?.[1]}`
                    : channel.post
                      ? ", results go back"
                      : ", results stay here"}
                  {waiting ? `. ${waiting} results still to send` : ""}
                </p>
                {problem && <p role="alert">{problem}</p>}
                {stopped && <p className="bots-quiet">It reads nothing until you save it again with working access.</p>}
                <footer>
                  <Button
                    size="sm"
                    variant="secondary"
                    loading={acts.busy === `test:${channel.id}`}
                    onClick={async () => {
                      // What the test says is its result, so it becomes the note.
                      const said = await acts.run(() => channelTest(channel.id), "", `test:${channel.id}`);
                      if (said) await acts.run(async () => said, said);
                    }}
                  >
                    Test
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setForm(channel)}>
                    Edit
                  </Button>
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={!!acts.busy}
                    onClick={() =>
                      void acts.run(() => channelRemove(channel.id), "Removed. Nothing more is read from it.")
                    }
                  >
                    Remove
                  </Button>
                </footer>
              </article>
            </li>
          ))}
        </ul>
        <OpenBotCard {...props} />
      </div>
    </section>
  );
}

function ChannelForm({
  initial,
  view,
  names,
  busy,
  onSave,
  onClose,
}: {
  initial: Channel;
  view: PageProps["view"];
  names: [string, string][];
  busy: boolean;
  onSave: (channel: Channel) => void;
  onClose: () => void;
}) {
  const [channel, setChannel] = useState(initial);
  const [allow, setAllow] = useState(initial.allow.join("\n"));
  const set = (patch: Partial<Channel>) => setChannel((old) => ({ ...old, ...patch }));
  const words = CHANNELS[channel.kind];
  return (
    <form
      className="bots-card"
      aria-label={initial.id ? `Edit ${initial.name}` : "New channel"}
      onSubmit={(event) => {
        event.preventDefault();
        onSave({
          ...channel,
          allow: allow
            .split(/[\n,]/)
            .map((one) => one.trim())
            .filter(Boolean),
        });
      }}
    >
      <Choice
        label="Kind"
        value={channel.kind}
        disabled={!!initial.id}
        options={Object.entries(CHANNELS).map(([kind, one]) => [kind, one.label])}
        onChange={(kind) => set({ kind: kind as ChannelKind })}
      />
      <p className="bots-quiet">{words.note}</p>
      <Input label="Name" value={channel.name} onChange={(event) => set({ name: event.target.value })} />
      <Choice
        label="Orders go to"
        value={channel.bot}
        options={botOptions(view, ["", "Choose a bot"])}
        onChange={(bot) => set({ bot })}
      />
      {words.target && (
        <Input label={words.target} value={channel.target} onChange={(event) => set({ target: event.target.value })} />
      )}
      {words.account && (
        <Input
          label={words.account}
          value={channel.account}
          onChange={(event) => set({ account: event.target.value })}
        />
      )}
      {words.hosts && (
        <>
          <Input label="IMAP host" value={channel.imap} onChange={(event) => set({ imap: event.target.value })} />
          <Input label="SMTP host" value={channel.smtp} onChange={(event) => set({ smtp: event.target.value })} />
        </>
      )}
      {words.secret && (
        <Input
          label={words.secret}
          description="Where it is kept: keychain:<service> or op://<vault>/<item>/<field>. Never the value itself."
          value={channel.secret}
          onChange={(event) => set({ secret: event.target.value })}
        />
      )}
      {words.allow && (
        <Textarea
          label={`Who may give orders: ${words.allow}`}
          description="One per line. With nobody here, nothing is taken."
          rows={3}
          value={allow}
          onChange={(event) => setAllow(event.target.value)}
        />
      )}
      <Input
        label="Only messages with this word"
        description="Empty takes every message."
        value={channel.word}
        onChange={(event) => set({ word: event.target.value })}
      />
      {channel.kind === "calendar" || channel.kind === "meetings" ? (
        <Choice
          label="Results go to"
          value={channel.report}
          options={[["", "The Inbox only"], ...names.filter(([id]) => id !== channel.id)]}
          onChange={(report) => set({ report })}
        />
      ) : (
        <Switch label="Send the result back" checked={channel.post} onCheckedChange={(post) => set({ post: !!post })} />
      )}
      <footer>
        <Button size="sm" type="submit" disabled={!channel.name.trim() || !channel.bot} loading={busy}>
          Save
        </Button>
        <Button size="sm" type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
      </footer>
    </form>
  );
}
