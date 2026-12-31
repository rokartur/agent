import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { notify } from "./add-project-toasts";
import { ActivityPill } from "./activity-pill";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { DECLINE } from "./question";
import { acceptPastedKey, type SecretField, type SecretRequest } from "./secret-request";

const PRIVACY =
  "The value goes to a private file on this computer for about 24 hours. The agent's commands can read the file. " +
  "It is never saved in the conversation.";
const REFERENCE = "reference";

/** The agent's request for a secret. The fields are uncontrolled: React would write a controlled one's value into the
 * page as an attribute, and nothing typed here may outlive the card. */
export function SecretRequestCard({
  session,
  reason,
  request,
  onReply,
}: {
  session: string;
  reason: string;
  request: SecretRequest;
  onReply: (value: unknown) => Promise<unknown>;
}) {
  const t = useTranslation();
  const id = useId();
  const nodes = useRef(new Map<string, HTMLInputElement>());
  const [filled, setFilled] = useState<Record<string, boolean>>({});
  const [reference, setReference] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const sending = useRef(false);
  const fields: SecretField[] = reference
    ? [{ name: REFERENCE, label: request.label, placeholder: "op://vault/item/field", secret: false, optional: false }]
    : request.fields;
  const ready =
    fields.every((field) => field.optional || filled[field.name]) && fields.some((field) => filled[field.name]);
  const mark = (name: string, value: string) => {
    setError("");
    setFilled((filled) => ({ ...filled, [name]: value.length > 0 }));
  };

  useEffect(() => {
    if (reference) return;
    return acceptPastedKey(session, (value) => {
      const empty = request.fields.find((field) => field.secret && !nodes.current.get(field.name)?.value);
      const node = empty && nodes.current.get(empty.name);
      if (!node || sending.current) return false;
      node.value = value;
      setError("");
      setFilled((filled) => ({ ...filled, [empty.name]: true }));
      node.focus();
      return true;
    });
  }, [session, request, reference]);

  const send = async (accept: boolean) => {
    if (sending.current || (accept && !ready)) return;
    const typed = fields.map((field) => [field.name, nodes.current.get(field.name)?.value ?? ""] as const);
    sending.current = true;
    setBusy(true);
    setError("");
    // An emptied field gives no password manager a login to offer to save; a failure puts the values back.
    for (const [name] of typed) nodes.current.get(name)!.value = "";
    const content = Object.fromEntries(typed.filter(([, value]) => value));
    try {
      await onReply(accept ? { action: "accept", content } : DECLINE);
    } catch (reason) {
      for (const [name, value] of typed) {
        const node = nodes.current.get(name);
        if (node) node.value = value;
      }
      const said = String(reason);
      setError(typed.some(([, value]) => value && said.includes(value)) ? t("The value was not saved.") : said);
      sending.current = false;
      setBusy(false);
    }
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    void send(true);
  };
  const described = [`${id}-privacy`, ...(error ? [`${id}-error`] : [])].join(" ");

  return (
    <form
      data-consent=""
      data-secret-request=""
      autoComplete="off"
      aria-label={request.label}
      onSubmit={submit}
      className="mx-auto flex max-w-full shrink-0 flex-col"
    >
      <ActivityPill icon="eye-off" label={t("Waiting for a secret")} fixed wide>
        <div className="flex min-w-0 flex-col gap-2 px-1 text-[13px]/5">
          <strong className="font-medium wrap-anywhere">
            <bdi>{request.label}</bdi>
          </strong>
          <p className="whitespace-pre-line text-secondary select-text wrap-anywhere">{reason}</p>
          {request.url && (
            <a
              href={request.url}
              title={request.url}
              className="self-start text-primary underline wrap-anywhere"
              onClick={(event) => {
                event.preventDefault();
                void openLink(session, request.url).catch(() =>
                  notify({ type: "warning", title: t("Could not open this link.") }),
                );
              }}
            >
              {t("Open {host}", { host: new URL(request.url).host })}
            </a>
          )}
          {fields.map((field) => (
            <SecretInput
              key={field.name}
              field={field}
              hideLabel={request.single}
              disabled={busy}
              invalid={!!error}
              describedBy={described}
              onInput={(value) => mark(field.name, value)}
              node={(node) => {
                if (node) nodes.current.set(field.name, node);
                else nodes.current.delete(field.name);
              }}
            />
          ))}
          <p id={`${id}-privacy`} className="text-xs text-secondary">
            {PRIVACY}
          </p>
          {error && (
            <p id={`${id}-error`} role="alert" className="text-xs text-danger">
              {error}
            </p>
          )}
          <div className="flex flex-wrap items-center justify-end gap-1.5">
            {request.references && (
              <Button
                type="button"
                size="sm"
                variant="ghost"
                className="me-auto"
                disabled={busy}
                onClick={() => {
                  setReference(!reference);
                  setFilled({});
                  setError("");
                }}
              >
                {reference ? "Enter the value" : "Use 1Password"}
              </Button>
            )}
            <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => void send(false)}>
              {t("Decline")}
            </Button>
            <Button type="submit" size="sm" variant="primary" disabled={busy || !ready}>
              {busy ? t("Saving…") : t("Save securely")}
            </Button>
          </div>
        </div>
      </ActivityPill>
    </form>
  );
}

function SecretInput({
  field,
  hideLabel,
  disabled,
  invalid,
  describedBy,
  onInput,
  node,
}: {
  field: SecretField;
  hideLabel: boolean;
  disabled: boolean;
  invalid: boolean;
  describedBy: string;
  onInput: (value: string) => void;
  node: (node: HTMLInputElement | null) => void;
}) {
  const t = useTranslation();
  const id = useId();
  const [revealed, setRevealed] = useState(false);
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <label htmlFor={id} className={cn("text-xs font-medium text-secondary", hideLabel && "sr-only")}>
        {field.label}
        {field.optional && " (optional)"}
      </label>
      <div data-focus-frame="" className="flex items-center gap-1 rounded-md border border-border bg-background pe-1">
        <input
          id={id}
          ref={node}
          type={field.secret && !revealed ? "password" : "text"}
          autoComplete="off"
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
          data-1p-ignore=""
          data-lpignore="true"
          data-bwignore=""
          placeholder={field.placeholder}
          disabled={disabled}
          aria-invalid={invalid || undefined}
          aria-describedby={describedBy}
          onChange={(event) => onInput(event.currentTarget.value)}
          className="min-w-0 flex-1 bg-transparent px-2.5 py-1.5 font-mono text-sm outline-none"
        />
        {field.secret && (
          <button
            type="button"
            aria-label={t("Show {label}", { label: field.label })}
            aria-pressed={revealed}
            disabled={disabled}
            // The caret stays in the field.
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => setRevealed(!revealed)}
            className="rounded p-1 text-secondary hover:text-foreground"
          >
            <Icon name={revealed ? "eye-off" : "eye"} />
          </button>
        )}
      </div>
    </div>
  );
}
