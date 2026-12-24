// The commands behind Settings → Tools. Every one reads or writes the Agent CLI's own files in Rust
// (`ade/tauri/src/tool_settings.rs`): no secret value comes back to the page, and only `toolSettingsPluginRun` runs a
// program, the real `agent plugin` command. Contract: plans/ade-t3-evidence/tool-settings.md.
import { invoke } from "@tauri-apps/api/core";
import type {
  EditHooksFile_Serialize as EditHooksFile,
  FoundServer_Serialize as FoundServer,
  HooksView_Serialize as HooksView,
  LspInput,
  LspRow,
  McpArgInput,
  McpSaveInput_Serialize as McpSaveInput,
  McpScope,
  McpServerRow_Serialize as McpServerRow,
  McpSpecView,
  PluginAction,
  PluginRow_Serialize as PluginRow,
  PluginSettingRow,
  PluginSettingValue,
  PluginValue,
  ProfileRow,
  SkillChange,
  SkillRow_Serialize as SkillRow,
  ToolHookInput,
  ToolHookRow_Serialize as ToolHookRow,
  ToolSettingsView_Serialize as ToolSettingsView,
} from "./bindings";

export type {
  EditHooksFile,
  FoundServer,
  HooksView,
  LspInput,
  LspRow,
  McpArgInput,
  McpSaveInput,
  McpScope,
  McpServerRow,
  McpSpecView,
  PluginAction,
  PluginRow,
  PluginSettingRow,
  PluginSettingValue,
  PluginValue,
  ProfileRow,
  SkillChange,
  SkillRow,
  ToolHookInput,
  ToolHookRow,
  ToolSettingsView,
};

/** Everything the page shows, for `project` (a folder path) or for this device alone. */
export function toolSettingsView(project: string | null): Promise<ToolSettingsView> {
  return invoke<ToolSettingsView>("tool_settings_view", { project });
}

/** Adds or edits a server; a project server written here is approved, since the user typed it. */
export function saveMcpServer(input: McpSaveInput): Promise<void> {
  return invoke("tool_settings_mcp_save", { input });
}

export function removeMcpServer(project: string | null, scope: McpScope, name: string): Promise<void> {
  return invoke("tool_settings_mcp_remove", { project, scope, name });
}

/** `here` switches the server for the project alone, in its `.agents/mcp.json`; otherwise `disabled_mcp` decides. */
export function setMcpServerEnabled(
  project: string | null,
  name: string,
  enabled: boolean,
  here: boolean,
): Promise<void> {
  return invoke("tool_settings_mcp_set_enabled", { project, name, enabled, here });
}

/** Approves the entry whose digest is `key`; refused when the project's files changed since the page read them. */
export function approveMcpServer(project: string, name: string, key: string): Promise<void> {
  return invoke("tool_settings_mcp_approve", { project, name, key });
}

/** Forgets the stored OAuth login of an HTTP server. Nothing is sent to the server. */
export function signOutMcpServer(project: string | null, name: string): Promise<void> {
  return invoke("tool_settings_mcp_sign_out", { project, name });
}

export function changeSkills(project: string | null, change: SkillChange): Promise<void> {
  return invoke("tool_settings_skills_change", { project, change });
}

export function setPluginEnabled(name: string, enabled: boolean): Promise<void> {
  return invoke("tool_settings_plugin_set_enabled", { name, enabled });
}

export function setPluginSetting(name: string, key: string, value: PluginValue): Promise<void> {
  return invoke("tool_settings_plugin_setting", { name, key, value });
}

/** `agent plugin install|update|remove <target>`; resolves to what the CLI printed. */
export function runPluginCommand(action: PluginAction, target: string): Promise<string> {
  return invoke<string>("tool_settings_plugin_run", { action, target });
}

export function saveToolHooks(beforeTool: ToolHookInput[], onStart: string[]): Promise<void> {
  return invoke("tool_settings_hooks_save", { beforeTool, onStart });
}

export function saveEditHooks(project: string, text: string): Promise<void> {
  return invoke("tool_settings_edit_hooks_save", { project, text });
}

/** `server: null` goes back to the CLI's built-in values for the language. */
export function saveLanguageServer(language: string, server: LspInput | null): Promise<void> {
  return invoke("tool_settings_lsp_save", { language, server });
}

export function setCodeMode(on: boolean): Promise<void> {
  return invoke("tool_settings_set_code_mode", { on });
}

export function setNativeWebSearch(on: boolean): Promise<void> {
  return invoke("tool_settings_set_native_web_search", { on });
}

export function setProjectTrust(project: string, trusted: boolean): Promise<void> {
  return invoke("tool_settings_set_trust", { project, trusted });
}

/** The CLI's question about files the project's instruction files import from outside it. */
export function setExternalImports(project: string, allowed: boolean): Promise<void> {
  return invoke("tool_settings_set_external_imports", { project, allowed });
}
