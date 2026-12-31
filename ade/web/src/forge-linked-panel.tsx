// The pull requests and issues linked to a session as a surface of the right panel, after T3 Code's
// ThreadPullRequestsPanel.tsx (MIT, public/licenses/t3-code-MIT.txt), and the dialog that links one.
import { Button } from "@rokartur/ui/button";
import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type MouseEvent } from "react";
import type { IconName } from "../icons";
import { useProbeInterval } from "./background-probe";
import { forgeLinks, forgeSettings, linkSession, unlinkSession, type ForgeKind, type ForgeLink } from "./forge-ipc";
import { linkFacts } from "./forge-links";
import { forgeOpensInApp, isWeb, linkRefusal, parseItemUrl } from "./forge-model";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { CheckIcon } from "./thread-links";
import { checksState, checksText, linkState } from "./thread-links-model";

const TINY = "text-[11px] leading-4 text-muted";
const kindOf = (link: ForgeLink): ForgeKind => (link.kind === "pr" ? "pull_requests" : "issues");

export function LinkedPanel({ session, open }: { session: string; open: (kind: ForgeKind, number: number) => void }) {
  const t = useTranslation();
  const key = ["forge-links", session];
  const every = useProbeInterval(key, 120_000);
  const links = useQuery({ queryKey: key, queryFn: () => forgeLinks(session), refetchInterval: every });
  const [linking, setLinking] = useState(false);
  if (!links.data)
    return (
      <div className="flex h-full items-center justify-center p-6 text-xs">
        {links.isError ? (
          <p role="alert" className="text-danger">
            {String(links.error)}
          </p>
        ) : (
          <p role="status" className="text-muted">
            {t("Loading linked items…")}
          </p>
        )}
      </div>
    );
  const dialog = <LinkDialog session={session} open={linking} onOpenChange={setLinking} />;
  if (links.data.length === 0)
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
        <Icon name="link" className="size-6 text-muted/60" />
        <p className="text-sm font-medium">{t("No linked pull requests")}</p>
        <p className="max-w-60 text-xs text-muted">
          {t("Pull requests the agent opens from this thread land here. Link one yourself from a URL or a number.")}
        </p>
        <Button variant="secondary" size="sm" onClick={() => setLinking(true)}>
          <Icon name="plus" className="size-3.5" />
          {t("Link pull request")}
        </Button>
        {dialog}
      </div>
    );
  const pulls = links.data.filter((link) => link.kind === "pr");
  const issues = links.data.filter((link) => link.kind !== "pr");
  const rows = (some: ForgeLink[]) =>
    some.map((link) => <LinkedRow key={`${link.kind}-${link.number}`} session={session} link={link} open={open} />);
  const section = (name: string, some: ForgeLink[], className?: string) => (
    <section className={className}>
      <h3 className="px-2 py-1 text-xs font-medium text-muted">{t(name)}</h3>
      <ul aria-label={t(name)}>{rows(some)}</ul>
    </section>
  );
  return (
    <section aria-label={t("Linked items")} className="flex h-full flex-col">
      <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {issues.length > 0 ? (
          <>
            {section("Issues", issues)}
            {pulls.length > 0 && section("Pull requests", pulls, "mt-2 border-t border-border/60 pt-1")}
          </>
        ) : (
          <ul aria-label={t("Linked pull requests and issues")}>{rows(pulls)}</ul>
        )}
      </div>
      <footer
        className={cn("flex flex-none items-center justify-between gap-2 border-t border-border/60 px-2 py-1.5", TINY)}
      >
        <span className="flex min-w-0 gap-2 tabular-nums">
          {pulls.length > 0 && (
            <>
              <span>{t("{count} linked", { count: pulls.length })}</span>
              <span>{t("{count} open", { count: pulls.filter((link) => link.state === "OPEN").length })}</span>
            </>
          )}
        </span>
        <Button variant="ghost" size="sm" className="min-h-6 gap-1 px-2 text-xs" onClick={() => setLinking(true)}>
          <Icon name="plus" className="size-3.5" />
          {t("Link pull request")}
        </Button>
      </footer>
      {dialog}
    </section>
  );
}

type Action = { label: string; icon: IconName; onSelect: () => void };

function markOf(link: ForgeLink): [IconName, string] {
  if (link.kind === "pr") {
    const { icon, tone } = linkState(link);
    return [icon, tone];
  }
  if (link.state === "CLOSED") return ["check", linkState({ state: "MERGED" }).tone];
  return ["circle-dot", link.state === "OPEN" ? "text-success" : "text-muted"];
}

function LinkedRow({
  session,
  link,
  open,
}: {
  session: string;
  link: ForgeLink;
  open: (kind: ForgeKind, number: number) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const watches = useForgeWatches();
  // Why a watch did not start or stop, until the next try.
  const [problem, setProblem] = useState("");
  const { number, pull, url } = link;
  const isPull = link.kind === "pr";
  const refresh = () => client.invalidateQueries({ queryKey: ["forge-links", session] });
  const watch = async () => {
    const on = !link.watching;
    try {
      setProblem(notStarted(on, await toggleWatch(client, session, number, on)));
    } catch (failure) {
      setProblem(String(failure));
    }
    await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["forge-watches"] })]);
  };
  const show = (event: MouseEvent) => {
    // The setting sends a pull request link to the app's own page; Cmd or Ctrl, to the browser.
    const inApp = forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true });
    if (!inApp && isWeb(url)) void openLink(session, url);
    else open(kindOf(link), number);
  };
  const actions: Action[] = [];
  if (isWeb(url))
    actions.push({ label: t("Copy link"), icon: "link", onSelect: () => void navigator.clipboard.writeText(url) });
  actions.push({ label: t("Open"), icon: "arrow-up-right", onSelect: () => open(kindOf(link), number) });
  // A watch that runs can always be stopped, even when the host cannot be read just now.
  if (isPull && (link.state === "OPEN" || link.watching))
    actions.push(
      link.watching
        ? { label: t("Stop watching"), icon: "eye-off", onSelect: () => void watch() }
        : { label: t("Watch for changes"), icon: "eye", onSelect: () => void watch() },
    );
  actions.push({
    label: t("Unlink from thread"),
    icon: "close",
    onSelect: () =>
      void unlinkSession(session, kindOf(link), number).then(refresh, (error) => setProblem(String(error))),
  });
  const [icon, tone] = markOf(link);
  const checks = link.state === "OPEN" ? (pull?.checks ?? []) : [];
  const state = checksState(checks);
  const note = isPull && watches.note(session, number);
  const meta = pull
    ? `${pull.branch} → ${pull.base}`
    : [linkFacts(link, t), isPull ? "" : link.assignees.join(", ")].filter(Boolean).join(" · ");
  return (
    <li className="flex flex-col">
      <ContextMenuRoot
        items={actions.map(({ label, icon: glyph, onSelect }) => ({
          id: label,
          label: t(label),
          icon: <Icon name={glyph} className="size-4" />,
          onSelect,
        }))}
      >
        <ContextMenuTrigger className="group relative flex w-full items-center gap-2 rounded-md py-1 pr-1 pl-2 hover:bg-[var(--panel-hover)]">
          <button
            type="button"
            aria-label={`${isPull ? "PR" : t("Issue")} #${number} ${link.title}`}
            // An issue that could not be read has no page to go to.
            disabled={!isPull && !!link.error && !url}
            className="flex min-w-0 flex-1 items-center gap-2 text-left"
            onClick={show}
          >
            <span className={cn("relative flex-none", tone)}>
              <Icon name={icon} className="size-4" />
              {pull?.conflicting && link.state === "OPEN" && (
                <span className="absolute -right-1 -bottom-1 rounded-full bg-background text-warning">
                  <Icon name="triangle-alert" className="size-3" />
                </span>
              )}
            </span>
            <span className="flex min-w-0 flex-1 flex-col">
              <span className="flex min-w-0 items-center gap-1.5">
                <span className="flex-none font-mono text-xs text-muted">#{number}</span>
                <span className="min-w-0 truncate text-sm">{link.title}</span>
                <span className={cn("flex flex-none items-center gap-1", TINY)}>
                  {link.watching && (
                    <span
                      role="img"
                      aria-label={t("Watching")}
                      title={t(
                        "Watching: the agent wakes when checks finish, someone comments, or the branch conflicts",
                      )}
                    >
                      <Icon name="eye" className="size-3.5" />
                    </span>
                  )}
                  {state !== "none" && (
                    <span role="img" aria-label={checksText(checks)} title={checksText(checks)}>
                      <CheckIcon state={state} />
                    </span>
                  )}
                </span>
                {pull && pull.additions + pull.deletions > 0 && (
                  <span
                    role="group"
                    aria-label={t("{added} additions, {removed} deletions", {
                      added: pull.additions,
                      removed: pull.deletions,
                    })}
                    className="ml-auto flex flex-none gap-1 font-mono text-[11px] leading-4 tabular-nums"
                  >
                    <span className="text-success">+{pull.additions}</span>
                    <span className="text-danger">-{pull.deletions}</span>
                  </span>
                )}
              </span>
              <span className={cn("min-w-0 truncate", TINY, pull && "font-mono")}>{meta}</span>
            </span>
          </button>
          <Menu>
            <MenuTrigger
              aria-label={`${t("Actions for")} #${number}`}
              className="absolute right-1 bottom-1 flex size-5 items-center justify-center rounded-md opacity-0 group-hover:opacity-100 hover:bg-surface-muted focus-visible:opacity-100 aria-expanded:opacity-100"
            >
              <Icon name="ellipsis" className="size-3.5" />
            </MenuTrigger>
            <MenuContent align="end">
              {actions.map(({ label, icon: glyph, onSelect }) => (
                <MenuItem key={label} onSelect={onSelect}>
                  <Icon name={glyph} className="size-4" />
                  {t(label)}
                </MenuItem>
              ))}
            </MenuContent>
          </Menu>
        </ContextMenuTrigger>
        <ContextMenuPanel />
      </ContextMenuRoot>
      {note && (
        <p
          role="status"
          aria-label={t("Watch of {item}", { item: `#${number}` })}
          className={cn("pr-2 pb-1 pl-8", TINY)}
        >
          {note}
        </p>
      )}
      {problem && (
        <p role="alert" className="pr-2 pb-1 pl-8 text-[11px] leading-4 whitespace-pre-wrap text-warning">
          {problem}
        </p>
      )}
      {link.error && <p className="pr-2 pb-1 pl-8 text-[11px] leading-4 text-warning">{link.error}</p>}
    </li>
  );
}

function LinkDialog({
  session,
  open,
  onOpenChange,
}: {
  session: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslation();
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup aria-label={t("Link pull request")} className="w-110 max-w-[calc(100vw-2rem)]">
        <DialogHeader title={t("Link pull request")} description={t("Paste a pull request URL or enter 123 / #123.")} />
        <DialogBody>
          <LinkForm session={session} close={() => onOpenChange(false)} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function LinkForm({ session, close }: { session: string; close: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [typed, setTyped] = useState("");
  // What is wrong with the text is said once Enter was pressed or the text was changed.
  const [touched, touch] = useState(false);
  const [linking, setLinking] = useState(false);
  const [error, setError] = useState("");
  const refused = linkRefusal(typed);
  const submit = async () => {
    touch(true);
    const item = parseItemUrl(typed);
    if (!item || linking) return;
    setLinking(true);
    setError("");
    try {
      await linkSession(session, item.kind, item.number);
      await client.invalidateQueries({ queryKey: ["forge-links", session] });
      close();
    } catch (failure) {
      setError(String(failure));
      setLinking(false);
    }
  };
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <Input
        autoFocus
        label={t("Pull request URL or number")}
        hideLabel
        placeholder={t("Pull request URL or #42")}
        value={typed}
        disabled={linking}
        error={(touched && refused && t(refused)) || error || undefined}
        onChange={(event) => {
          touch(true);
          setTyped(event.target.value);
        }}
      />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="secondary" size="sm" disabled={linking} onClick={close}>
          {t("Cancel")}
        </Button>
        <Button type="submit" size="sm" disabled={linking || !!refused}>
          {t(linking ? "Linking..." : "Link")}
        </Button>
      </div>
    </form>
  );
}
