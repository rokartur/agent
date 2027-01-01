import { publishHosts } from "./forge-offers";
// Git actions for a session's checkout (T3-123, T3-125): initialise, commit the chosen files, push, pull, a new
// branch, publish a local repository and open a pull request. Rust decides what needs a question first (a commit or
// push on the default branch, a publish) and the bar here asks it; a running push can be cancelled.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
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
import { gitOffers, isWeb, type GitOffer } from "./forge-model";
import { ConfirmBar, Pick, useConfirmed } from "./forge-parts";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

const LABELS: Record<GitOffer, string> = {
  init: "Initialize Git",
  commit: "Commit",
  commit_push: "Commit & push",
  commit_branch: "Commit on new branch",
  create_branch: "Create branch",
  push: "Push",
  pull: "Pull",
  publish: "Publish repository...",
  create_pr: "Create PR",
  cancel: "Cancel",
};
type Form = "commit" | "commit_push" | "commit_branch" | "create_branch" | "publish" | "create_pr";
const FORMS: GitOffer[] = ["commit", "commit_push", "commit_branch", "create_branch", "publish", "create_pr"];

/** The line under the buttons: the branch, how far it is from its upstream, and how much has changed. */
export function gitSummary(status: ForgeGitStatus) {
  if (!status.repo) return "This folder is not a Git repository.";
  const where = status.detached ? `Detached at ${status.head.slice(0, 7)}` : status.branch;
  const apart = [status.ahead > 0 && `${status.ahead} ahead`, status.behind > 0 && `${status.behind} behind`];
  const changed = `${status.files.length} changed file${status.files.length === 1 ? "" : "s"}`;
  const remote = status.remote ? (status.upstream ? "" : "not pushed yet") : "no remote";
  return [where, ...apart, status.files.length > 0 && changed, remote].filter(Boolean).join(" · ");
}

export function ForgeGitActions({ session, visible = true }: { session: string; visible?: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const scope = { session };
  const key = ["forge-git", session];
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const state = useConfirmed();
  const generation = useRef(0);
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
  const offers = gitOffers(now, chosen.length);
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
  const choose = (offer: GitOffer) => {
    generation.current++;
    setWriting(false);
    setUrl("");
    if (offer === "cancel") return void forgeGitCancel(scope).then(refresh);
    if (offer === "init") return void run({ type: "init" });
    if (offer === "push") return void run({ type: "push" });
    if (offer === "pull") return void run({ type: "pull" });
    if (FORMS.includes(offer)) setForm(form === offer ? undefined : (offer as Form));
  };
  const write = async (kind: "commit" | "pull_request") => {
    const token = ++generation.current;
    setWriting(true);
    try {
      const written = await forgeWrite(session, kind, kind === "commit" ? chosen : []);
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
  const commit = async () => {
    const written = message.trim() ? null : await write("commit");
    const summary = message.trim() || (written && [written.title, written.body].filter(Boolean).join("\n\n"));
    if (!summary) return;
    await run(
      {
        type: "commit",
        message: summary,
        paths: chosen,
        push: form === "commit_push",
        branch: form === "commit_branch" ? branch : "",
      },
      done,
    );
  };
  const locked = state.busy || !!state.ask || writing;
  const committing = form === "commit" || form === "commit_push" || form === "commit_branch";
  return (
    <section aria-label={t("Git actions")} className="flex flex-col gap-2 text-sm">
      <div className="flex flex-wrap items-center gap-2">
        {offers.actions.map((offer) => (
          <Button
            key={offer}
            variant={LABELS[offer] === offers.primary ? "secondary" : "ghost"}
            size="sm"
            aria-expanded={FORMS.includes(offer) ? form === offer : undefined}
            disabled={locked && offer !== "cancel"}
            onClick={() => choose(offer)}
          >
            {t(LABELS[offer])}
          </Button>
        ))}
        <span role="status" aria-label="Checkout" className="min-w-0 flex-1 truncate text-xs text-secondary">
          {gitSummary(now)}
        </span>
      </div>
      {(offers.blocked || now.warning) && <p className="text-xs text-warning">{offers.blocked || now.warning}</p>}
      {committing && (
        <div
          role="group"
          aria-label={t("Commit")}
          className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3"
        >
          <ul aria-label={t("Files to commit")} className="flex max-h-40 flex-col overflow-y-auto">
            {now.files.map((file) => (
              <li key={file.path}>
                <label className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    disabled={locked}
                    checked={chosen.includes(file.path)}
                    onChange={(event) =>
                      setPicked(
                        event.target.checked ? [...chosen, file.path] : chosen.filter((path) => path !== file.path),
                      )
                    }
                  />
                  <span className="w-6 text-xs text-secondary">{file.status}</span>
                  <span className="truncate">{file.path}</span>
                </label>
              </li>
            ))}
          </ul>
          {form === "commit_branch" && (
            <Input
              label={t("New branch")}
              disabled={locked}
              value={branch}
              onChange={(event) => setBranch(event.target.value)}
            />
          )}
          <Textarea
            label={t("Commit message")}
            rows={3}
            disabled={locked}
            placeholder={t("Leave blank to generate a commit message")}
            value={message}
            onChange={(event) => setMessage(event.target.value)}
          />
          <span className="flex gap-2">
            <Button
              variant="secondary"
              disabled={locked || chosen.length === 0 || (form === "commit_branch" && !branch.trim())}
              onClick={() => void commit()}
            >
              {t(LABELS[form])}
            </Button>
            <Button variant="ghost" disabled={locked || chosen.length === 0} onClick={() => void write("commit")}>
              {writing ? "Writing..." : "Write message"}
            </Button>
            <Button
              variant="ghost"
              disabled={state.busy || !!state.ask}
              onClick={() => {
                generation.current++;
                setForm(undefined);
                setWriting(false);
              }}
            >
              {t("Close")}
            </Button>
          </span>
        </div>
      )}
      {form === "create_branch" && (
        <div role="group" aria-label={t("Create branch")} className="flex gap-2">
          <Input
            label={t("New branch")}
            disabled={locked}
            value={branch}
            onChange={(event) => setBranch(event.target.value)}
            className="flex-1"
          />
          <Button
            variant="secondary"
            disabled={state.busy || !branch.trim()}
            onClick={() => void run({ type: "create_branch", name: branch }, done)}
          >
            {t("Create branch")}
          </Button>
        </div>
      )}
      {form === "publish" && (
        <div role="group" aria-label={t("Publish repository")} className="flex flex-wrap items-center gap-2">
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
            className="flex-1"
          />
          <label className="flex items-center gap-1">
            <input type="checkbox" checked={isPrivate} onChange={(event) => setPrivate(event.target.checked)} />
            {t("Private")}
          </label>
          <Button
            variant="secondary"
            disabled={state.busy || !provider || !name.trim()}
            onClick={() => provider && void run({ type: "publish", provider, name, private: isPrivate }, done)}
          >
            {t("Publish")}
          </Button>
          {!provider && (
            <span role="status">{t("Enable GitHub or GitLab for publishing in Source control & issues.")}</span>
          )}
        </div>
      )}
      {form === "create_pr" && (
        <div
          role="group"
          aria-label={t("Create pull request")}
          className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3"
        >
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
          <span className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-1">
              <input
                type="checkbox"
                disabled={locked}
                checked={draft}
                onChange={(event) => setDraft(event.target.checked)}
              />
              {t("Draft")}
            </label>
            <Button variant="secondary" disabled={locked} onClick={() => void createPR()}>
              {t("Create PR")}
            </Button>
            <Button variant="ghost" disabled={locked} onClick={() => void write("pull_request")}>
              {writing ? "Writing..." : now.template ? "Write from template" : "Write description"}
            </Button>
            <Button
              variant="ghost"
              disabled={state.busy || !!state.ask}
              onClick={() => {
                generation.current++;
                setForm(undefined);
                setWriting(false);
              }}
            >
              {t("Close")}
            </Button>
          </span>
        </div>
      )}
      <ConfirmBar state={state} />
      {url && (
        <button
          className="self-start rounded-sm text-xs text-accent-ink underline"
          onClick={() => void openLink(session, url)}
        >
          {url}
        </button>
      )}
    </section>
  );
}
