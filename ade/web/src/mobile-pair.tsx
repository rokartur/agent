// Pairing this device with the computer that serves the page (MOB-01). The code from the computer's link or QR code
// is sent once, only after the user confirms it here, under a name for the device that says nothing about the person.
// The computer decides what the device may do; this screen shows what it granted and what it did not.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { cn } from "cn";
import { useId, useState, type FormEvent } from "react";
import { Icon } from "./icon";
import { SECURITY_NOTES, deviceLabel, parsePairingInput, securityOf } from "./mobile-pairing";
import { useRuntime } from "./mobile-runtime";
import {
  DIAGNOSTICS,
  FILES,
  OPERATE,
  READ,
  SCOPE_TITLES,
  SOURCE_CONTROL,
  TERMINAL,
  offers,
  type Me,
  type Unpaired,
} from "./mobile-transport";

/** What each scope lets this device do: T3 Code's names, as the computer's pairing dialog shows them. */
export const SCOPE_TEXT: Record<string, { title: string; detail: string }> = {
  [READ]: { title: SCOPE_TITLES[READ]!, detail: "Sessions and their conversations, projects and pull requests." },
  [OPERATE]: {
    title: SCOPE_TITLES[OPERATE]!,
    detail: "Send messages, answer questions, and start, rename or archive sessions.",
  },
  [SOURCE_CONTROL]: {
    title: SCOPE_TITLES[SOURCE_CONTROL]!,
    detail: "File, edit, comment on, close and merge them on their host, as the computer's user there.",
  },
  [DIAGNOSTICS]: { title: SCOPE_TITLES[DIAGNOSTICS]!, detail: "Usage totals and limits, for Subscription usage." },
  [FILES]: {
    title: SCOPE_TITLES[FILES]!,
    detail: "The names of a session's files for the @ menu, never their contents.",
  },
  [TERMINAL]: { title: SCOPE_TITLES[TERMINAL]!, detail: "Open a terminal on the computer and type in it." },
};
/** The scopes a computer that lists its methods grants; one that does not may also know terminals. */
export function scopesOf(known: Me | null | undefined) {
  const all = [READ, OPERATE, SOURCE_CONTROL, DIAGNOSTICS, FILES];
  return known?.methods && !known.client.scopes.includes(TERMINAL) ? all : [...all, TERMINAL];
}

/** What this device can do only where the computer offers it: the call each needs, and that call's scope. */
const CAPABILITIES = [
  { method: "terminal_open", scope: TERMINAL, title: "Terminals", detail: "Opening a terminal and typing in it." },
  { method: "widgets_list", scope: READ, title: "Home widgets", detail: "Widgets an agent made for this device." },
  { method: "providers_view", scope: READ, title: "Agent list", detail: "The agents the composer can switch to." },
  { method: "worktree_jobs", scope: READ, title: "Worktree progress", detail: "How a new worktree's setup goes." },
  { method: "session_save_memory", scope: OPERATE, title: "Memory edits", detail: "Changing what an agent keeps." },
];

/** What the computer does not offer to a paired device, though the pairing would allow it. */
export function notOffered(known: Me | null | undefined) {
  if (!known?.methods) return [];
  return CAPABILITIES.filter(
    (each) => (each.scope === TERMINAL || known.client.scopes.includes(each.scope)) && !offers(known, each.method),
  );
}

const REASONS: Record<Unpaired, string> = {
  none: "Open Agent on your computer, then Settings → Remote access, and scan its QR code or paste its link or code here.",
  unpaired: "This device is not paired with the computer any more. Pair it again with a new code.",
  revoked: "The computer removed this device. Pair it again with a new code from Settings → Remote access.",
  expired: "This device's pairing expired after a long time unused. Pair it again with a new code.",
};

type Step =
  | { name: "enter" }
  | { name: "confirm"; code: string }
  | { name: "elsewhere"; origin: string; code: string }
  | { name: "paired"; me: Me };

export function PairScreen({
  code,
  reason,
  done,
  cancel,
}: {
  code: string | null;
  reason: Unpaired;
  done: () => void;
  cancel?: () => void;
}) {
  const { transport } = useRuntime();
  const [step, setStep] = useState<Step>(code ? { name: "confirm", code } : { name: "enter" });
  const [typed, setTyped] = useState("");
  const [label, setLabel] = useState(() => deviceLabel(navigator.userAgent, navigator.maxTouchPoints > 0));
  const [problem, setProblem] = useState("");
  const [busy, setBusy] = useState(false);
  const problemId = useId();
  const security = securityOf(location);
  const note = SECURITY_NOTES[security];

  const take = (event: FormEvent) => {
    event.preventDefault();
    const input = parsePairingInput(typed, location.origin);
    if (input.kind === "invalid") {
      setProblem(input.message);
      return;
    }
    setProblem("");
    setTyped("");
    setStep(input.kind === "code" ? { name: "confirm", code: input.code } : { name: "elsewhere", ...input });
  };

  const pair = async (event: FormEvent, value: string) => {
    event.preventDefault();
    setBusy(true);
    setProblem("");
    try {
      const me = await transport.pair(value, label.trim() || deviceLabel(navigator.userAgent));
      transport.start();
      setStep({ name: "paired", me });
    } catch (error) {
      setProblem(String(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="m-pair" aria-labelledby="pair-title">
      <div className="m-pair-card">
        <span className="m-pair-icon">
          <Icon name="scan" className="size-7" />
        </span>
        {step.name === "paired" ? (
          <Paired me={step.me} done={done} />
        ) : (
          <>
            <h1 id="pair-title" className="m-pair-title">
              {step.name === "confirm" ? "Pair this device?" : "Pair with your computer"}
            </h1>
            {note && (
              <p className="m-banner" data-tone="warning" role="note">
                <Icon name="triangle-alert" />
                <span className="m-banner-text">{note}</span>
              </p>
            )}
            {step.name === "enter" && (
              <form className="m-form" onSubmit={take} noValidate>
                <p className="m-hint">{REASONS[reason]}</p>
                <Input
                  label="Pairing code or link"
                  value={typed}
                  onChange={(event) => setTyped(event.target.value)}
                  autoComplete="one-time-code"
                  autoCapitalize="off"
                  autoCorrect="off"
                  spellCheck={false}
                  aria-describedby={problem ? problemId : undefined}
                  aria-invalid={problem ? true : undefined}
                />
                <Problem id={problemId} text={problem} />
                <div className="m-form-actions">
                  {cancel && (
                    <Button variant="ghost" onClick={cancel}>
                      Cancel
                    </Button>
                  )}
                  <Button type="submit" variant="primary" disabled={!typed.trim()}>
                    Continue
                  </Button>
                </div>
              </form>
            )}
            {step.name === "confirm" && (
              <form className="m-form" onSubmit={(event) => void pair(event, step.code)}>
                <p className="m-hint">
                  The computer at <strong>{location.host}</strong> will list this device under the name below and decide
                  what it may do. You can remove it there at any time.
                </p>
                <Input
                  label="Name of this device"
                  description="Shown on the computer. Leave out your own name."
                  value={label}
                  maxLength={60}
                  onChange={(event) => setLabel(event.target.value)}
                />
                <Problem id={problemId} text={problem} />
                <div className="m-form-actions">
                  <Button
                    variant="ghost"
                    onClick={() => {
                      setProblem("");
                      if (cancel && code) cancel();
                      else setStep({ name: "enter" });
                    }}
                  >
                    Cancel
                  </Button>
                  <Button type="submit" variant="primary" loading={busy} disabled={busy}>
                    Pair
                  </Button>
                </div>
              </form>
            )}
            {step.name === "elsewhere" && (
              <div className="m-form">
                <p className="m-hint">
                  This link pairs with the computer at <strong>{step.origin}</strong>, not with this address. Open it
                  there to pair.
                </p>
                <div className="m-form-actions">
                  <Button variant="ghost" onClick={() => setStep({ name: "enter" })}>
                    Back
                  </Button>
                  <a
                    className={cn(buttonClass({ variant: "primary" }), "press")}
                    href={`${step.origin}/mobile.html#token=${encodeURIComponent(step.code)}`}
                    rel="noreferrer"
                  >
                    Open {new URL(step.origin).host}
                  </a>
                </div>
              </div>
            )}
          </>
        )}
      </div>
    </main>
  );
}

function Problem({ id, text }: { id: string; text: string }) {
  return (
    <p id={id} className="m-problem" role="alert" hidden={!text}>
      {text}
    </p>
  );
}

/** What the computer granted, and what it did not, before the device starts. */
function Paired({ me, done }: { me: Me; done: () => void }) {
  const granted = scopesOf(me).filter((scope) => me.client.scopes.includes(scope));
  const withheld = scopesOf(me).filter((scope) => !me.client.scopes.includes(scope));
  return (
    <div className="m-form">
      <h1 id="pair-title" className="m-pair-title">
        Paired with {me.host.name}
      </h1>
      <p className="m-hint">
        This device is listed on the computer as <strong>{me.client.label}</strong>.
      </p>
      <ScopeList title="Allowed" scopes={granted} allowed />
      {withheld.length > 0 && <ScopeList title="Not allowed" scopes={withheld} allowed={false} />}
      <NotOffered known={me} />
      <p className="m-hint">To change this, pair again with a code that allows more, or remove the device there.</p>
      <div className="m-form-actions">
        <Button variant="primary" onClick={done} autoFocus>
          Continue
        </Button>
      </div>
    </div>
  );
}

export function ScopeList({ title, scopes, allowed }: { title: string; scopes: string[]; allowed: boolean }) {
  return (
    <section aria-label={title}>
      <h2 className="m-section-title">{title}</h2>
      <ul className="m-scopes">
        {scopes.map((scope) => (
          <li key={scope} data-allowed={allowed}>
            <Icon name={allowed ? "check" : "close"} />
            <span>
              <strong>{SCOPE_TEXT[scope]?.title ?? scope}</strong>
              <span className="m-row-meta">{SCOPE_TEXT[scope]?.detail ?? ""}</span>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** What the computer leaves out for every paired device, whatever the pairing allows: it is done there. */
export function NotOffered({ known }: { known: Me | null | undefined }) {
  const missing = notOffered(known);
  if (!missing.length) return null;
  return (
    <section aria-label="Not offered by this computer">
      <h2 className="m-section-title">Not offered by this computer</h2>
      <ul className="m-scopes">
        {missing.map((each) => (
          <li key={each.method} data-allowed={false}>
            <Icon name="close" />
            <span>
              <strong>{each.title}</strong>
              <span className="m-row-meta">{each.detail} Do it in Agent on the computer.</span>
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}
