// What the composer sends while a permission request is open declines it, as in T3 Code: as the refusal's own words
// where the agent reads some, else as a plain refusal with the message after it.
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { notify } from "./add-project-toasts";
import { REJECT_WITH_NOTE } from "./approval-options";
import type { ChildApproval_Serialize as ChildApproval } from "./bindings";
import { msg, translate } from "./internationalization";
import { answer } from "./ipc";
import { platformContext } from "./keys-context";
import type { Row } from "./thread";

type Permission = Extract<Row, { kind: "permission" }>;

export const approvalsKey = (session: string) => ["child-approvals", session];

export const childApprovals = (parent: string) =>
  invoke<ChildApproval[]>("child_approvals", { parent, includeOwn: true });

/** The entry of the session's own open request, when its agent reads words with a refusal. */
export const ownApproval = (parent: string, open: Permission, items: readonly ChildApproval[] | undefined) =>
  open.subagent
    ? undefined
    : items?.find((item) => item.child === parent && item.feedback && item.title === open.title);

/** The refusal of a request, with `note` where one of its options takes it; null when no option refuses. */
export function refusal(options: Permission["options"], note: string) {
  const noted = note && options.find((option) => option.id === REJECT_WITH_NOTE);
  const option = noted || options.find((option) => option.kind === "reject_once" && option.id !== REJECT_WITH_NOTE);
  if (!option) return null;
  return {
    told: !!noted,
    value: {
      outcome: { outcome: "selected", optionId: option.id },
      ...(noted && { _meta: { agent: { note } } }),
    },
  };
}

/** Declines `request` with `text`: true once the agent has the words, false when they still have to be sent. */
export async function declineWith(session: string, request: Permission, text: string, files: number) {
  const note = files ? "" : text.trim();
  const refused = refusal(request.options, note);
  if (note && !refused?.told && platformContext().isDesktop) {
    const own = ownApproval(session, request, await childApprovals(session).catch(() => undefined));
    if (own) {
      await invoke("reject_with_feedback", { parent: session, child: own.child, token: own.token, text: note });
      notify({ type: "warning", title: translate("Denied {title}", { title: request.title }) });
      return true;
    }
  }
  if (!refused) return false;
  await answer(session, request.request, refused.value);
  notify({ type: "warning", title: translate("Denied {title}", { title: request.title }) });
  return refused.told;
}

/** What the composer says while a permission request is open; null when sending would not decline it. */
export function useDeclinePlaceholder(session: string, request: Row | undefined) {
  // Read by `ChildApprovals`; here only looked at.
  const { data } = useQuery<ChildApproval[]>({
    queryKey: approvalsKey(session),
    queryFn: () => childApprovals(session),
    enabled: false,
  });
  if (request?.kind !== "permission") return null;
  if (refusal(request.options, "-")?.told || ownApproval(session, request, data))
    return msg("Send feedback to decline this request");
  return refusal(request.options, "") ? msg("Send a message to decline and redirect the agent") : null;
}
