// The welcome page's commands of `ade/host/src/onboarding.rs`. Tauri names a Rust parameter's argument in camelCase;
// these have one word each. Installs and sign-ins run in Rust: the page asks after them while one runs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AuthFlow_Serialize as AuthFlow,
  AuthInput,
  AuthInteraction,
  AuthMethod,
  CredentialField,
  CredentialValue,
  Decision,
  ImportOutcome,
  ImportSelection,
  InstallState_Serialize as InstallState,
  OnboardingState_Serialize as OnboardingState,
  ProjectCandidate_Serialize as ProjectCandidate,
  ProjectScan_Serialize as ProjectScan,
  StarAction,
  StarOutcome,
} from "./onboarding-bindings";

export type {
  AuthFlow,
  AuthInput,
  AuthInteraction,
  AuthMethod,
  CredentialField,
  CredentialValue,
  Decision,
  ImportOutcome,
  ImportSelection,
  InstallState,
  OnboardingState,
  ProjectCandidate,
  ProjectScan,
  StarAction,
  StarOutcome,
};

/** What every window hears after the welcome state changed, with the new `OnboardingState`. */
export const ONBOARDING_EVENT = "onboarding";

/** Whether "/" shows the welcome page, and what the page keeps between launches. */
export const onboardingState = () => invoke<OnboardingState>("onboarding_state");

/** Records the welcome page as done. The first time stays. */
export const completeOnboarding = (keepChoices: boolean) =>
  invoke<OnboardingState>("onboarding_complete", { keepChoices });

/** Keeps the found projects the user picked, so a later visit shows them picked. */
export const saveImportSelection = (selection: ImportSelection) =>
  invoke<OnboardingState>("onboarding_selection_save", { selection });

/** Reads the session history of `sources` (`claudeAgent`, `codex`, `pi`) for the folders worked in. */
export const scanProjects = (sources: string[]) => invoke<ProjectScan>("onboarding_scan", { sources });

/** Adds the folder at `path` as a project and brings in its recent conversations from `sources`. */
export const importProject = (path: string, sources: string[]) =>
  invoke<ImportOutcome>("onboarding_import", { path, sources });

/** Runs provider `id`'s install line, the one Settings → Providers shows. */
export const startInstall = (id: string) => invoke<InstallState>("onboarding_install_start", { id });

/** The install of provider `id` this launch started, if any. */
export const installState = (id: string) => invoke<InstallState | null>("onboarding_install_state", { id });

/** Stops the install of provider `id`. */
export const cancelInstall = (id: string) => invoke<InstallState | null>("onboarding_install_cancel", { id });

/** Starts signing provider `id` in with `method`, its first way when null, under `account` or the default one. */
export const startSignIn = (id: string, method: string | null, account?: string) =>
  invoke<AuthFlow>("onboarding_auth_start", { id, method, account });

export const signInState = (flow: string) => invoke<AuthFlow | null>("onboarding_auth_state", { flow });

/** Opens the sign-in page the agent's CLI gave, on the user's click. */
export const openSignInPage = (flow: string) => invoke<AuthFlow>("onboarding_auth_open", { flow });

/** Gives a waiting sign-in the code its page showed, or a key. */
export const submitSignIn = (flow: string, input: AuthInput) =>
  invoke<AuthFlow>("onboarding_auth_submit", { flow, input });

export const cancelSignIn = (flow: string) => invoke<AuthFlow | null>("onboarding_auth_cancel", { flow });

/** The star prompt's check, Star and Dismiss. */
export const starPrompt = (action: StarAction) => invoke<StarOutcome>("onboarding_star", { action });

/** Calls `handler` with the welcome state each time it changes, in any window. */
export const onOnboardingChange = (handler: (state: OnboardingState) => void): Promise<UnlistenFn> =>
  listen<OnboardingState>(ONBOARDING_EVENT, (event) => handler(event.payload));

/** A refusal's text: Rust's messages already say what happened and how to go on. */
export function onboardingError(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return String(error);
}
