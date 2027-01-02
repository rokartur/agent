// The GitHub star prompt (WIN-40), after T3 Code's GitHubStarPrompt: after more than five sent prompts it waits for 30
// seconds without input in the focused window and asks once per session to star Agent's own repository. Star goes
// through the GitHub CLI's sign-in and opens the repository's page when that cannot star. Any way of closing the
// prompt dismisses it for good, in every window: Agent records it (`onboarding.json`) and says so to all windows.
// The toast takes no focus, so it never interrupts typing.
import { Button } from "@rokartur/ui/button";
import {
  ToastStackProvider,
  ToastStackViewport,
  useToastStack,
  useToastStackItem,
  type ToastOptions,
} from "@rokartur/ui/toast-stack";
import { useEffect, useRef } from "react";
import { useTranslation } from "./internationalization";
import { burst } from "./onboarding-burst";
import { onboardingError, onboardingState, starPrompt } from "./onboarding-ipc";
import { starPromptSession } from "./onboarding-model";
import { useOnboarding } from "./onboarding-route";
import { TOAST_BUTTON, ToastCard } from "./toast-card";

/** How long the focused window goes without input before the prompt asks. */
const IDLE_MS = 30_000;
// User-driven actions (send, navigate, type, scroll) start with one of these; touch fires pointerdown.
const ACTIVITY_EVENTS = ["pointerdown", "keydown", "wheel", "focus"] as const;
const TOAST_ID = "github-star-prompt";
const THANKS_MS = 5_000;

/** The mounted prompt's way to ask, while a window shows one. */
let ask: (() => boolean) | null = null;

function windowStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

// Resolves after IDLE_MS without input while this window has focus.
function waitForIdle() {
  return new Promise<void>((resolve) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const restart = () => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        // Input inside another app or an embedded frame never reaches the page; the next focus restarts the wait.
        if (!document.hasFocus() || document.activeElement?.matches("iframe, webview")) return;
        for (const type of ACTIVITY_EVENTS) window.removeEventListener(type, restart, true);
        resolve();
      }, IDLE_MS);
    };
    for (const type of ACTIVITY_EVENTS) window.addEventListener(type, restart, { capture: true, passive: true });
    restart();
  });
}

let session: ReturnType<typeof starPromptSession> | null = null;

function starSession() {
  session ??= starPromptSession({
    storage: windowStorage(),
    storedDismissal: () => onboardingState().then((state) => state.star_dismissed),
    starred: () => starPrompt("check").then((outcome) => outcome.starred),
    idle: waitForIdle,
    show: () => ask?.() ?? false,
  });
  return session;
}

/** Counts a sent prompt, and asks for a star when its time comes. The composer calls it after each prompt it sent. */
export function recordPromptSent(): Promise<void> {
  return starSession().recordPromptSent();
}

/** Hosts the prompt, once per window, in a stack of its own that takes no focus and no shortcut. */
export function GitHubStarPrompt() {
  const t = useTranslation();
  return (
    <ToastStackProvider limit={1}>
      <StarPromptHost />
      <ToastStackViewport label={t("Agent on GitHub")} hotkey={false}>
        <ToastCard>
          <DismissButton />
        </ToastCard>
      </ToastStackViewport>
    </ToastStackProvider>
  );
}

/** The prompt's own Dismiss, beside Star, as T3 Code shows it; the close button and Escape dismiss as well. The thanks
 * for a star have the pixels that fly off their check in its place. */
function DismissButton() {
  const t = useTranslation();
  const { toast, dismiss } = useToastStackItem();
  if (toast.id !== TOAST_ID) return null;
  if (toast.type === "success") return <span aria-hidden ref={burst} className="absolute top-5.5 left-5.5" />;
  if (toast.type !== "info") return null;
  return (
    <Button size="sm" variant="secondary" className={TOAST_BUTTON} onClick={dismiss}>
      {t("Dismiss")}
    </Button>
  );
}

type Phase = "closed" | "asking" | "starring" | "done";

function StarPromptHost() {
  const t = useTranslation();
  const { toast, update, dismiss, count } = useToastStack();
  const onboarding = useOnboarding();
  const phase = useRef<Phase>("closed");
  const dismissed = onboarding.data?.star_dismissed === true;

  // Closing the prompt by any way, while it asks or stars, dismisses it for good, as T3 Code's `onClose` does.
  useEffect(() => {
    if (count > 0 || phase.current === "closed") return;
    const was = phase.current;
    phase.current = "closed";
    if (was === "done") return;
    starSession().markDismissed();
    void starPrompt("dismiss").catch(() => undefined);
  }, [count]);

  // A dismissal from another window, or from an earlier run, closes the prompt here.
  useEffect(() => {
    if (!dismissed) return;
    starSession().markDismissed();
    if (phase.current === "asking") {
      phase.current = "closed";
      dismiss(TOAST_ID);
    }
  }, [dismissed, dismiss]);

  useEffect(() => {
    const star = (id: string) => {
      phase.current = "starring";
      // Updating the toast keeps it open after its action, which shows the work under way.
      update(id, { type: "loading", title: t("Starring…"), action: undefined });
      void starPrompt("star").then(
        (outcome) => {
          if (phase.current !== "starring") return;
          starSession().markDismissed();
          phase.current = "done";
          if (outcome.starred) {
            update(id, {
              type: "success",
              title: t("Thanks for the star!"),
              description: t("It really helps Agent grow."),
              duration: THANKS_MS,
              action: undefined,
            });
          } else {
            // The repository's page opened in the browser instead.
            dismiss(id);
          }
        },
        (error: unknown) => {
          if (phase.current !== "starring") return;
          phase.current = "asking";
          update(id, {
            type: "info",
            title: t("Could not star Agent"),
            description: onboardingError(error),
            duration: Infinity,
            action: { label: t("Try again"), onClick: star },
          });
        },
      );
    };
    const prompt: ToastOptions = {
      id: TOAST_ID,
      type: "info",
      title: t("Enjoying Agent?"),
      description: t("Give us a star on GitHub to let us know!"),
      duration: Infinity,
      action: { label: t("Star on GitHub"), onClick: star },
    };
    ask = () => {
      if (phase.current !== "closed" || starSession().isDismissed()) return false;
      phase.current = "asking";
      toast(prompt);
      return true;
    };
    return () => {
      ask = null;
    };
  }, [toast, update, dismiss, t]);

  return null;
}
