import { publishHosts } from "./forge-offers";
// Git actions for a session's checkout (T3-123, T3-125): initialise, commit the chosen files, push, pull, a new
// branch, publish a local repository and open a pull request. Rust decides what needs a question first (a commit or
// push on the default branch, a publish) and the dialog here asks it; a running push can be cancelled. The row, its
// menu and the commit dialog are T3 Code's (GitActionsControl.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT
// license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import type { IconName } from "../icons";
import { useBackgroundRepeat } from "./background-probe";
import {
  forgeGit,
  forgeGitCancel,
  forgeGitStatus,
  forgeSettings,
  forgeWrite,
  type ForgeGitAction,
  type ForgeGitStatus,
  type ForgeOutcome,
  type Provider,
} from "./forge-ipc";
import { DialogFooter } from "./dialog-footer";
import { CommitFiles } from "./forge-git-files";
import { gitOffers, isWeb, type GitOffer } from "./forge-model";
import { Pick, useConfirmed } from "./forge-parts";
import { Icon } from "./icon";
import { msg, useTranslation, type Translate } from "./internationalization";
import { openLink } from "./ipc";
import { ROW, SPLIT_CHEVRON, SPLIT_PRIMARY, SplitRow } from "./thread-details-section";

const LABELS: Record<GitOffer, string> = {
  init: msg("Initialize Git"),
  commit: msg("Commit"),
  commit_push: msg("Commit & push"),
  commit_branch: msg("Commit on new branch"),
  create_branch: msg("Create branch"),
  push: msg("Push"),
  pull: msg("Pull"),
  publish: msg("Publish repository..."),
  create_pr: msg("Create PR"),
};
const ICONS: Record<GitOffer, IconName> = {
  init: "git-branch",
  commit: "git-commit-horizontal",
  commit_push: "upload",
  commit_branch: "git-branch",
  create_branch: "git-branch",
  push: "upload",
  pull: "download",
  publish: "upload",
  create_pr: "git-pull-request",
};
type Form = "commit" | "commit_branch" | "create_branch" | "publish" | "create_pr";
/** T3 Code's `GIT_ACTION_SUCCESS_VISIBLE_MS`. */
const SAID_MS = 10_000;
const BARE_FOOTER = "mx-0 mt-6 mb-0 border-0 bg-transparent p-0";

/** The tooltip of the row: the branch, how far it is from its upstream, and how much has changed. */
export function gitSummary(status: ForgeGitStatus, t: Translate) {
  if (!status.repo) return t("This folder is not a Git repository.");
  const where = status.detached ? t("Detached at {commit}", { commit: status.head.slice(0, 7) }) : status.branch;
  const apart = [
    status.ahead > 0 && t("{count} ahead", { count: status.ahead }),
    status.behind > 0 && t("{count} behind", { count: status.behind }),
  ];
  const changed =
    status.files.length === 1 ? t("1 changed file") : t("{count} changed files", { count: status.files.length });
  const remote = status.remote ? (status.upstream ? "" : t("not pushed yet")) : t("no remote");
  return [where, ...apart, status.files.length > 0 && changed, remote].filter(Boolean).join(" · ");
}

export function ForgeGitActions({
  session,
  folder,
  visible = true,
}: {
  session: string;
  folder: string;
  visible?: boolean;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const scope = { session };
  const key = ["forge-git", session];
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const state = useConfirmed();
  const generation = useRef(0);
  const messageField = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    setWriting(false);
    return () => {
      generation.current++;
    };
  }, [session, visible]);
  const status = useQuery({
    queryKey: key,
    queryFn: () => forgeGitStatus(scope),
    // A push runs in Rust: look often while it does, so Cancel goes away when it ends.
    refetchInterval: (query) => (query.state.data?.pushing || state.busy ? 1_000 : 15_000),
  });
  const [form, setForm] = useState<Form>();
  const [picked, setPicked] = useState<string[]>();
  const [message, setMessage] = useState("");
  const [branch, setBranch] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [draft, setDraft] = useState(false);
  const [name, setName] = useState("");
  const [isPrivate, setPrivate] = useState(true);
  const [chosenHost, setProvider] = useState<Provider>();
  const destinations = publishHosts(settings.data);
  const provider = destinations.find(([id]) => id === chosenHost)?.[0] ?? destinations[0]?.[0];
  const [writing, setWriting] = useState(false);
  const [url, setUrl] = useState("");
  const [doing, setDoing] = useState<GitOffer>("commit");
  const [said, setSaid] = useState("");
  useEffect(() => {
    if (!state.message) return;
    setSaid(state.message);
    const timer = setTimeout(() => setSaid(""), SAID_MS);
    return () => clearTimeout(timer);
  }, [state.message]);
  const now = status.data;
  const paths = now?.files.map((file) => file.path) ?? [];
  // Every changed file is chosen until the user unticks one; a file that is gone leaves the choice.
  const chosen = (picked ?? paths).filter((path) => paths.includes(path));
  const refresh = () => client.invalidateQueries({ queryKey: key });

  // Auto pull, when Settings turn it on: once as the row appears, fast-forward only, and only a clean checkout.
  // Rust decides for this checkout: the device's choice, or its project's own.
  const autoPull =
    settings.data && (settings.data.auto_pull || Object.values(settings.data.auto_pull_projects).some(Boolean));
  useEffect(() => {
    if (autoPull) void forgeGit({ session }, { type: "auto_pull" }).then(refresh, () => {});
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [autoPull, session]);
  // Then again on the background activity profile's Git fetch interval, while the thread's details stay open and
  // nothing else works on the checkout: never beside a command started here, a push or a turn, and not while the
  // profile pauses.
  useBackgroundRepeat(
    "git_fetch",
    () => forgeGit({ session }, { type: "auto_pull" }).then(refresh),
    Boolean(autoPull),
    () => !state.busy && !state.ask && !form && !writing && !status.data?.pushing,
  );

  // Hiding the controls keeps auto-pull on its existing schedule.
  if (!visible || !now) return null;
  const offers = gitOffers(now);
  const run = (action: ForgeGitAction, after?: (outcome: ForgeOutcome) => void) =>
    state.run(
      (token) => forgeGit(scope, action, token),
      async (outcome) => {
        setUrl(isWeb(outcome.url) ? outcome.url : "");
        after?.(outcome);
        await refresh();
        await Promise.all(
          ["forge", "review-checkouts", "review-snapshot"].map((key) =>
            client.invalidateQueries({ queryKey: [key, session] }),
          ),
        );
      },
    );
  const open = (next: Form) => {
    generation.current++;
    setWriting(false);
    setUrl("");
    setForm(next);
  };
  const close = () => {
    generation.current++;
    setWriting(false);
    setForm(undefined);
  };
  const choose = (offer: GitOffer) => {
    setUrl("");
    setSaid("");
    setDoing(offer);
    if (offer === "init" || offer === "push" || offer === "pull") return void run({ type: offer });
    if (offer === "commit_push") return void commit(offer, paths);
    open(offer);
  };
  const write = async (kind: "commit" | "pull_request", files: string[] = []) => {
    const token = ++generation.current;
    setWriting(true);
    try {
      const written = await forgeWrite(session, kind, files);
      if (generation.current !== token) return;
      if (kind === "commit") setMessage([written.title, written.body].filter(Boolean).join("\n\n"));
      else {
        setTitle(written.title);
        setBody(kind === "pull_request" && body.trim() && !title.trim() ? body : written.body);
      }
      return written;
    } catch (failure) {
      if (generation.current === token) await state.run(() => Promise.reject(failure));
    } finally {
      if (generation.current === token) setWriting(false);
    }
  };
  const done = () => {
    setForm(undefined);
    setMessage("");
    setBranch("");
    setPicked(undefined);
  };
  const createPR = async () => {
    const written = title.trim() ? null : await write("pull_request");
    const summary = title.trim() || written?.title;
    if (!summary) return;
    await run(
      { type: "create_pr", title: summary, body: body.trim() ? body : (written?.body ?? ""), draft, base: "" },
      () => {
        setForm(undefined);
        setTitle("");
        setBody("");
      },
    );
  };
  const commit = async (offer: "commit" | "commit_push" | "commit_branch", files: string[]) => {
    setDoing(offer);
    const written = message.trim() ? null : await write("commit", files);
    const summary = message.trim() || (written && [written.title, written.body].filter(Boolean).join("\n\n"));
    if (!summary) return;
    await run(
      {
        type: "commit",
        message: summary,
        paths: files,
        push: offer === "commit_push",
        branch: offer === "commit_branch" ? branch : "",
      },
      done,
    );
  };
  const locked = state.busy || !!state.ask || writing;
  const working = (locked && !form && !state.ask) || now.pushing;
  const problem = state.error && (
    <p role="alert" className="px-2.5 py-1 text-xs wrap-anywhere whitespace-pre-wrap text-danger">
      {state.error}
    </p>
  );
  return (
    <section aria-label={t("Git actions")}>
      <SplitRow
        end={
          now.pushing ? (
            <Button
              variant="ghost"
              size="sm"
              className="me-1.5 h-6 px-2 text-xs text-danger"
              onClick={() => void forgeGitCancel(scope).then(refresh)}
            >
              {t("Cancel")}
            </Button>
          ) : (
            offers.menu.length > 0 && (
              <DropdownMenuRoot>
                <DropdownMenuTrigger
                  label={t("Git action options")}
                  aria-label={t("Git action options")}
                  disabled={locked}
                  className={SPLIT_CHEVRON}
                >
                  <Icon name="chevron-down" className="size-4" />
                </DropdownMenuTrigger>
                <DropdownMenuPanel
                  className="w-65.5"
                  items={offers.menu.map(({ offer, disabled }) => ({
                    label: t(LABELS[offer]),
                    icon: (
                      <Icon
                        name={offer === "create_pr" && now.provider === "github" ? "github" : ICONS[offer]}
                        className="size-4"
                      />
                    ),
                    disabled,
                    onSelect: () => choose(offer),
                  }))}
                />
              </DropdownMenuRoot>
            )
          )
        }
      >
        {working ? (
          <span role="status" className={SPLIT_PRIMARY}>
            <Icon name="loader-circle" className="size-4 animate-spin text-muted motion-reduce:animate-none" />
            <span className="truncate">
              {now.pushing ? t("Pushing...") : writing ? t("Writing...") : t(LABELS[doing])}
            </span>
          </span>
        ) : said ? (
          <button type="button" className={SPLIT_PRIMARY} title={said} onClick={() => setSaid("")}>
            <Icon name="check" className="size-4 text-success" />
            <span role="status" aria-label={t("Result")} className="truncate">
              {said}
            </span>
          </button>
        ) : (
          <button
            type="button"
            className={SPLIT_PRIMARY}
            title={gitSummary(now, t)}
            disabled={locked}
            onClick={() => choose(offers.primary)}
          >
            <Icon name={ICONS[offers.primary]} className="size-4 text-muted" />
            <span className="truncate">{t(LABELS[offers.primary])}</span>
          </button>
        )}
      </SplitRow>
      {!form && problem}
      {offers.blocked && <p className="px-2.5 py-1 text-xs text-warning">{t(offers.blocked)}</p>}
      {url && (
        <button type="button" className={ROW} onClick={() => void openLink(session, url)}>
          <Icon name="external-link" className="size-4 text-muted" />
          <span className="truncate">{url}</span>
        </button>
      )}
      <Dialog
        open={(form === "commit" || form === "commit_branch") && !state.ask}
        onOpenChange={(next) => !next && close()}
      >
        <DialogPopup initialFocus={() => messageField.current}>
          <DialogHeader
            title={t("Commit changes")}
            description={t("Review and confirm your commit. Leave the message blank to auto-generate one.")}
          />
          <DialogBody>
            <CommitFiles
              session={session}
              folder={folder}
              status={now}
              chosen={chosen}
              pick={setPicked}
              disabled={locked}
            />
            <div className="mt-4 flex flex-col gap-4">
              {form === "commit_branch" && (
                <Input
                  label={t("New branch")}
                  // oxlint-disable-next-line jsx-a11y/no-autofocus -- the button that asks for the name opened it.
                  autoFocus
                  disabled={locked}
                  value={branch}
                  onChange={(event) => setBranch(event.target.value)}
                />
              )}
              <div className="relative">
                <Textarea
                  label={t("Commit message (optional)")}
                  rows={3}
                  ref={messageField}
                  disabled={locked}
                  placeholder={t("Leave empty to auto-generate")}
                  value={message}
                  onChange={(event) => setMessage(event.target.value)}
                />
                <Button
                  variant="ghost"
                  size="sm"
                  className="absolute end-0 -top-1.5 h-6 px-2 text-xs"
                  disabled={locked || chosen.length === 0}
                  onClick={() => void write("commit", chosen)}
                >
                  {writing ? t("Writing...") : t("Write message")}
                </Button>
              </div>
            </div>
            {problem}
            <DialogFooter className={BARE_FOOTER}>
              <Button variant="secondary" size="sm" onClick={close}>
                {t("Cancel")}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                disabled={locked || chosen.length === 0 || (form === "commit_branch" && !branch.trim())}
                onClick={() => (form === "commit_branch" ? void commit(form, chosen) : setForm("commit_branch"))}
              >
                {t("Commit on new branch")}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={locked || chosen.length === 0}
                onClick={() => void commit("commit", chosen)}
              >
                {t("Commit")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <Dialog open={form === "create_branch" && !state.ask} onOpenChange={(next) => !next && close()}>
        <DialogPopup>
          <DialogHeader title={t("Create branch")} />
          <DialogBody>
            <Input
              label={t("New branch")}
              disabled={locked}
              value={branch}
              onChange={(event) => setBranch(event.target.value)}
            />
            {problem}
            <DialogFooter className={BARE_FOOTER}>
              <Button variant="secondary" size="sm" onClick={close}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={locked || !branch.trim()}
                onClick={() => void run({ type: "create_branch", name: branch }, done)}
              >
                {t("Create branch")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <Dialog open={form === "publish" && !state.ask} onOpenChange={(next) => !next && close()}>
        <DialogPopup>
          <DialogHeader title={t("Publish repository")} />
          <DialogBody>
            <div className="flex flex-col gap-4">
              <Pick
                label={t("Host")}
                value={provider ?? ""}
                options={destinations}
                onChange={(next) => setProvider(next as Provider)}
              />
              <Input
                label={t("Repository name")}
                placeholder={t("name or owner/name")}
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
              <label className="flex items-center gap-2">
                <input type="checkbox" checked={isPrivate} onChange={(event) => setPrivate(event.target.checked)} />
                {t("Private")}
              </label>
              {!provider && (
                <span role="status">{t("Enable GitHub or GitLab for publishing in Source control & issues.")}</span>
              )}
            </div>
            {problem}
            <DialogFooter className={BARE_FOOTER}>
              <Button variant="secondary" size="sm" onClick={close}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                size="sm"
                disabled={locked || !provider || !name.trim()}
                onClick={() => provider && void run({ type: "publish", provider, name, private: isPrivate }, done)}
              >
                {t("Publish")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <Dialog open={form === "create_pr" && !state.ask} onOpenChange={(next) => !next && close()}>
        <DialogPopup>
          <DialogHeader title={t("Create pull request")} />
          <DialogBody>
            <div className="flex flex-col gap-4">
              <Input
                label={t("Pull request title")}
                disabled={locked}
                placeholder={t("Leave blank to generate a title")}
                value={title}
                onChange={(event) => setTitle(event.target.value)}
              />
              <Textarea
                label={t("Pull request description")}
                rows={6}
                disabled={locked}
                value={body}
                onChange={(event) => setBody(event.target.value)}
              />
              <span className="flex items-center justify-between gap-2">
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    disabled={locked}
                    checked={draft}
                    onChange={(event) => setDraft(event.target.checked)}
                  />
                  {t("Draft")}
                </label>
                <Button
                  variant="ghost"
                  size="sm"
                  className="h-6 px-2 text-xs"
                  disabled={locked}
                  onClick={() => void write("pull_request")}
                >
                  {writing ? t("Writing...") : now.template ? t("Write from template") : t("Write description")}
                </Button>
              </span>
            </div>
            {problem}
            <DialogFooter className={BARE_FOOTER}>
              <Button variant="secondary" size="sm" onClick={close}>
                {t("Cancel")}
              </Button>
              <Button variant="primary" size="sm" disabled={locked} onClick={() => void createPR()}>
                {t("Create PR")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <AlertDialog open={!!state.ask} onOpenChange={(next) => !next && state.cancel()}>
        {state.ask && (
          <DialogPopup>
            <DialogHeader title={state.ask.title} description={state.ask.detail} />
            <DialogBody>
              <DialogFooter className="mx-0 my-0 border-0 bg-transparent p-0">
                <Button variant="secondary" size="sm" onClick={state.cancel}>
                  {t("Cancel")}
                </Button>
                <Button variant="primary" size="sm" disabled={state.busy} onClick={() => void state.confirm()}>
                  {t("Confirm")}
                </Button>
              </DialogFooter>
            </DialogBody>
          </DialogPopup>
        )}
      </AlertDialog>
    </section>
  );
}
