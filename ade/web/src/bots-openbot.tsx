// Agents of the OpenBot app as bots here. Each one the user adds is a bot like any other: it takes sessions, jobs and
// routines, stands on a captain's team and lives in a project, while the work itself runs in OpenBot.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { changeBots, isOpenBot, NEW_BOT, openBot, openBotCommand, openBotSave, type OpenBot } from "./bots-ipc";
import { Notices, PageHead, type PageProps } from "./bots-parts";

const KEY = ["bots-openbot"] as const;

export function OpenBotPage(props: PageProps) {
  return (
    <section aria-label="OpenBot" className="bots-page">
      <PageHead title="OpenBot" note="The agents of the OpenBot app, as bots here. The work itself runs in OpenBot." />
      <Notices acts={props.acts} />
      <div className="bots-scroll">
        <OpenBotCard {...props} />
      </div>
    </section>
  );
}

function OpenBotCard(props: PageProps) {
  const found = useQuery({ queryKey: KEY, queryFn: openBot, retry: false });
  if (found.isError)
    return (
      <p role="alert" className="bots-quiet">
        {String(found.error)}
      </p>
    );
  // The fields start from what is saved, so they wait for it.
  return found.data ? <Card {...props} found={found.data} reading={found.isFetching} /> : null;
}

function Card({ view, go, acts, found, reading }: PageProps & { found: OpenBot; reading: boolean }) {
  const client = useQueryClient();
  const [connection, setConnection] = useState(found.connection);
  const connected = !!found.connection.secret;
  const save = (next: OpenBot["connection"], note: string) =>
    acts.run(async () => client.setQueryData(KEY, await openBotSave(next)), note, "openbot");
  const added = (id: string) => view.bots.find((bot) => isOpenBot(bot.command) && bot.command[1] === id);
  return (
    <form
      className="bots-card"
      aria-label="OpenBot"
      onSubmit={(event) => {
        event.preventDefault();
        void save(connection, "Saved.");
      }}
    >
      <header>
        <h2>OpenBot</h2>
        {connected && (
          <Badge size="sm" tone={found.problem ? "warning" : "success"}>
            {found.problem ? "Trouble" : "Connected"}
          </Badge>
        )}
        <span className="flex-1" />
        {connected && (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            loading={reading}
            onClick={() => void client.invalidateQueries({ queryKey: KEY })}
          >
            Look again
          </Button>
        )}
      </header>
      <p className="bots-quiet">
        Add the agents of the OpenBot app as bots. In OpenBot, turn on its MCP server and make a key under Server
        Settings → MCP access, with the agents it reaches. Keep the key in the keychain or 1Password.
      </p>
      <Input
        label="Address"
        value={connection.address}
        onChange={(event) => setConnection({ ...connection, address: event.target.value })}
      />
      <Input
        label="Key"
        description="Where it is kept: keychain:<service> or op://<vault>/<item>/<field>. Never the value itself."
        value={connection.secret}
        onChange={(event) => setConnection({ ...connection, secret: event.target.value })}
      />
      {found.problem && <p role="alert">{found.problem}</p>}
      {connected && !found.problem && !found.agents.length && (
        <p className="bots-quiet">The key reaches no agent. Choose them for it in OpenBot.</p>
      )}
      {found.agents.length > 0 && (
        <ul className="bots-stacked" aria-label="Agents in OpenBot">
          {found.agents.map((agent) => {
            const bot = added(agent.id);
            return (
              <li key={agent.id} className="bots-line-row">
                <span className="flex-1">
                  {agent.name}
                  {agent.title && <span className="bots-quiet"> {agent.title}</span>}
                </span>
                {bot ? (
                  <Button type="button" size="sm" variant="ghost" onClick={() => go({ page: "bot", id: bot.id })}>
                    Open
                  </Button>
                ) : (
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    aria-label={`Add ${agent.name}`}
                    loading={acts.busy === `openbot:${agent.id}`}
                    onClick={async () => {
                      const made = await acts.run(
                        () =>
                          changeBots(client, {
                            type: "save",
                            bot: {
                              ...NEW_BOT,
                              name: agent.name,
                              role: agent.title || agent.description,
                              command: openBotCommand(agent.id),
                            },
                          }),
                        "",
                        `openbot:${agent.id}`,
                      );
                      if (made) go({ page: "edit", id: made });
                    }}
                  >
                    Add as a bot
                  </Button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <footer>
        <Button size="sm" type="submit" disabled={!connection.secret.trim()} loading={acts.busy === "openbot"}>
          {connected ? "Save" : "Connect"}
        </Button>
        {connected && (
          <Button
            size="sm"
            type="button"
            variant="ghost"
            onClick={async () => {
              const next = { ...found.connection, secret: "" };
              if (await save(next, "Disconnected. Its bots stay and cannot work until you connect it again."))
                setConnection(next);
            }}
          >
            Disconnect
          </Button>
        )}
      </footer>
    </form>
  );
}
