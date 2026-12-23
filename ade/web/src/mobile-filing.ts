// Filing a session from the paired device: pin, settle and archive with T3 Code's five-second Undo, and its place in
// Pinned and Active. Without the connection the change waits on this device (mobile-ipc.ts) and the row says Pending.
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useQueryClient } from "@tanstack/react-query";
import { fileSessions, moveBeside, restoreSessions, type Listing, type Row, type Section } from "./ipc";
import { filedListing } from "./mobile-ipc";
import { useConnection, useKnown } from "./mobile-runtime";
import { canOperate } from "./mobile-transport";
import { UNDO_MS } from "./sidebar-model";

/** T3 Code's words for a change that waits for the connection. */
export const PENDING = "Pending";
export const PENDING_HINT = "Waiting to sync with the computer";

type Undo = { run: () => void; until: number };
let latest: Undo | null = null;

/** Undoes the newest filing while its notice may still show; false when there is none, so the key goes on. */
export function undoLatestFiling(now = Date.now()) {
  if (!latest || latest.until <= now) return false;
  latest.run();
  return true;
}

export type Filable = Pick<Row, "id" | "title" | "section" | "archived">;

export function useFiling() {
  const client = useQueryClient();
  const { toast, dismiss } = useToastStack();
  const refresh = () => client.invalidateQueries({ queryKey: ["sidebar"] });
  /** Shows a change at once: reading the list again can wait on a connection that is just going away. */
  const show = (session: string, section: Section | null, archived: boolean) =>
    client.setQueriesData<Listing>({ queryKey: ["sidebar"] }, (listing) =>
      listing ? filedListing(listing, [{ session, section, archived }]) : listing,
    );
  /** Files `row` and offers Undo for five seconds. False when it could not. */
  return async (row: Filable, to: { section?: Section; archived?: boolean }, done: string) => {
    const archived = to.archived ?? row.archived;
    try {
      const filed = await fileSessions([row.id], to.section ?? null, archived);
      if (!filed.length) throw new Error("This session is not on the computer any more.");
      show(row.id, to.section ?? null, archived);
      void refresh();
      const undo: Undo = {
        until: Date.now() + UNDO_MS,
        run: () => {
          // Once: the key and the button lead here.
          if (undo.until === 0) return;
          undo.until = 0;
          if (latest === undo) latest = null;
          dismiss(notice);
          void restoreSessions(filed)
            .then(
              () => show(row.id, filed[0]!.section, filed[0]!.archived),
              (error: unknown) => void toast({ type: "error", title: "Undo failed", description: String(error) }),
            )
            .then(refresh);
        },
      };
      latest = undo;
      const notice = toast({
        type: "success",
        title: done,
        description: row.title || "New session",
        duration: UNDO_MS,
        action: { label: "Undo", onClick: undo.run },
      });
      return true;
    } catch (error) {
      void refresh();
      toast({ type: "error", title: "The session was not moved", description: String(error) });
      return false;
    }
  };
}

const ATTENTION = ["needs_you", "failed", "done"];

/** The rows `row` can trade places with: its section's, in order. Null where the list keeps no order for it. */
export function neighbours(listing: Listing | undefined, row: Row): { above?: Row; below?: Row } | null {
  if (row.nested || row.archived || (row.section !== "pinned" && row.section !== "active")) return null;
  const group = listing?.groups.find((group) => group.kind.kind === "section" && group.kind.section === row.section);
  // In Active, what needs a look stands on top by itself; Pinned always keeps the order given.
  const rows = (group?.rows ?? []).filter(
    (each) => !each.nested && (row.section === "pinned" || !ATTENTION.includes(each.status)),
  );
  const at = rows.findIndex((each) => each.id === row.id);
  return at === -1 ? null : { above: rows[at - 1], below: rows[at + 1] };
}

/** Moves a row beside a neighbour. It needs the connection: an order made elsewhere meanwhile would win anyway. */
export function useMove() {
  const client = useQueryClient();
  const { toast } = useToastStack();
  const known = useKnown();
  const online = useConnection().state === "online";
  const move = async (row: Row, beside: Row, after: boolean) => {
    try {
      await moveBeside(row.id, beside.id, after, row.section);
      toast({ type: "success", title: `Moved ${after ? "below" : "above"} ${beside.title || "New session"}` });
    } catch (error) {
      toast({ type: "error", title: "The session was not moved", description: String(error) });
    }
    await client.invalidateQueries({ queryKey: ["sidebar"] });
  };
  return { can: online && canOperate(known, "drop_session"), move };
}
