import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { cn } from "cn";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { notify } from "./add-project-toasts";
import { ChoiceSelect } from "./choice-select";
import { createPressGuard } from "./composer-mouse";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { DECLINE } from "./question";
import { acceptPastedKey, variableName, type SecretField, type SecretRequest } from "./secret-request";

const PRIVACY = msg(
  "The value goes to a private file on this computer for about 24 hours. The agent's commands can read the file. It is never saved in the conversation.",
);
const REFERENCE = "reference";

/** The agent's request for a secret, at its row of the thread, as T3 Code's SecretRequestCard. The fields are
 * uncontrolled: React would write a controlled one's value into the page as an attribute, and nothing typed here may
 * outlive the card. */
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
  // The card may open under a double click whose first press answered the request before it.
  const [presses] = useState(createPressGuard);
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
  const input = (field: SecretField) => (
    <SecretInput
      key={field.name}
      field={field}
      hideLabel={request.single}
      prefix={request.single ? variableName(request.label) : ""}
      disabled={busy}
      invalid={!!error}
      describedBy={described}
      onInput={(value) => mark(field.name, value)}
      node={(node) => {
        if (node) nodes.current.set(field.name, node);
        else nodes.current.delete(field.name);
      }}
    />
  );

  return (
    <form
      data-consent=""
      data-secret-request=""
      data-find-ignore=""
      autoComplete="off"
      aria-label={request.label}
      onSubmit={submit}
      onMouseDownCapture={(event) => presses.press(event.detail, "card")}
      onClickCapture={(event) => {
        if (!presses.isStale(event.detail, "card")) return;
        event.preventDefault();
        event.stopPropagation();
      }}
      className="my-1.5 flex min-w-0 flex-col rounded-panel border border-border/60 bg-surface-raised p-1"
    >
      <div className="flex min-h-9 min-w-0 items-center gap-2 px-2.5 py-1.5">
        <Icon name="key-round" className="size-4 shrink-0 text-warning" />
        <strong dir="auto" className="min-w-0 flex-1 truncate text-sm font-medium" title={request.label}>
          {request.label}
        </strong>
        <span id={`${id}-privacy`} className="sr-only">
          {t(PRIVACY)}
        </span>
        <Popover openOnHover>
          <PopoverTrigger
            type="button"
            aria-describedby={`${id}-privacy`}
            className="-mx-1 flex min-h-6 max-w-3/5 items-center gap-1.5 px-1 text-xs text-muted hover:text-foreground"
          >
            <Icon name="mode-auto" className="size-3.5 shrink-0" />
            <span className="truncate">{t("Agent access for 24h")}</span>
          </PopoverTrigger>
          <PopoverContent side="top" align="end" className="max-w-64 p-3">
            <p dir="auto" className="text-sm font-medium wrap-anywhere">
              {request.label}
            </p>
            <p className="text-xs text-secondary">{t(PRIVACY)}</p>
          </PopoverContent>
        </Popover>
      </div>
      <div className="flex min-w-0 flex-col gap-2.5 rounded-control border border-border bg-background px-2.5 pt-2 pb-2.5">
        {(reason || request.url) && (
          <p dir="auto" className="min-w-0 px-1 text-sm whitespace-pre-line text-secondary select-text wrap-anywhere">
            {reason}{" "}
            {request.url && (
              <a
                href={request.url}
                title={request.url}
                className="inline-flex items-center gap-0.5 font-medium text-foreground underline underline-offset-4"
                onClick={(event) => {
                  event.preventDefault();
                  // The thread opens a link pressed in it as well.
                  event.stopPropagation();
                  void openLink(session, request.url).catch(() =>
                    notify({ type: "warning", title: t("Could not open this link.") }),
                  );
                }}
              >
                {new URL(request.url).host}
                <Icon name="arrow-up-right" className="size-3.5" />
              </a>
            )}
          </p>
        )}
        {!request.single && <div className="flex min-w-0 flex-col gap-2">{fields.map(input)}</div>}
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {request.references && (
            <ChoiceSelect
              label={t("{label} source", { label: request.label })}
              value={reference ? REFERENCE : "value"}
              options={[
                { value: "value", label: t("Value") },
                { value: REFERENCE, label: "1Password" },
              ]}
              disabled={busy}
              small
              onChange={(source) => {
                setReference(source === REFERENCE);
                setFilled({});
                setError("");
              }}
            />
          )}
          {request.single && <div className="min-w-40 flex-1">{fields.map(input)}</div>}
          <div className="ms-auto flex max-w-full flex-wrap items-center justify-end gap-1">
            <Button type="submit" size="sm" variant="primary" disabled={busy || !ready}>
              {busy ? t("Saving…") : t("Save securely")}
            </Button>
            <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={() => void send(false)}>
              {t("Decline")}
            </Button>
          </div>
        </div>
        {error && (
          <p id={`${id}-error`} role="alert" className="px-1 text-xs text-danger wrap-anywhere">
            {error}
          </p>
        )}
      </div>
    </form>
  );
}

/** A labelled field for a secret, or for the name of one, that no password manager offers to keep. */
export function SecretInput({
  field,
  hideLabel,
  prefix,
  disabled,
  invalid,
  describedBy,
  onInput,
  node,
}: {
  field: SecretField;
  hideLabel: boolean;
  /** The variable the value goes to, before the field. */
  prefix: string;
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
        {field.optional && ` ${t("(optional)")}`}
      </label>
      <div
        data-focus-frame=""
        className="flex items-center gap-1 rounded-control border border-border bg-background pe-1"
      >
        {prefix && (
          <span
            aria-hidden="true"
            className="ms-2.5 min-w-0 max-w-1/2 shrink-0 truncate border-e border-border pe-3 font-mono text-sm text-muted"
          >
            {prefix}
          </span>
        )}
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
          className="min-w-0 flex-1 bg-transparent px-2.5 py-1 font-mono text-sm outline-none"
        />
        {field.secret && (
          <Button
            type="button"
            variant="ghost"
            size="icon-xs"
            aria-label={t("Show {label}", { label: field.label })}
            aria-pressed={revealed}
            disabled={disabled}
            // The caret stays in the field.
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => setRevealed(!revealed)}
          >
            <Icon name={revealed ? "eye-off" : "eye"} />
          </Button>
        )}
      </div>
    </div>
  );
}
