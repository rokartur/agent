// What was said on a pull request: the comments and review threads as cards with their reactions, editors and replies,
// in the Summary tab and in the Timeline tab, where they stand among the commits and reviews. Ported from T3 Code
// (PullRequestSummaryTab.tsx, PullRequestTimelineTab.tsx and PullRequestReactions.tsx at 60c5cdd4). Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Menu, MenuCheckboxItem, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import type { ForgeEvent, ForgeItem } from "./forge-ipc";
import { isWeb } from "./forge-model";
import {
  can,
  conversations,
  filtered,
  itemOf,
  moment,
  type GhComment,
  type GhThread,
  type Said,
} from "./forge-panel-model";
import { ago, Face, GlyphButton, LineField, Section, SmallButton, type Shown } from "./forge-panel-parts";
import { Body } from "./forge-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

/** How many conversations and events a list starts with, and adds at a time. */
const PAGE = 10;

/** What the host takes, how it reads here, its picture, and its name in GitHub's answers. */
const REACTIONS = [
  { content: "+1", label: "+1", picture: "👍", group: "THUMBS_UP" },
  { content: "-1", label: "-1", picture: "👎", group: "THUMBS_DOWN" },
  { content: "laugh", label: "Laugh", picture: "😄", group: "LAUGH" },
  { content: "hooray", label: "Hooray", picture: "🎉", group: "HOORAY" },
  { content: "confused", label: "Confused", picture: "😕", group: "CONFUSED" },
  { content: "heart", label: "Heart", picture: "❤️", group: "HEART" },
  { content: "rocket", label: "Rocket", picture: "🚀", group: "ROCKET" },
  { content: "eyes", label: "Eyes", picture: "👀", group: "EYES" },
];

export function CommentsError({ shown }: { shown: ForgeItem }) {
  const error = itemOf(shown).commentsError;
  if (!error) return null;
  return (
    <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
      {error}
    </p>
  );
}

function OrderButton({ newest, turn }: { newest: boolean; turn: () => void }) {
  const t = useTranslation();
  return (
    <SmallButton icon={newest ? "sort-descending" : "sort-ascending"} onClick={turn}>
      {t(newest ? "Newest first" : "Oldest first")}
    </SmallButton>
  );
}

function MoreRows({ left, more }: { left: number; more: () => void }) {
  const t = useTranslation();
  if (left <= 0) return null;
  return (
    <span>
      <Button variant="ghost" size="sm" onClick={more}>
        {t("Show {count} more", { count: Math.min(left, PAGE) })}
      </Button>
    </span>
  );
}

export function CommentsSection(props: Shown) {
  const { shown } = props;
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [newest, setNewest] = useState(true);
  const [many, setMany] = useState(PAGE);
  // Those of apps and the resolved ones are left out at first.
  const [shows, setShows] = useState({ bots: false, resolved: false });
  const all = conversations(itemOf(shown));
  const kept = filtered(all, shows);
  if (newest) kept.reverse();
  const hidden = all.length - kept.length;
  const none = () => {
    if (all.length === 0) return t("No comments yet.");
    if (hidden !== all.length) return "";
    return hidden === 1
      ? t("The only comment is hidden by the filter.")
      : t("All {count} comments are hidden by the filter.", { count: hidden });
  };
  const controls = all.length > 0 && (
    <span className="flex items-center gap-1">
      <Menu>
        <MenuTrigger
          render={
            <SmallButton icon="funnel">{hidden > 0 ? t("{count} hidden", { count: hidden }) : t("Filter")}</SmallButton>
          }
        />
        <MenuContent align="end">
          <MenuCheckboxItem value="bots" checked={shows.bots} onCheckedChange={(bots) => setShows({ ...shows, bots })}>
            {t("Bot comments")}
          </MenuCheckboxItem>
          <MenuCheckboxItem
            value="resolved"
            checked={shows.resolved}
            onCheckedChange={(resolved) => setShows({ ...shows, resolved })}
          >
            {t("Resolved threads")}
          </MenuCheckboxItem>
        </MenuContent>
      </Menu>
      <OrderButton newest={newest} turn={() => setNewest(!newest)} />
    </span>
  );
  return (
    <Section title={`${t("Comments")} (${all.length})`} open={open} onOpenChange={setOpen} end={controls}>
      <div className="flex flex-col gap-3">
        <CommentsError shown={shown} />
        {none() && <p className="text-xs text-muted">{none()}</p>}
        <ul aria-label={t("Comments")} className="flex flex-col gap-3">
          {kept.slice(0, many).map((said) => (
            <li key={said.key}>
              <Card {...props} said={said} />
            </li>
          ))}
        </ul>
        <MoreRows left={kept.length - many} more={() => setMany(many + PAGE)} />
      </div>
    </Section>
  );
}

/** What the Timeline tab says at the end of the tabs. */
export function TimelineLine({ shown, newest, turn }: { shown: ForgeItem; newest: boolean; turn: () => void }) {
  const commits = shown.timeline.filter((event) => event.kind === "commit").length;
  const count = (icon: IconName, many: number) => (
    <span className="flex flex-none items-center gap-1">
      <Icon name={icon} className="size-3.5" />
      {many}
    </span>
  );
  return (
    <span className="flex min-w-0 items-center gap-2 text-xs text-muted tabular-nums">
      {count("message-circle", conversations(itemOf(shown)).length)}
      {count("git-commit-horizontal", commits)}
      <OrderButton newest={newest} turn={turn} />
    </span>
  );
}

/** What someone did, after their name, and the icon of it. */
function eventWords({ kind, state }: ForgeEvent): [words: string, icon: IconName] {
  if (kind === "opened") return ["opened this", "git-pull-request"];
  if (kind === "commit") return ["pushed", "git-commit-horizontal"];
  if (kind === "merged") return ["Merged", "git-merge"];
  if (kind === "closed") return ["Closed", "git-pull-request"];
  if (kind !== "review") return [kind, "circle-dot"];
  if (state === "APPROVED") return ["approved", "circle-check"];
  if (state === "CHANGES_REQUESTED") return ["requested changes", "circle-x"];
  if (state === "DISMISSED") return ["had a review dismissed", "eye-off"];
  return ["reviewed", "eye"];
}

export function Timeline(props: Shown & { newest: boolean }) {
  const { shown, newest } = props;
  const t = useTranslation();
  const [many, setMany] = useState(3 * PAGE);
  type Entry = { key: string; at: number; icon: IconName; row: ReactNode };
  const events = shown.timeline
    .filter((event) => event.kind !== "comment")
    .map((event, at): Entry => ({
      key: `event-${at}`,
      at: moment(event.at),
      icon: eventWords(event)[1],
      row: <Event session={props.session} event={event} />,
    }));
  const talk = conversations(itemOf(shown)).map((said): Entry => ({
    key: said.key,
    at: said.at,
    icon: "message-circle",
    row: <Card {...props} said={said} />,
  }));
  const entries = [...events, ...talk].sort((a, b) => a.at - b.at);
  if (newest) entries.reverse();
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="max-w-3xl px-4 pt-3 pb-12">
        <CommentsError shown={shown} />
        <ol aria-label={t("Timeline")} className="forge-timeline">
          {entries.slice(0, many).map(({ key, icon, row }) => (
            <li key={key}>
              <span aria-hidden className="forge-timeline-mark">
                <Icon name={icon} className="size-3.5" />
              </span>
              {row}
            </li>
          ))}
        </ol>
        <MoreRows left={entries.length - many} more={() => setMany(many + PAGE)} />
      </div>
    </div>
  );
}

function Event({ session, event }: { session: string; event: ForgeEvent }) {
  const t = useTranslation();
  const at = moment(event.at);
  const when = at > 0 && (
    <time dateTime={event.at} title={event.at.replace("T", " ").replace("Z", "")} className="flex-none text-muted">
      {ago(at, t)}
    </time>
  );
  if (event.kind === "commit")
    return (
      <div className="flex min-h-7 items-center gap-2 text-xs">
        <span className="min-w-0 truncate font-semibold">{event.text}</span>
        <span className="flex-1" />
        <span className="flex-none font-mono text-[10px] leading-4 text-muted">{event.id.slice(0, 7)}</span>
        {when}
      </div>
    );
  return (
    <>
      <div className="flex min-h-7 items-center gap-1 text-xs">
        {event.author && <span className="font-medium">{event.author}</span>}
        <span className="text-secondary">{t(eventWords(event)[0])}</span>
        <span className="flex-1" />
        {when}
      </div>
      {event.text && (
        <div className="rounded-lg border border-border px-3 py-2">
          <Body session={session} text={event.text} />
        </div>
      )}
    </>
  );
}

const CARD = "overflow-hidden rounded-lg border border-border/60";
function Card({ said, ...props }: Shown & { said: Said }) {
  if (said.type === "thread") return <Thread {...props} thread={said.thread} />;
  return (
    <div className={CARD}>
      <Comment {...props} comment={said.comment} />
    </div>
  );
}

/** The comments of an issue, as they were written. */
export function CommentList(props: Shown) {
  const t = useTranslation();
  return (
    <ul aria-label={t("Comments")} className="flex flex-col gap-2">
      {(itemOf(props.shown).comments ?? []).map((comment, at) => (
        <li key={comment.id ?? at} className={CARD}>
          <Comment {...props} comment={comment} />
        </li>
      ))}
    </ul>
  );
}

function Thread({ thread, ...props }: Shown & { thread: GhThread }) {
  const { shown, busy, act } = props;
  const t = useTranslation();
  const resolved = thread.isResolved;
  return (
    <div className={cn(CARD, "flex flex-col", resolved && "opacity-60")}>
      <div className="flex items-center gap-2 border-b border-border/60 px-3 py-1.5 text-xs text-muted">
        <Icon name="file-code" className="size-3.5" />
        <span className="min-w-0 flex-1 truncate font-mono">
          {thread.line ? `${thread.path}:${thread.line}` : thread.path}
        </span>
        {can(shown, "resolve") ? (
          <Button
            variant="ghost"
            size="sm"
            className="h-6 min-h-6 text-xs"
            disabled={busy}
            onClick={() => void act({ type: resolved ? "unresolve" : "resolve", thread: thread.id })}
          >
            {t(resolved ? "Unresolve" : "Resolve")}
          </Button>
        ) : (
          resolved && <Badge size="sm">{t("Resolved")}</Badge>
        )}
      </div>
      {(thread.comments?.nodes ?? []).map((comment, at) => (
        <div key={comment.id ?? at} className={at === 0 ? undefined : "ml-4 border-l-2 border-border"}>
          <Comment {...props} comment={comment} inline />
        </div>
      ))}
      {can(shown, "reply") && (
        <div className="px-3 pt-1 pb-3">
          <LineField
            label={t("Reply on {path}", { path: thread.path })}
            action={t("Reply")}
            busy={busy}
            send={(body, taken) => act({ type: "reply", thread: thread.id, body }, taken)}
          />
        </div>
      )}
    </div>
  );
}

/** Who said it and when, its text, and its reactions; a host that takes no edits is a click away. */
function Comment({
  session,
  comment,
  inline = false,
  shown,
  busy,
  act,
}: Shown & { comment: GhComment; inline?: boolean }) {
  const t = useTranslation();
  const [draft, setDraft] = useState<string>();
  const { id } = comment;
  const url = itemOf(shown).url ?? "";
  const idle = busy || !id;
  const login = comment.author?.login ?? "";
  const at = moment(comment.createdAt);
  const offered = shown.provider === "azure-devops" ? REACTIONS.slice(0, 6) : REACTIONS;
  const react = (content: string, remove = false) => {
    if (id) void act({ type: "react", comment: id, content, remove });
  };
  const given = REACTIONS.flatMap((reaction) => {
    const group = comment.reactionGroups?.find((each) => each.content === reaction.group);
    const count = group?.users?.totalCount ?? 0;
    return count > 0 ? [{ ...reaction, count, mine: group?.viewerHasReacted === true }] : [];
  });
  return (
    <div className="flex flex-col gap-2 px-3 py-2">
      <div className="flex min-h-6 items-center gap-2 text-xs text-muted">
        <Face login={login} size={18} />
        <span className="min-w-0 truncate font-medium text-foreground">{login}</span>
        {at > 0 && (
          <time
            dateTime={comment.createdAt}
            title={comment.createdAt?.replace("T", " ").replace("Z", "")}
            className="flex-none"
          >
            {ago(at, t)}
          </time>
        )}
        <span className="flex-1" />
        {can(shown, "reactions") && (
          <Menu>
            <MenuTrigger disabled={idle} render={<GlyphButton icon="thumbs-up" label={t("React")} disabled={idle} />} />
            <MenuContent align="end" className="min-w-36">
              {offered.map(({ content, label, picture }) => (
                <MenuItem key={content} onSelect={() => react(content)}>
                  <span aria-hidden>{picture}</span>
                  {t(label)}
                </MenuItem>
              ))}
            </MenuContent>
          </Menu>
        )}
        {can(shown, "edit_comment")
          ? comment.viewerCanUpdate !== false && (
              <GlyphButton
                icon="pencil"
                label={t("Edit")}
                disabled={idle}
                onClick={() => setDraft(comment.body ?? "")}
              />
            )
          : isWeb(url) && (
              <GlyphButton icon="pencil" label={t("Edit on the host")} onClick={() => void openLink(session, url)} />
            )}
      </div>
      {draft !== undefined && id ? (
        <div data-unsaved className="flex flex-col gap-2">
          <Textarea
            label={t("Edit comment")}
            rows={4}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
          />
          <span className="flex gap-2">
            <Button
              variant="secondary"
              size="sm"
              disabled={busy || !draft.trim()}
              onClick={() =>
                void act({ type: "edit_comment", comment: id, body: draft, inline }, () => setDraft(undefined))
              }
            >
              {t("Save comment")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setDraft(undefined)}>
              {t("Cancel")}
            </Button>
          </span>
        </div>
      ) : (
        <Body session={session} text={comment.body ?? ""} />
      )}
      {given.length > 0 && (
        <div className="flex flex-wrap gap-1 text-xs tabular-nums">
          {given.map(({ content, label, picture, count, mine }) => (
            <button
              key={content}
              type="button"
              aria-label={`${t(label)} ${count}`}
              aria-pressed={mine}
              disabled={idle || !can(shown, "reactions")}
              className={cn(
                "flex h-6 items-center gap-1 rounded-full border px-2",
                mine ? "border-accent/60 bg-accent/12" : "border-border",
              )}
              onClick={() => react(content, mine)}
            >
              <span aria-hidden>{picture}</span>
              {count}
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
