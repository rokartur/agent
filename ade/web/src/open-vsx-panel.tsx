import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { installThemes, searchThemes, type Extension } from "./open-vsx";
import type { Theme } from "./appearance-themes";
import { useTranslation } from "./internationalization";

export function OpenVsxPanel({ existing, install }: { existing: Theme[]; install: (themes: Theme[]) => void }) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const [term, setTerm] = useState("");
  const [busy, setBusy] = useState<Extension | null>(null);
  const [error, setError] = useState("");
  const active = useRef<AbortController | null>(null);
  useEffect(() => () => active.current?.abort(), []);
  const search = useQuery({
    queryKey: ["open-vsx", term],
    queryFn: ({ signal }) => searchThemes(term, signal),
    enabled: !!term,
    retry: false,
    staleTime: 60000,
    refetchOnWindowFocus: false,
  });
  const submit = () => {
    if (!text.trim() || busy || search.isFetching) return;
    setError("");
    if (term === text.trim()) void search.refetch();
    else setTerm(text.trim());
  };
  const add = async (row: Extension) => {
    const request = new AbortController();
    active.current = request;
    setBusy(row);
    setError("");
    try {
      const themes = await installThemes(row, existing, request.signal);
      if (!request.signal.aborted) install(themes);
    } catch (e) {
      if (!request.signal.aborted) setError(String(e instanceof Error ? e.message : e));
    } finally {
      if (active.current === request) {
        setBusy(null);
        active.current = null;
      }
    }
  };
  return (
    <section aria-label="Open VSX" className="flex flex-col gap-2">
      <div className="flex items-end gap-2">
        <Input
          label="Search Open VSX"
          value={text}
          maxLength={100}
          onChange={(event) => setText(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              event.stopPropagation();
              submit();
            }
          }}
        />
        <Button variant="secondary" size="sm" disabled={!text.trim() || !!busy || search.isFetching} onClick={submit}>
          {search.isFetching ? "Searching…" : t("Search")}
        </Button>
      </div>
      {(error || search.error) && (
        <p role="alert" className="text-sm text-danger">
          {error || search.error?.message}
        </p>
      )}
      {search.data?.length === 0 && <p role="status">No themes with a supported license found.</p>}
      {!!search.data?.length && (
        <ul className="max-h-44 overflow-y-auto">
          {search.data.map((row) => (
            <li key={row.publisher + "." + row.name} className="flex items-center justify-between gap-2 py-1">
              <div className="min-w-0">
                <div className="truncate">{row.title}</div>
                <div className="text-xs text-secondary">
                  {row.publisher} · {row.version} · {row.license}
                </div>
              </div>
              {row === busy ? (
                <Button variant="ghost" size="sm" onClick={() => active.current?.abort()}>
                  {t("Cancel")}
                </Button>
              ) : (
                <Button
                  variant="secondary"
                  size="sm"
                  disabled={!!busy}
                  aria-label={"Install " + row.title}
                  onClick={() => void add(row)}
                >
                  Install
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
