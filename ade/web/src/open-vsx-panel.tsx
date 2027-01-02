import { Button } from "@rokartur/ui/button";
import { SearchField } from "@rokartur/ui/search-field";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import { installThemes, searchThemes, type Extension } from "./open-vsx";
import type { Theme } from "./appearance-themes";
import { useTranslation } from "./internationalization";

const SUGGESTED = ["Dracula", "Catppuccin", "Nord", "Tokyo Night"];

export function OpenVsxPanel({ existing, install }: { existing: Theme[]; install: (themes: Theme[]) => void }) {
  const t = useTranslation();
  const heading = useId();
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
  const submit = (next: string) => {
    if (!next.trim() || busy || search.isFetching) return;
    setError("");
    if (term === next.trim()) void search.refetch();
    else setTerm(next.trim());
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
    <section aria-labelledby={heading} className="flex flex-col gap-3">
      <div>
        <h3 id={heading} className="text-sm font-medium">
          {t("Search community themes")}
        </h3>
        <p className="mt-0.5 text-xs text-muted">{t("Find open-source themes from Open VSX.")}</p>
      </div>
      <SearchField
        label={t("Search Open VSX")}
        hideLabel
        placeholder={t("Search themes...")}
        value={text}
        maxLength={100}
        onValueChange={setText}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.nativeEvent.isComposing) {
            event.preventDefault();
            event.stopPropagation();
            submit(text);
          }
        }}
      />
      <div className="flex flex-wrap items-center gap-1.5">
        <p className="text-xs text-muted">{t("Popular")}</p>
        {SUGGESTED.map((name) => (
          <Button
            key={name}
            size="sm"
            variant="ghost"
            className="pointer-fine:min-h-6! px-2 text-xs"
            disabled={!!busy}
            onClick={() => {
              setText(name);
              submit(name);
            }}
          >
            {name}
          </Button>
        ))}
        {search.isFetching && (
          <p role="status" className="ms-auto text-xs text-muted">
            {t("Searching…")}
          </p>
        )}
      </div>
      {(error || search.error) && (
        <p role="alert" className="text-sm text-danger">
          {t(error || search.error?.message || "")}
        </p>
      )}
      {search.data?.length === 0 && (
        <p role="status" className="rounded-surface border border-dashed border-border px-3 py-8 text-center text-sm">
          {t("No themes with a supported license found.")}
        </p>
      )}
      {!!search.data?.length && (
        <ul className="grid max-h-52 gap-2 overflow-y-auto sm:grid-cols-2">
          {search.data.map((row) => (
            <li
              key={row.publisher + "." + row.name}
              className="flex min-w-0 flex-col items-start gap-3 rounded-panel border border-border/70 bg-surface-raised/60 p-3"
            >
              <div className="w-full min-w-0">
                <div className="truncate text-sm font-medium">{row.title}</div>
                <div className="truncate text-xs text-muted">
                  {row.publisher} · {row.version} · {row.license}
                </div>
              </div>
              {row === busy ? (
                <Button
                  variant="ghost"
                  size="sm"
                  className="ms-auto pointer-fine:min-h-6! px-2 text-xs"
                  onClick={() => active.current?.abort()}
                >
                  {t("Cancel")}
                </Button>
              ) : (
                <Button
                  variant="secondary"
                  size="sm"
                  className="ms-auto pointer-fine:min-h-6! px-2 text-xs"
                  disabled={!!busy}
                  aria-label={t("Install {name}", { name: row.title })}
                  onClick={() => void add(row)}
                >
                  {t("Install")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
