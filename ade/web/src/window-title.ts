/** `project / thread`, as T3 Code names its window. For screen readers the status and the thread come first. */
export function windowTitle(thread: string, project: string, reader?: { status: string }) {
  if (!thread) return "Agent";
  if (!reader) return project ? `${project} / ${thread}` : thread;
  const context = project ? `${thread} - ${project}` : thread;
  return reader.status ? `${reader.status}: ${context}` : context;
}
