// The commands of `ade/tauri/src/automations.rs`: scheduled tasks, webhook tasks and workflow runs. Rust keeps and
// decides everything; the pages read `automationsView` and the runs again whenever Rust says they changed. A webhook
// task's address is asked for only when the user wants to see it, and its signing secret is never sent back.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Cause,
  Choice_Serialize,
  DefinitionText_Serialize,
  Definition_Serialize,
  DeliveryOutcome,
  Delivery_Serialize,
  FilterOp,
  Filter_Serialize,
  ListenerView_Serialize,
  Question_Serialize,
  RunStatus,
  Run_Serialize,
  SendMode,
  SettingsPatch_Serialize,
  Settings_Serialize,
  Signature_Serialize,
  TaskDraft_Serialize,
  TaskView_Serialize,
  ThreadMode,
  Trigger_Serialize,
  Upcoming,
  View_Serialize,
  WebhookAddress_Serialize,
} from "./automations-bindings";

// The page reads these as Rust writes them, and sends them whole: every field present.
/** A task as the page gets it: what is saved, and what Rust works out for it. */
export type Task = TaskView_Serialize;
export type AutomationsView = View_Serialize;
export type Choice = Choice_Serialize;
export type Definition = Definition_Serialize;
export type DefinitionText = DefinitionText_Serialize;
export type Delivery = Delivery_Serialize;
export type Filter = Filter_Serialize;
export type ListenerView = ListenerView_Serialize;
export type Question = Question_Serialize;
// Values below the checkpoint belong to a user script. Render only validated labels.
export type Run = Run_Serialize & {
  checkpoint?: {
    name?: unknown;
    wait?: { channel?: unknown } | null;
    /** A step's own retry that is due next: how often each step was tried again. */
    retry?: { tries?: Record<string, number> } | null;
    history?: Record<string, unknown>;
    tags?: unknown;
    subject?: unknown;
  } | null;
};
export type Settings = Settings_Serialize;
export type SettingsPatch = SettingsPatch_Serialize;
export type Signature = Signature_Serialize;
export type TaskDraft = TaskDraft_Serialize;
export type Trigger = Trigger_Serialize;
export type WebhookAddress = WebhookAddress_Serialize;
export type { Cause, DeliveryOutcome, FilterOp, RunStatus, SendMode, ThreadMode, Upcoming };

export const AUTOMATIONS_KEY = "automations";

export const automationsView = () => invoke<AutomationsView>("automations_view");
export const saveTask = (draft: TaskDraft) => invoke<AutomationsView>("automation_task_save", { draft });
export const enableTask = (task: string, enabled: boolean) =>
  invoke<AutomationsView>("automation_task_enable", { task, enabled });
/** Moves the next run, once; the later ones keep their times. */
export const postponeTask = (task: string, at: number) =>
  invoke<AutomationsView>("automation_task_postpone", { task, at });
/** Leaves out the next run. */
export const skipTask = (task: string) => invoke<AutomationsView>("automation_task_skip", { task });
/** The runs ahead until `until`, by time. */
export const automationsUpcoming = (until: number) => invoke<Upcoming[]>("automations_upcoming", { until });
export const deleteTask = (task: string) => invoke<AutomationsView>("automation_task_delete", { task });
export const runTask = (task: string) => invoke<Run>("automation_task_run", { task });
/** The runs, newest first: of one task, or of workflows only. */
export const automationRuns = (task: string | null, workflows: boolean) =>
  invoke<Run[]>("automation_runs", { task, workflows });
export const webhookAddress = (task: string) => invoke<WebhookAddress>("automation_webhook_address", { task });
export const rotateWebhook = (task: string) => invoke<WebhookAddress>("automation_webhook_rotate", { task });
export const webhookDeliveries = (task: string) => invoke<Delivery[]>("automation_deliveries", { task });
export const setAutomationSettings = (patch: Partial<SettingsPatch>) =>
  invoke<AutomationsView>("automation_settings", {
    patch: { webhooks: null, workflows: null, skipped_runs_kept: null, ...patch },
  });

export const importCandidates = () => invoke<string[]>("workflow_import", { file: null, expected: null });
export const previewWorkflowImport = (file: string) =>
  invoke<DefinitionText>("workflow_import", { file, expected: null });
export const importWorkflow = (file: string, expected: string) =>
  invoke<Definition>("workflow_import", { file, expected });
export const workflowDefinitions = () => invoke<Definition[]>("workflow_definitions");
export const workflowDefinition = (file: string) => invoke<DefinitionText>("workflow_definition", { file });
/** `expected` is the hash the page read, or null for a new file; Rust refuses to overwrite anything else. */
export const saveWorkflowDefinition = (file: string, text: string, expected: string | null, enableTriggers = false) =>
  invoke<Definition>("workflow_definition_save", { file, text, expected, enableTriggers });
export const deleteWorkflowDefinition = (file: string) => invoke<void>("workflow_definition_delete", { file });
export const startWorkflow = (file: string, input: string, key: string | null, project: string, command: string[]) =>
  invoke<Run>("workflow_start", { file, input, key, project, command });
/** `choice` null withdraws the question. */
export const answerRun = (run: string, choice: string | null, reason: string | null) =>
  invoke<void>("workflow_run_answer", { run, choice, reason });
export const resumeRun = (run: string) => invoke<void>("workflow_run_resume", { run });
export const cancelRun = (run: string, reason: string | null) => invoke<void>("workflow_run_cancel", { run, reason });

/** Calls `changed` whenever a task, a run or a setting changed in Rust; returns how to stop. */
export function onAutomations(changed: () => void): () => void {
  const stop = listen("automations", changed);
  return () => void stop.then((unlisten) => unlisten());
}
