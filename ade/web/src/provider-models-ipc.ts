import { invoke } from "@tauri-apps/api/core";

/** What is saved about a provider's models, beside what the picker hides and orders. */
export type ProviderModels = {
  defaultModel: string;
  fallbackModel: string;
  customModels: string[];
  names: Record<string, string>;
};

export const providerModelsKey = (id: string) => ["provider-models", id];
export const providerModels = (id: string) => invoke<ProviderModels>("provider_agent_defaults", { id, models: true });
export const saveProviderModels = (id: string, models: ProviderModels) =>
  invoke<ProviderModels>("provider_save_agent_defaults", { id, value: { models } });
