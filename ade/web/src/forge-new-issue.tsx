// The form that files an issue: on the desktop's issues page and on a paired device that may write to the host.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { forgeIssueCreate, forgeIssueTemplates, type ForgeScope } from "./forge-ipc";
import { isWeb } from "./forge-model";
import { Pick } from "./forge-parts";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

/** A new issue on the host, from one of the repository's templates when it has them. */
export function NewIssue({ scope, session, done }: { scope: ForgeScope; session: string; done: () => void }) {
  const t = useTranslation();
  const templates = useQuery({
    queryKey: ["forge-issue-templates", scope],
    queryFn: () => forgeIssueTemplates(scope),
  });
  const [template, setTemplate] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [labels, setLabels] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [made, setMade] = useState("");
  const file = async () => {
    setBusy(true);
    try {
      const outcome = await forgeIssueCreate(scope, { title, body, labels });
      setError("");
      setMade(outcome.url || outcome.message);
      setTitle("");
      setBody("");
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  return (
    <div
      role="group"
      aria-label={t("New issue")}
      data-unsaved={title || body ? true : undefined}
      className="flex flex-none flex-col gap-2 rounded-panel border border-border bg-surface p-3"
    >
      {(templates.data?.length ?? 0) > 0 && (
        <Pick
          label={t("Template")}
          value={template}
          options={[["", "Blank issue"], ...(templates.data ?? []).map((each) => each.name)]}
          onChange={(name) => {
            setTemplate(name);
            const picked = templates.data?.find((each) => each.name === name);
            setTitle(picked?.title ?? "");
            setBody(picked?.body ?? "");
            setLabels(picked?.labels ?? []);
          }}
        />
      )}
      <Input label={t("Issue title")} value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea
        label={t("Issue description")}
        rows={6}
        value={body}
        onChange={(event) => setBody(event.target.value)}
      />
      {labels.length > 0 && <p className="text-xs text-secondary">{`Labels: ${labels.join(", ")}`}</p>}
      {error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {error}
        </p>
      )}
      {made && (
        <p role="status" className="text-sm text-secondary">
          {isWeb(made) ? (
            <button
              className="rounded-sm text-accent-ink underline"
              onClick={() => void openLink(session, made)}
            >{`Filed: ${made}`}</button>
          ) : (
            made
          )}
        </p>
      )}
      <span className="flex gap-2">
        <Button variant="secondary" disabled={busy || !title.trim()} onClick={() => void file()}>
          {t("File issue")}
        </Button>
        <Button variant="ghost" onClick={done}>
          {made ? t("Close") : t("Cancel")}
        </Button>
      </span>
    </div>
  );
}
