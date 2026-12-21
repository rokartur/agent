// The doctor commands (ade/tauri/src/doctor.rs): the check of Agent's store, the repairs the running store allows, and
// the Agent CLI's own `agent doctor`. Nothing here runs by itself: the check only reads, and each repair or account
// check is one the user asked for.
import { invoke } from "@tauri-apps/api/core";
import type {
  AccountLine,
  AccountState,
  AccountsOutcome,
  AccountsReport_Serialize as AccountsReport,
  Finding_Serialize as Finding,
  FindingKind,
  Repair,
  RepairId,
  RepairOutcome_Serialize as RepairOutcome,
  Report_Serialize as Report,
  Severity,
} from "./doctor-bindings";

export type {
  AccountLine,
  AccountState,
  AccountsOutcome,
  AccountsReport,
  Finding,
  FindingKind,
  Repair,
  RepairId,
  RepairOutcome,
  Report,
  Severity,
};

/** Reads the store this window runs on and says what is wrong with it. It changes nothing, so it runs while Agent runs. */
export const doctorInspect = () => invoke<Report>("doctor_inspect");

/** Runs the chosen repairs the running store allows, then checks the store again. */
export const doctorRepair = (repairs: RepairId[]) => invoke<RepairOutcome>("doctor_repair", { repairs });

/** Runs `agent doctor`, or `agent doctor --provider <provider>`: one line per saved account. */
export const doctorAccounts = (provider?: string) =>
  invoke<AccountsReport>("doctor_accounts", { provider: provider ?? null });

export const DOCTOR_KEY = ["doctor", "report"] as const;
