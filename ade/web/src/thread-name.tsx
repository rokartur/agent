import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { ARCHIVED_ROWS, sessions } from "./ipc";

/** What to call the thread `id` now, and whether it can be opened. A deleted one is called `fallback`. */
export function useThreadName(id: string | undefined, fallback: string) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions, enabled: !!id });
  const thread = list.data?.find((session) => session.id === id);
  const unlisted = !!id && !!list.data && !thread;
  const archive = useQuery({ ...ARCHIVED_ROWS, enabled: unlisted });
  const archived = unlisted ? archive.data?.find((session) => session.id === id) : undefined;
  const name = thread?.title || archived?.title || fallback;
  return {
    name,
    label: archived ? t("{title} (archived)", { title: name }) : name,
    opens: !!id && !unlisted,
    known: !!list.data,
  };
}
