// The providers commands of `ade/host/src/providers.rs`. Tauri turns a Rust parameter `load_models` into the argument
// `loadModels`, so the arguments below are camelCase.
import { invoke } from "@tauri-apps/api/core";
import type {
  AuthAction,
  FailoverOutcome,
  ProviderChange,
  ProvidersView,
  ProviderStatus,
  SessionLimits,
  TerminalCommand,
} from "./providers";

/** Every provider with what settings and `PATH` say of it; runs no process. */
export const providersView = () => invoke<ProvidersView>("providers_view");

/**
 * The status of provider `id` under `account` (empty: the agent's own login): the last one while it is fresh unless
 * `refresh`. `loadModels` lets an ACP agent start once to name its models.
 */
export const providerStatus = (id: string, account: string, refresh = false, loadModels = false) =>
  invoke<ProviderStatus>("provider_status", { id, account, refresh, loadModels });

/** Makes one change in settings.json and returns the page as it is then; a refusal says why. */
export const providerChange = (change: ProviderChange) => invoke<ProvidersView>("provider_change", { change });

/** The terminal command that signs an account in or out with the agent's own CLI. */
export const providerAuthCommand = (id: string, account: string, action: AuthAction, method: string | null = null) =>
  invoke<TerminalCommand>("provider_auth_command", { id, account, action, method });

/** Removes the login Copilot keeps. */
export const signOutCopilot = () => invoke("provider_copilot_sign_out");

/** Session `id`'s usage limits, its agent's accounts and what the failover would do now. */
export const sessionLimits = (id: string) => invoke<SessionLimits>("session_limits", { id });

/** Runs the failover for the limits record `seq` of session `id`: once, in `auto` mode, while no turn runs. */
export const sessionFailover = (id: string, seq: number, requestedModel?: string) =>
  invoke<FailoverOutcome>("session_failover", { id, seq, requestedModel: requestedModel ?? null });

/** Moves session `id` to `account` from its next start; after a prompt the next one carries the history. */
export const sessionSwitchAccount = (id: string, account: string) => invoke("session_switch_account", { id, account });
