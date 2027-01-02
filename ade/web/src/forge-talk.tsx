// What was said on a pull request: the comments and review threads as cards with their reactions, editors and replies,
// in the Summary tab and in the Timeline tab, where they stand among the commits and reviews. Ported from T3 Code
// (PullRequestSummaryTab.tsx, PullRequestTimelineTab.tsx and PullRequestReactions.tsx at 60c5cdd4). Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Menu, MenuCheckboxItem, MenuContent, MenuGroup, MenuItem, MenuLabel, MenuTrigger } from "@rokartur/ui/menu";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { useEditDraft, usePrivateTo } from "./forge-drafts";
import type { ForgeEvent, ForgeItem } from "./forge-ipc";
import { isWeb } from "./forge-model";
import { turnOrder, useNewestFirst } from "./forge-order";
import {
  can,
  conversations,
  filtered,
  issueSentence,
  itemOf,
  moment,
  saidQuote,
  threadPrompt,
  type GhComment,
  type IssueEvent,
  type Said,
} from "./forge-panel-model";
import {
  ago,
  Face,
  GlyphButton,
  LineField,
  pictureOf,
  Section,
  SmallButton,
  StaleEdit,
  type Shown,
} from "./forge-panel-parts";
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

function OrderButton() {
  const t = useTranslation();
  const newest = useNewestFirst();
  return (
    <SmallButton icon={newest ? "sort-descending" : "sort-ascending"} onClick={turnOrder}>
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
  const [open, setOpen] = useState(true);
  const newest = useNewestFirst();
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
          aria-label={t("Filter comments")}
          render={
            <SmallButton icon="funnel">{hidden > 0 ? t("{count} hidden", { count: hidden }) : t("Filter")}</SmallButton>
          }
        />
        <MenuContent align="end">
          <MenuGroup>
            <MenuLabel>{t("Show")}</MenuLabel>
            <MenuCheckboxItem
              value="bots"
              checked={shows.bots}
              onCheckedChange={(bots) => setShows({ ...shows, bots })}
            >
              {t("Bot comments")}
            </MenuCheckboxItem>
            <MenuCheckboxItem
              value="resolved"
              checked={shows.resolved}
              onCheckedChange={(resolved) => setShows({ ...shows, resolved })}
            >
              {t("Resolved or dismissed")}
            </MenuCheckboxItem>
          </MenuGroup>
        </MenuContent>
      </Menu>
      <OrderButton />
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
export function TimelineLine({ shown }: { shown: ForgeItem }) {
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
      <OrderButton />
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

export function Timeline(
  props: Shown & {
    /** Opens the diff of one commit, where its host gives it. */
    openCommit?: (oid: string) => void;
  },
) {
  const { shown, openCommit } = props;
  const t = useTranslation();
  const newest = useNewestFirst();
  const [many, setMany] = useState(3 * PAGE);
  type Entry = { key: string; at: number; icon: IconName; login?: string; row: ReactNode };
  const events = shown.timeline
    .filter((event) => event.kind !== "comment")
    .map((event, at): Entry => ({
      key: `event-${at}`,
      at: moment(event.at),
      icon: eventWords(event)[1],
      login: event.kind === "review" || event.kind === "commit" ? event.author : "",
      row: <Event session={props.session} event={event} openCommit={openCommit} />,
    }));
  const talk = conversations(itemOf(shown)).map((said): Entry => ({
    key: said.key,
    at: said.at,
    icon: "message-circle",
    login: (said.type === "comment" ? said.comment : said.thread.comments?.nodes?.[0])?.author?.login,
    row: <Card {...props} said={said} />,
  }));
  const entries = [...events, ...talk].sort((a, b) => a.at - b.at);
  if (newest) entries.reverse();
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="max-w-3xl px-4 pt-3 pb-12">
        <CommentsError shown={shown} />
        <ol aria-label={t("Timeline")} className="forge-timeline">
          {entries.slice(0, many).map(({ key, icon, login, row }) => (
            <li key={key}>
              {login ? (
                <Face login={login} size={28} picture={pictureOf(props, login)} className="forge-timeline-mark" />
              ) : (
                <span aria-hidden className="forge-timeline-mark bg-background">
                  <Icon name={icon} className="size-3.5" />
                </span>
              )}
              {row}
            </li>
          ))}
        </ol>
        <MoreRows left={entries.length - many} more={() => setMany(many + PAGE)} />
      </div>
    </div>
  );
}

function Event({
  session,
  event,
  openCommit,
}: {
  session: string;
  event: ForgeEvent;
  openCommit?: (oid: string) => void;
}) {
  const t = useTranslation();
  const at = moment(event.at);
  const when = at > 0 && (
    <time dateTime={event.at} title={event.at.replace("T", " ").replace("Z", "")} className="flex-none text-muted">
      {ago(at, t)}
    </time>
  );
  if (event.kind === "commit") {
    const lines = (
      <>
        <span className="block truncate text-xs font-semibold group-hover/commit:text-accent">
          {event.text || t("Untitled commit")}
        </span>
        <span className="mt-1 flex items-center gap-2 text-[10px] leading-4 text-muted">
          <span className="font-mono">{event.id.slice(0, 7)}</span>
          {when}
        </span>
      </>
    );
    if (!openCommit) return <div>{lines}</div>;
    return (
      <button
        type="button"
        aria-label={t("View commit {sha}", { sha: event.id.slice(0, 7) })}
        className="group/commit block w-full min-w-0 rounded-sm text-left"
        onClick={() => openCommit(event.id)}
      >
        {lines}
      </button>
    );
  }
  return (
    <>
      <div className="flex min-h-7 items-center gap-1 text-xs">
        {event.author && <span className="font-medium">{event.author}</span>}
        <span className="text-secondary">{t(eventWords(event)[0])}</span>
        <span className="flex-1" />
        {when}
      </div>
      {event.text && (
        <div className="rounded-control border border-border/60 px-3 py-2">
          <Body session={session} text={event.text} />
        </div>
      )}
    </>
  );
}

const CARD = "overflow-hidden rounded-panel border border-border bg-surface";
function Card({ said, ...props }: Shown & { said: Said }) {
  if (said.type === "thread") return <Thread {...props} said={said} />;
  return (
    <div className={CARD}>
      <Comment {...props} comment={said.comment} tools={<AddToChat {...props} said={said} />} />
    </div>
  );
}

const TOOL = "h-6 min-h-6 px-1.5 text-xs text-muted hover:text-foreground";

/** Quotes what was said in the composer, for the user to write their own words under. */
function AddToChat({ shown, number, handOff, said }: Shown & { said: Said }) {
  const t = useTranslation();
  if (!handOff) return null;
  return (
    <Button variant="ghost" size="sm" className={TOOL} onClick={() => handOff(saidQuote(shown, number, said))}>
      {t("Add to chat")}
    </Button>
  );
}

/** What was said and done on an issue, as it happened. */
export function Activity({ follow, ...props }: Shown & { follow: (url: string) => void }) {
  const { comments = [], events = [] } = itemOf(props.shown);
  const t = useTranslation();
  const entries = [
    ...comments.map((comment, at) => ({
      key: comment.id ?? `comment-${at}`,
      at: moment(comment.createdAt),
      row: (
        <div className={CARD}>
          <Comment {...props} comment={comment} />
        </div>
      ),
    })),
    ...events.map((event) => ({
      key: event.id,
      at: moment(event.createdAt),
      row: <IssueEventLine {...props} event={event} follow={follow} />,
    })),
  ].sort((a, b) => a.at - b.at);
  return (
    <ul aria-label={t("Activity")} className="flex flex-col gap-3">
      {entries.map(({ key, row }) => (
        <li key={key}>{row}</li>
      ))}
    </ul>
  );
}

function IssueEventLine({ event, follow, ...panel }: Shown & { event: IssueEvent; follow: (url: string) => void }) {
  const t = useTranslation();
  const [sentence, detail] = issueSentence(event);
  const { source } = event;
  const login = event.actor?.login ?? "ghost";
  // The words around the detail, which is a link where it names a page.
  const [before, after = ""] = t(sentence).split("{detail}");
  return (
    <p className="flex flex-wrap items-center gap-x-1.5 px-1 text-xs text-muted">
      <Face login={login} size={16} picture={pictureOf(panel, login)} />
      <span className="font-medium text-foreground">{login}</span>
      <span>
        {before}
        {source ? (
          <button
            type="button"
            title={source.title}
            className="rounded-sm underline underline-offset-2 hover:text-foreground"
            onClick={() => follow(source.url)}
          >
            {detail}
          </button>
        ) : (
          // A reason is one of the app's words; a label or a title is not.
          <>{event.kind === "closed" ? t(detail) : detail}</>
        )}
        {after}
      </span>
      <time dateTime={event.createdAt}>{ago(moment(event.createdAt), t)}</time>
    </p>
  );
}

function Thread({ said, ...props }: Shown & { said: Said & { type: "thread" } }) {
  const { shown, number, busy, act, handOff } = props;
  const { thread } = said;
  const t = useTranslation();
  const resolved = thread.isResolved;
  return (
    <div className={cn(CARD, "flex flex-col", resolved && "opacity-60")}>
      <div className="flex items-center gap-2 border-b border-border/60 bg-foreground/2 px-3 py-1.5 text-xs text-muted">
        <Icon name={thread.path ? "file-code" : "check"} className="size-3.5" />
        <span className={cn("min-w-0 flex-1 truncate", thread.path && "font-mono")}>
          {thread.line ? `${thread.path}:${thread.line}` : thread.path || t("Task")}
        </span>
        {!resolved && handOff && (
          <Button
            variant="ghost"
            size="sm"
            className={TOOL}
            onClick={() => handOff(threadPrompt(shown, number, thread))}
          >
            <Icon name="hammer" className="size-3" />
            {t("Fix")}
          </Button>
        )}
        <AddToChat {...props} said={said} />
        {can(shown, "resolve") ? (
          <Button
            variant="ghost"
            size="sm"
            className={TOOL}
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
            label={thread.path ? t("Reply on {path}", { path: thread.path }) : t("Reply")}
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
  scope,
  page,
  comment,
  inline = false,
  tools,
  shown,
  busy,
  act,
}: Shown & { comment: GhComment; inline?: boolean; tools?: ReactNode }) {
  const t = useTranslation();
  const { id } = comment;
  const { draft, stale, begin, change, close } = useEditDraft(
    page,
    `comment ${id}`,
    comment.body ?? "",
    usePrivateTo(session),
  );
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
        <Face login={login} size={18} picture={pictureOf({ scope, shown }, login)} />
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
        {tools}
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
              <GlyphButton icon="pencil" label={t("Edit")} disabled={idle} onClick={begin} />
            )
          : isWeb(url) && (
              <GlyphButton icon="pencil" label={t("Edit on the host")} onClick={() => void openLink(session, url)} />
            )}
      </div>
      {draft !== undefined && id ? (
        <div className="flex flex-col gap-2">
          {stale && <StaleEdit load={begin} />}
          <Textarea label={t("Edit comment")} rows={4} value={draft} onChange={(event) => change(event.target.value)} />
          <span className="flex gap-2">
            <Button
              variant="secondary"
              size="sm"
              disabled={busy || !draft.trim()}
              onClick={() => void act({ type: "edit_comment", comment: id, body: draft, inline }, close)}
            >
              {t("Save comment")}
            </Button>
            <Button variant="ghost" size="sm" onClick={close}>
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
                "flex h-6 items-center gap-1 rounded-md press px-2 enabled:hover:bg-hover",
                mine ? "bg-accent-subtle text-accent-ink" : "bg-selected",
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
