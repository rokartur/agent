/** What Agent's own approval before a push names: the branch, the hook files and the hooks Git's configuration defines. */
export type PushHooksAsked = { branch: string; files: string[]; commands: { name: string; command: string }[] };

/** The hooks a permission request asks to run; null for any other request. */
export function pushHooks(tool: unknown): PushHooksAsked | null {
  const asked = (tool as { _meta?: { ade?: { pushHooks?: Partial<PushHooksAsked> } } } | null)?._meta?.ade?.pushHooks;
  if (typeof asked?.branch !== "string") return null;
  const { branch, files, commands } = asked;
  return { branch, files: Array.isArray(files) ? files : [], commands: Array.isArray(commands) ? commands : [] };
}
