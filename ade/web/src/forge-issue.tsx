// One issue: its crumbs with the state and the menu, the title, the description, labels and assignees, what was said, and
// the box for a comment over the corner. After T3 Code's IssueDetailPanel.tsx at 146d4b69. Copyright (c) 2026 T3 Tools
// Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { BackButton } from "./forge-ghost";
import type { ForgeAction } from "./forge-ipc";
import { isWeb } from "./forge-model";
import type { Review } from "./forge-composer";
import { can, isClosed, itemOf, moment, repository, type Mention } from "./forge-panel-model";
import {
  ago,
  Face,
  GlyphButton,
  LineField,
  MetaRow,
  MoreTrigger,
  pictureOf,
  Removable,
  Section,
  TitleRow,
  type Shown,
} from "./forge-panel-parts";
import { Description, Editor, LabelsRow } from "./forge-summary";
import { Activity, CommentsError } from "./forge-talk";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { linkMark, linkState } from "./thread-links-model";

const mark = (state: string) => linkMark({ kind: "issue", state, pull: null });

export function Issue({
  back,
  link,
  refresh,
  bots,
  review,
  follow,
  children,
  ...panel
}: Shown & {
  back?: () => void;
  /** Links or unlinks it: only for a session. */
  link?: () => void;
  refresh: () => void;
  bots: ReactNode;
  review: Review;
  /** Opens a page the issue names. */
  follow: (url: string) => void;
  children: ReactNode;
}) {
  const { session, number, shown } = panel;
  const t = useTranslation();
  const item = itemOf(shown);
  const url = item.url ?? "";
  const opened = moment(item.createdAt);
  const closed = moment(item.closedAt ?? undefined);
  const comments = item.comments?.length ?? 0;
  const linked = item.linkedPullRequests ?? [];
  const [open, setOpen] = useState(true);
  const [linkedOpen, setLinkedOpen] = useState(true);
  return (
    <>
      <div className={cn("min-h-0 flex-1 overflow-y-auto pt-1.5", can(shown, "comment") && "pb-32")}>
        <div className="px-4 pb-1">
          <div className="flex h-7 items-center gap-1 text-xs">
            {back && <BackButton kind="issues" back={back} />}
            <span className="min-w-0 truncate font-medium text-muted">{repository(url)}</span>
            <button
              type="button"
              title={t(shown.provider === "github" ? "Open on GitHub" : "Open on host")}
              disabled={!isWeb(url)}
              className={cn(
                "flex flex-none items-center gap-0.5 rounded-sm font-medium hover:underline",
                mark(shown.state)[1],
              )}
              onClick={() => void openLink(session, url)}
            >
              #{number}
              <Icon name="external-link" className="size-2.5" />
            </button>
            <span className="flex-1" />
            <StateControl {...panel} />
            <GlyphButton icon="refresh-cw" label={t("Refresh issue")} disabled={panel.busy} onClick={refresh} />
            <Menu>
              <MoreTrigger />
              <MenuContent align="end">
                {link && (
                  <MenuItem disabled={panel.busy} onSelect={link}>
                    <Icon name={shown.linked ? "link-2-off" : "link-2"} className="size-4" />
                    {t(shown.linked ? "Unlink from this thread" : "Link to this thread")}
                  </MenuItem>
                )}
                {isWeb(url) && (
                  <>
                    {link && <MenuSeparator />}
                    <MenuItem onSelect={() => void openLink(session, url)}>
                      <Icon name="arrow-up-right" className="size-4" />
                      {t(shown.provider === "github" ? "Open on GitHub" : "Open on host")}
                    </MenuItem>
                    <MenuItem onSelect={() => void navigator.clipboard.writeText(url)}>
                      <Icon name="link" className="size-4" />
                      {t("Copy link")}
                    </MenuItem>
                  </>
                )}
              </MenuContent>
            </Menu>
          </div>
          <TitleRow {...panel} />
          <div className="mt-2 flex min-h-5 flex-wrap items-center gap-2 text-xs text-muted">
            <span className="flex min-w-0 items-center gap-1.5">
              <Face login={item.author?.login ?? ""} size={16} picture={pictureOf(panel, item.author?.login)} />
              <span className="truncate font-medium text-foreground">{item.author?.login}</span>
            </span>
            {opened > 0 && <span>{t("opened {time}", { time: ago(opened, t) })}</span>}
            {closed > 0 && isClosed(shown) && <span>{t("closed {time}", { time: ago(closed, t) })}</span>}
            {shown.can.length === 0 && <span>{t("Read-only")}</span>}
          </div>
          <div className="flex flex-col gap-2 not-empty:pt-3">{children}</div>
        </div>
        <Description {...panel} />
        <div className="flex flex-col gap-1 px-4 pb-3">
          <LabelsRow {...panel} />
          <Assignees {...panel} />
          {bots}
        </div>
        {linked.length > 0 && (
          <Section title={t("Linked pull requests")} open={linkedOpen} onOpenChange={setLinkedOpen}>
            <ul aria-label={t("Linked pull requests")} className="-mx-2 flex flex-col gap-1">
              {linked.map((pull) => (
                <LinkedPull key={pull.url} pull={pull} home={repository(url)} open={() => follow(pull.url)} />
              ))}
            </ul>
          </Section>
        )}
        <Section
          title={comments > 0 ? `${t("Activity")} (${comments})` : t("Activity")}
          open={open}
          onOpenChange={setOpen}
        >
          <CommentsError shown={shown} />
          {comments === 0 && !item.events?.length && !item.commentsError && (
            <p className="text-sm text-muted">{t("Nothing has happened here yet.")}</p>
          )}
          <Activity {...panel} follow={follow} />
        </Section>
      </div>
      {can(shown, "comment") && <CommentBox {...panel} review={review} />}
    </>
  );
}

function LinkedPull({ pull, home, open }: { pull: Mention; home: string; open: () => void }) {
  const t = useTranslation();
  const { icon, tone } = linkState({ state: pull.state, pull: { draft: pull.isDraft } });
  const elsewhere = pull.repository.toLowerCase() !== home.toLowerCase();
  return (
    <li>
      <button
        type="button"
        className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-surface-muted"
        onClick={open}
      >
        <Icon name={icon} className={cn("size-4 flex-none", tone)} />
        <span className="min-w-0 flex-1 truncate text-sm">{pull.title}</span>
        <span className="flex flex-none items-center gap-2 text-xs text-muted">
          {pull.closes && <span>{t("Closes this issue")}</span>}
          <span className="tabular-nums">
            {elsewhere && pull.repository}#{pull.number}
          </span>
        </span>
      </button>
    </li>
  );
}

type State = { name: string; state: string; action?: ForgeAction };

/** Where the issue stands, and the states its tracker lets it move to. */
function StateControl({ shown, busy, act }: Shown) {
  const t = useTranslation();
  const item = itemOf(shown);
  const closed = isClosed(shown);
  const now = { name: item.stateName ?? t(closed ? "Closed" : "Open|state"), state: shown.state };
  const others: State[] = [];
  if (can(shown, "states")) {
    for (const { name } of item.states ?? [])
      if (name !== item.stateName) others.push({ name, state: "", action: { type: "set_state", name } });
  } else if (!closed && can(shown, "close")) {
    others.push({ name: t("Closed"), state: "CLOSED", action: { type: "close" } });
    if (shown.provider === "github")
      others.push({ name: t("Not planned"), state: "", action: { type: "close", reason: "not planned" } });
  } else if (shown.state === "CLOSED" && can(shown, "reopen"))
    others.push({ name: t("Open|state"), state: "OPEN", action: { type: "reopen" } });
  const words = ({ name, state }: State) => (
    <>
      <Icon name={mark(state)[0]} className={cn("size-3.5 flex-none", mark(state)[1])} />
      {name}
    </>
  );
  if (others.length === 0) return <span className="flex flex-none items-center gap-1 font-medium">{words(now)}</span>;
  return (
    <Menu>
      <MenuTrigger
        aria-label={t("Issue state, {state}", { state: now.name })}
        disabled={busy}
        render={
          <Button variant="secondary" size="sm" className="h-6 min-h-6 flex-none gap-1 rounded-md px-2 text-xs">
            {words(now)}
            <Icon name="chevron-down" className="size-3" />
          </Button>
        }
      />
      <MenuContent align="end">
        {others.map((other) => (
          <MenuItem key={other.name} onSelect={() => void act(other.action!)}>
            {words(other)}
          </MenuItem>
        ))}
      </MenuContent>
    </Menu>
  );
}

function Assignees({ scope, shown, busy, act }: Shown) {
  const t = useTranslation();
  const logins = (itemOf(shown).assignees ?? []).map((each) => each.login ?? "").filter(Boolean);
  return (
    <MetaRow icon="users" label={t("Assignees")}>
      {logins.map((login) => (
        <span key={login} className="flex items-center gap-1.5 text-foreground">
          <Face login={login} size={16} picture={pictureOf({ scope, shown }, login)} />
          {login}
        </span>
      ))}
      {logins.length === 0 && t("None")}
      {can(shown, "assignees") && (
        <Editor icon="user-plus" label={t("Edit assignees")}>
          <Removable
            label="Assignees"
            none="none"
            names={logins}
            busy={busy}
            remove={(login) => act({ type: "remove_assignee", login })}
          />
          <LineField
            label={t("Assignee")}
            action={t("Assign")}
            busy={busy}
            send={(login, taken) => act({ type: "add_assignee", login }, taken)}
          />
        </Editor>
      )}
    </MetaRow>
  );
}

function CommentBox({ busy, act, review }: Shown & { review: Review }) {
  const t = useTranslation();
  const { text } = review.draft;
  const send = () => {
    if (busy || !text.trim()) return;
    void act({ type: "comment", body: text }, () => review.sent({ comments: [], text }));
  };
  return (
    <form
      className="absolute inset-x-3 bottom-3 z-10 flex flex-col rounded-surface border border-border bg-surface-raised shadow-raised focus-within:border-foreground/24"
      onSubmit={(event) => {
        event.preventDefault();
        send();
      }}
    >
      <textarea
        aria-label={t("Add a comment")}
        placeholder={t("Leave a comment")}
        rows={2}
        value={text}
        className="field-sizing-content max-h-64 w-full resize-none bg-transparent px-3.5 pt-3 pb-1 text-sm outline-none placeholder:text-muted/70"
        onChange={(event) => review.change({ text: event.target.value })}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || !(event.metaKey || event.ctrlKey)) return;
          event.preventDefault();
          send();
        }}
      />
      <Button
        type="submit"
        aria-label={t("Comment|button")}
        title={t("Comment|button")}
        disabled={busy || !text.trim()}
        className="m-2 size-8 min-h-8 flex-none self-end rounded-full p-0"
      >
        <Icon name="arrow-up" className="size-4" />
      </Button>
    </form>
  );
}
