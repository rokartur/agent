const SHELLS = /^(?:sh|bash|zsh|fish|shell|powershell|pwsh)$/i;

/** The command a finished shell fence holds, when a terminal can take it as one line; null otherwise. */
export function runnableCommand(language: string, code: string) {
  const command = code.trim();
  // An invisible format character, such as a bidi override, would make the terminal get another command than shown.
  if (!SHELLS.test(language) || !command || command.endsWith("\\") || /[\p{Cc}\p{Cf}]/u.test(code)) return null;
  return command;
}
