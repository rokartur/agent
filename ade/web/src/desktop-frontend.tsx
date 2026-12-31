// View → Use Custom Frontend…, after T3 Code's `apps/desktop/src/window/DesktopFrontendPicker.ts` and
// `DesktopFrontendPages.ts` at 3f4e5a2: a build folder with `index.html` or a running development server, used once
// the person trusts it and until they restore the bundled frontend.
//
// T3 Code replaces the window's page with the custom frontend and gives it the full bridge. Agent keeps the bundled
// page as the shell and draws the custom frontend in a sandboxed frame above it (ade/host/src/desktop/frontend.rs):
// the frame has no way to call the app. So the texts here say what is true for Agent, and the shell's bar with
// "Use bundled frontend" stays on screen whatever the frame draws.
import { useTranslation } from "./internationalization";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type RefObject } from "react";
import {
  errorText,
  frontendCheck,
  frontendRestore,
  frontendRetry,
  cacheFrontend,
  frontendState,
  frontendUse,
  useFrontendState,
  type FrontendState,
  type Selection,
  type Trust,
} from "./desktop-ipc";
import { pickFolder } from "./project-sources-ipc";

/** The address Agent's own development server prints (`bun run dev` in `ade/web`). */
export const SERVER_PLACEHOLDER = "http://127.0.0.1:5173";
/** What the frame may do. No `allow-top-navigation` and no `allow-popups`: it cannot replace the shell or open a window. */
export const FRAME_SANDBOX = "allow-scripts allow-same-origin allow-forms allow-modals";

export const selectionLabel = (selection: Selection) =>
  selection.kind === "directory" ? selection.directory : selection.server;

/** What the person reads before trusting a frontend: true for Agent, where T3 Code's frontend gets the full bridge. */
export const TRUST_WARNING =
  "This frontend and future edits to it are drawn in a sandboxed frame of this window. It cannot read your sessions, files or settings and cannot run commands; like any web page, it can reach the network.";

export function FrontendPickerBody({
  field,
  source,
  error,
  busy,
  onSource,
  onBrowse,
  onCancel,
  onSubmit,
}: {
  /** The address field, for the dialog to put the keyboard in when it opens. */
  field?: RefObject<HTMLInputElement | null>;
  source: string;
  error: string;
  busy: boolean;
  onSource: (value: string) => void;
  onBrowse: () => void;
  onCancel: () => void;
  onSubmit: () => void;
}) {
  const t = useTranslation();
  return (
    <form
      className="grid gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        onSubmit();
      }}
    >
      <p className="text-sm text-secondary">Agent will load this frontend at startup. Switch back anytime from View.</p>
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <Input
            ref={field}
            label="Development server URL or build folder"
            name="source"
            placeholder={SERVER_PLACEHOLDER}
            // Coming back from the server's identity, the field is new: it takes the keyboard again.
            autoFocus
            autoComplete="off"
            spellCheck={false}
            required
            value={source}
            error={error || undefined}
            onChange={(event) => onSource(event.target.value)}
          />
        </div>
        <Button type="button" size="sm" variant="secondary" disabled={busy} onClick={onBrowse}>
          Browse…
        </Button>
      </div>
      <p className="text-xs text-secondary">
        For a development server, run <code>bun run dev</code> in <code>ade/web</code> and enter the address it prints.
        For a build, enter the folder that holds <code>index.html</code>.
      </p>
      <div role="note" className="grid gap-1 rounded-md border border-border bg-surface-muted p-3 text-xs">
        <p className="font-medium">Only use code you trust.</p>
        <p>{TRUST_WARNING}</p>
      </div>
      <div className="flex justify-end gap-2">
        <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="submit" size="sm" variant="primary" disabled={busy || source.trim().length === 0}>
          Trust and Use
        </Button>
      </div>
    </form>
  );
}

export const trustTitle = (trust: Trust) =>
  trust.changed ? "The frontend server identity has changed" : "Trust this frontend server?";

/** The server's identity, for the person to compare with what its terminal printed. Shown for a server on another
 * device that is new, and for a saved server that answers with another key. */
export function FrontendTrustBody({
  trust,
  error,
  busy,
  onCancel,
  onTrust,
}: {
  trust: Trust;
  error: string;
  busy: boolean;
  onCancel: () => void;
  onTrust: () => void;
}) {
  const t = useTranslation();
  // T3 Code asks this in a message box whose default answer is Cancel (`defaultId: 0`): Enter must not trust.
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (!busy) cancel.current?.focus();
  }, [busy]);
  return (
    <div className="grid gap-3 text-sm">
      <p>
        <code>{trust.server}</code>
      </p>
      {trust.plain_http && (
        <p>
          Plain HTTP can expose your code and hot reload traffic to others on this network. Use Tailscale on shared
          networks.
        </p>
      )}
      <p>
        Compare this fingerprint with the one printed in the server terminal. Only continue if they match and you trust
        the network.
      </p>
      <p>
        <code aria-label="Fingerprint">{trust.fingerprint}</code>
      </p>
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button ref={cancel} type="button" size="sm" variant="ghost" disabled={busy} onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button type="button" size="sm" variant="primary" disabled={busy} onClick={onTrust}>
          Trust and Use
        </Button>
      </div>
    </div>
  );
}

/** The picker and, when the server must be compared first, its identity. Closes once the frontend is in use. */
export function FrontendPicker({ saved, close }: { saved: Selection | null; close: () => void }) {
  const client = useQueryClient();
  const [source, setSource] = useState(saved ? selectionLabel(saved) : "");
  const [error, setError] = useState("");
  const [asking, setAsking] = useState<{ selection: Selection; trust: Trust } | null>(null);
  // T3 Code draws its picker anew after each answer, and its address field takes the keyboard each time
  // (`autofocus`). Here the picker stays, so the field is given the keyboard at the same moments.
  const field = useRef<HTMLInputElement>(null);
  const refuse = (failure: unknown) => {
    setError(errorText(failure));
    field.current?.focus();
  };
  const use = useMutation({
    mutationFn: frontendUse,
    onSuccess: (state) => {
      cacheFrontend(client, state);
      close();
    },
    onError: refuse,
  });
  const check = useMutation({
    mutationFn: frontendCheck,
    onSuccess: (candidate) => {
      setError("");
      if (candidate.trust) setAsking({ selection: candidate.selection, trust: candidate.trust });
      else use.mutate(candidate.selection);
    },
    onError: refuse,
  });
  const browse = useMutation({
    mutationFn: () => pickFolder(null),
    onSuccess: (folder) => {
      if (folder !== null) {
        setSource(folder);
        setError("");
      }
      field.current?.focus();
    },
    onError: refuse,
  });
  const busy = check.isPending || use.isPending || browse.isPending;
  return (
    <Dialog open onOpenChange={(shown) => !shown && !busy && close()}>
      {/* The dialog would start at its close button, the first thing it holds; typing belongs in the address. */}
      <DialogPopup className="w-[34rem] max-w-[94vw]" initialFocus={() => field.current}>
        <DialogHeader title={asking ? trustTitle(asking.trust) : "Custom frontend"} />
        <DialogBody>
          {asking ? (
            <FrontendTrustBody
              trust={asking.trust}
              error={error}
              busy={busy}
              onCancel={() => {
                setAsking(null);
                setError("");
              }}
              onTrust={() => use.mutate(asking.selection)}
            />
          ) : (
            <FrontendPickerBody
              field={field}
              source={source}
              error={error}
              busy={busy}
              onSource={(value) => {
                setSource(value);
                setError("");
              }}
              onBrowse={() => browse.mutate()}
              onCancel={close}
              onSubmit={() => source.trim() && check.mutate(source.trim())}
            />
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** T3 Code's page for a frontend that did not load, drawn by the shell: the frame's source cannot stand in for it. */
export function FrontendUnavailable({
  saved,
  busy,
  onRetry,
  onRestore,
}: {
  saved: Selection;
  busy: boolean;
  onRetry: () => void;
  onRestore: () => void;
}) {
  const t = useTranslation();
  return (
    <div role="alert" className="m-auto grid max-w-lg gap-3 p-6 text-sm">
      <h1 className="text-lg font-medium">Custom frontend unavailable</h1>
      <p>
        {saved.kind === "server"
          ? "Check the dev server, then try again."
          : "Build the web app into this folder. The window reloads when index.html appears."}
      </p>
      <p>
        <code>{selectionLabel(saved)}</code>
      </p>
      <div className="flex gap-2">
        <Button size="sm" variant="primary" disabled={busy} onClick={onRetry}>
          {t("Try again")}
        </Button>
        <Button size="sm" variant="secondary" disabled={busy} onClick={onRestore}>
          {t("Use bundled frontend")}
        </Button>
      </div>
    </div>
  );
}

/** The shell's own bar over a custom frontend: what is loaded, and the way back, whatever the frame draws. */
export function FrontendBar({
  saved,
  fingerprint,
  problem,
  busy,
  onRestore,
}: {
  saved: Selection;
  fingerprint: string | null;
  problem: string;
  busy: boolean;
  onRestore: () => void;
}) {
  const t = useTranslation();
  return (
    <header
      data-tauri-drag-region="deep"
      className="flex h-10 flex-none items-center gap-3 border-b border-border bg-surface pr-3 text-xs"
      style={{ paddingLeft: "var(--window-inset)" }}
    >
      <span className="font-medium">Custom frontend</span>
      <code className="min-w-0 flex-1 truncate">
        {selectionLabel(saved)}
        {fingerprint ? ` · ${fingerprint}` : ""}
      </code>
      {problem && (
        <span role="alert" className="min-w-0 truncate text-danger" title={problem}>
          {problem}
        </span>
      )}
      <Button size="sm" variant="secondary" disabled={busy} onClick={onRestore}>
        {t("Use bundled frontend")}
      </Button>
    </header>
  );
}

/** The frame's address for a state: each generation is a fresh load of the same address. */
export function frameKey(state: Pick<FrontendState, "url" | "generation">): string {
  return `${state.url}#${state.generation}`;
}

/**
 * The custom frontend over the window, while one is in use; nothing while the bundled frontend is. The bundled page
 * stays mounted underneath, so restoring it loses no draft and stops no turn.
 */
export function FrontendLayer() {
  const client = useQueryClient();
  const state = useFrontendState().data;
  const [problem, setProblem] = useState("");
  const settle = {
    onSuccess: (next: FrontendState) => {
      cacheFrontend(client, next);
      setProblem("");
    },
    onError: (failure: unknown) => setProblem(errorText(failure)),
  };
  const restore = useMutation({ mutationFn: frontendRestore, ...settle });
  const retry = useMutation({ mutationFn: frontendRetry, ...settle });
  const busy = restore.isPending || retry.isPending;
  if (!state?.saved || (!state.url && !state.unavailable)) return null;
  return (
    // Over the settings page (20) and the window's alerts (50), under its toasts (60). Dialogs open in the browser's
    // top layer, above this whatever its number.
    <div
      role="region"
      aria-label="Custom frontend"
      className="fixed inset-0 z-[58] flex flex-col bg-background text-foreground"
    >
      <FrontendBar
        saved={state.saved}
        fingerprint={state.fingerprint}
        problem={problem}
        busy={busy}
        onRestore={() => restore.mutate()}
      />
      {state.unavailable || !state.url ? (
        <FrontendUnavailable
          saved={state.saved}
          busy={busy}
          onRetry={() => retry.mutate()}
          onRestore={() => restore.mutate()}
        />
      ) : (
        <FrontendFrame
          key={frameKey(state)}
          url={state.url}
          busy={busy}
          onRetry={() => retry.mutate()}
          onLoad={() => {
            // Error documents also fire load. Reconcile if the event preceded listener registration.
            void frontendState().then((next) => cacheFrontend(client, next), settle.onError);
          }}
        />
      )}
    </div>
  );
}

// A navigation can stall before the local server sees a request. Keep the frame
// mounted so a late response can still load. Each generation owns its timer.
function FrontendFrame({
  url,
  busy,
  onRetry,
  onLoad,
}: {
  url: string;
  busy: boolean;
  onRetry: () => void;
  onLoad: () => void;
}) {
  const t = useTranslation();
  const [phase, setPhase] = useState<"loading" | "slow" | "loaded">("loading");
  useEffect(() => {
    if (phase !== "loading") return;
    const timer = setTimeout(() => setPhase((current) => (current === "loading" ? "slow" : current)), 8000);
    return () => clearTimeout(timer);
  }, [phase]);
  return (
    <>
      {phase === "slow" && (
        <div
          role="status"
          className="flex flex-none items-center justify-center gap-3 border-b border-border bg-surface px-3 py-2 text-sm"
        >
          <span>{t("Still waiting for the custom frontend to load.")}</span>
          <Button size="sm" variant="secondary" disabled={busy} onClick={onRetry}>
            {t("Try again")}
          </Button>
        </div>
      )}
      <iframe
        title="Custom frontend"
        src={url}
        onLoad={() => {
          setPhase("loaded");
          onLoad();
        }}
        sandbox={FRAME_SANDBOX}
        referrerPolicy="no-referrer"
        className="min-h-0 w-full flex-1 border-0 bg-background"
      />
    </>
  );
}
