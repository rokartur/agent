// The first run (WIN-26, WIN-30), after T3 Code's FirstRunGate and `/welcome` route: a store with nothing in it opens
// the welcome page from "/", once per mount of the workspace route; a store in use opens the workspace. Rust decides
// (`onboarding_state`); a test harness turns the page off with `ADE_ONBOARDING=off`. The page leaves a note for the
// workspace, `takeWelcomeExit`, of where to land.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect, useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { onboardingError, onboardingState, onOnboardingChange, type Decision } from "./onboarding-ipc";

export const ONBOARDING_KEY = ["onboarding"] as const;

/** The welcome state, kept current from the `onboarding` event every window hears. */
export function useOnboarding() {
  const client = useQueryClient();
  const query = useQuery({ queryKey: ONBOARDING_KEY, queryFn: onboardingState, staleTime: Infinity, retry: false });
  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    void onOnboardingChange((state) => client.setQueryData(ONBOARDING_KEY, state)).then(
      (unlisten) => {
        if (gone) unlisten();
        else stop = unlisten;
      },
      () => undefined,
    );
    return () => {
      gone = true;
      stop?.();
    };
  }, [client]);
  return query;
}

/** `/welcome?review=1` opens the projects for review, as Settings → Projects does; `setup` starts an agent's Set up. */
export interface WelcomeSearch {
  readonly review?: true;
  readonly setup?: string;
}

/** The welcome route's search: anything else is dropped. TanStack Router reads `review=1` as the number 1. */
export function validateWelcomeSearch(search: Record<string, unknown>): WelcomeSearch {
  const review = search.review === true || search.review === 1 || search.review === "1" || search.review === "true";
  const setup =
    typeof search.setup === "string" && /^[A-Za-z0-9:._-]{1,128}$/.test(search.setup) ? search.setup : undefined;
  return { ...(review ? { review: true as const } : {}), ...(setup ? { setup } : {}) };
}

/** Where the workspace lands after the welcome page: a project to open, or a page to show. */
export type WelcomeExit =
  | { readonly project: string; readonly pairPhone?: boolean }
  | { readonly page: "projects" }
  | { readonly pairPhone: true };

let exit: WelcomeExit | null = null;

/** Leaves a note for the workspace that mounts next. */
export function setWelcomeExit(next: WelcomeExit | null) {
  exit = next;
}

/** The workspace's landing, once: it reads the note and clears it. */
export function takeWelcomeExit(): WelcomeExit | null {
  const taken = exit;
  exit = null;
  return taken;
}

/**
 * Shows `children`, the workspace, unless the store says the welcome page comes first. It decides once per mount, from
 * the first answer, so a later change (a project added meanwhile) never pulls the user out of the workspace. A state
 * that cannot be read opens the workspace and says why: the welcome page never locks anyone out.
 */
export function FirstRunGate({ children }: { readonly children: ReactNode }) {
  const navigate = useNavigate();
  const state = useOnboarding();
  const [decision, setDecision] = useState<Decision | null>(null);
  const evidence = state.data?.decision ?? (state.isError ? "app" : null);
  if (decision === null && evidence !== null) setDecision(evidence);
  const failure = state.isError ? onboardingError(state.error) : "";

  useEffect(() => {
    if (decision === "wizard") void navigate({ to: "/welcome", replace: true });
  }, [decision, navigate]);

  useEffect(() => {
    if (failure)
      notify({ type: "error", title: "Could not read the welcome state", description: failure, duration: Infinity });
  }, [failure]);

  if (decision !== "app") return null;
  return children;
}
