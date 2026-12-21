// The environments page's commands, `ade/tauri/src/environments.rs`. `environmentsView` reads two local files;
// only `environmentsRefresh` and `environmentPlace` ask Tailscale and the hosts. A change to a host runs from a ticket
// that `environmentPlan` gives with the words to confirm.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Action,
  Device,
  Distro,
  EnvironmentsView_Serialize,
  Facts_Serialize,
  HandoffTarget,
  HandoffView,
  HostView_Serialize,
  JobEvent,
  JobSummary,
  JobUpdate,
  Listener,
  LocalView_Serialize,
  Placement,
  Plan,
  Route,
  Service,
  SshHost,
} from "./environment-bindings";

// Rust only sends these, so the page reads them as Rust writes them: every field present.
export type EnvironmentsView = EnvironmentsView_Serialize;
export type HostView = HostView_Serialize;
export type LocalView = LocalView_Serialize;
export type Facts = Facts_Serialize;
export type TailnetDevice = Device;
export type {
  Action,
  Distro,
  HandoffTarget,
  HandoffView,
  JobEvent,
  JobSummary,
  JobUpdate,
  Listener,
  Placement,
  Plan,
  Route,
  Service,
  SshHost,
};

/** This computer, as an environment's id. */
export const LOCAL = "local";
/** `default_environment` for the least loaded computer. */
export const AUTO = "auto";

export const environmentsView = () => invoke<EnvironmentsView>("environments_view");
export const environmentsRefresh = () => invoke<EnvironmentsView>("environments_refresh");
export const environmentSave = (name: string) => invoke<EnvironmentsView>("environment_save", { name });
export const environmentForget = (id: string) => invoke<EnvironmentsView>("environment_forget", { id });
export const environmentDefault = (name: string) => invoke<EnvironmentsView>("environment_default", { name });
export const environmentDescribe = (id: string, label: string, icon: string) =>
  invoke<EnvironmentsView>("environment_describe", { id, label, icon });
export const environmentAddRoute = (route: Route, label: string) =>
  invoke<EnvironmentsView>("environment_add_route", { route, label });
export const environmentSetRoute = (id: string, route: Route | null) =>
  invoke<EnvironmentsView>("environment_set_route", { id, route });
export const environmentWeight = (id: string, weight: number) =>
  invoke<EnvironmentsView>("environment_weight", { id, weight });
export const environmentBalancing = (enabled: boolean) =>
  invoke<EnvironmentsView>("environment_balancing", { enabled });
export const environmentSshHosts = () => invoke<SshHost[]>("environment_ssh_hosts");
export const environmentWslDistros = () => invoke<Distro[]>("environment_wsl_distros");
export const environmentPlan = (action: Action) => invoke<Plan>("environment_plan", { action });
/** Starts what `ticket` was given for; the job's id. */
export const environmentRun = (ticket: string) => invoke<string>("environment_run", { ticket });
export const environmentJobs = () => invoke<JobSummary[]>("environment_jobs");
export const environmentJobEvents = (job: string, after: number) =>
  invoke<JobEvent[]>("environment_job_events", { job, after });
export const environmentJobCancel = (job: string) => invoke<void>("environment_job_cancel", { job });
/** Answers a question `ssh` asked, or declines it with null. The answer is kept nowhere. */
export const environmentJobAnswer = (job: string, prompt: string, answer: string | null) =>
  invoke<void>("environment_job_answer", { job, prompt, answer });
/** The agent command `startSession` takes to start a session on environment `id`. */
export const environmentLaunch = (id: string) => invoke<string[]>("environment_launch", { id });
/** Where a new session in `cwd` starts under the default environment and load balancing. */
export const environmentPlace = (cwd: string) => invoke<Placement>("environment_place", { cwd });
export const environmentHandoff = (session: string) => invoke<HandoffView>("environment_handoff", { session });

/** Hears every job's events until the returned function is called. */
export function onEnvironmentJob(heard: (event: JobEvent) => void): () => void {
  const stop = listen<JobEvent>("environment-job", (event) => heard(event.payload));
  return () => void stop.then((unlisten) => unlisten());
}
