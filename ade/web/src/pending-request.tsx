import { PermissionCard } from "./permission-card";
import { secretRequest } from "./secret-request";
import { SecretRequestCard } from "./secret-request-card";
import type { Row } from "./thread";

/** How the thread's open request is answered, in a window that may answer it. */
export type Answering = {
  /** Null while the agent that asked cannot hear an answer. */
  reply: ((request: unknown, value: unknown) => Promise<unknown>) | null;
  /** Goes to the composer, whose next message declines a permission request. */
  feedback: () => void;
};

/** Whether the open request of a thread has a card at its row. Any other question is asked over the composer. */
export const hasCard = (row: Row, answering: Answering | undefined) =>
  !!answering &&
  (row.kind === "permission" || (row.kind === "question" && !!answering.reply && secretRequest(row.schema) !== null));

export function PendingRequest({ session, row, answering }: { session: string; row: Row; answering: Answering }) {
  if (row.kind !== "permission" && row.kind !== "question") return null;
  const { reply, feedback } = answering;
  const send = reply && ((value: unknown) => reply(row.request, value));
  const key = JSON.stringify(row.request);
  if (row.kind === "permission") return <PermissionCard key={key} request={row} onReply={send} onFeedback={feedback} />;
  const secret = secretRequest(row.schema);
  if (!secret || !send) return null;
  return <SecretRequestCard key={key} session={session} reason={row.message} request={secret} onReply={send} />;
}
