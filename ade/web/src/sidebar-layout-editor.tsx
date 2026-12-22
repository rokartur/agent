import { useState } from "react";
import { Button } from "@rokartur/ui/button";
import { isKnown, itemId, lines, moveLayoutItem, resolveLayout, type Line, type StoredLayout } from "./sidebar-layout";
import { useSidebarPrefs } from "./sidebar-prefs";
import { useTranslation } from "./internationalization";

export function SidebarLayoutEditor() {
  const [prefs, set] = useSidebarPrefs();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const t = useTranslation();
  const layout = resolveLayout(prefs.rowLayout);
  const labels = { top: t("Top"), middle: t("Middle"), bottom: t("Bottom"), hidden: t("Hidden") };
  const formNames: Record<string, string> = {
    wrap: t("Wrap"),
    truncate: t("Truncate"),
    wide: t("Wide"),
    compact: t("Compact"),
  };
  const names: Record<string, string> = {
    title: t("Title"),
    projectIcon: t("Project icon"),
    projectName: t("Project name"),
    agents: t("Provider"),
    environment: t("Environment"),
    branch: t("Branch"),
    time: t("Time"),
    pullRequest: t("Pull request"),
    issues: t("Issues"),
    terminals: t("Terminals"),
    subagents: t("Subagents"),
    spacer: t("Spacer"),
  };
  const save = async (value: StoredLayout) => {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      await set("rowLayout", value);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  };
  return (
    <details data-testid="sidebar-row-layout">
      <summary>{t("Thread row layout")}</summary>
      <fieldset disabled={busy} className="flex flex-col gap-2 py-2">
        {lines.map((line) => (
          <div key={line}>
            <h4 className="text-xs text-secondary">{labels[line]}</h4>
            {layout[line].map((token, index) => {
              const id = itemId(token);
              if (!isKnown(token)) return null;
              const label = names[id] ?? id;
              const forms =
                id === "title"
                  ? ["truncate", "wrap"]
                  : id === "branch" || id === "environment"
                    ? ["wide", "compact"]
                    : [];
              return (
                <div key={token + index} className="flex items-center gap-1 py-1">
                  <span className="flex-1">{label}</span>
                  {forms.length > 0 && (
                    <select
                      aria-label={label + " · " + t("Style")}
                      className="sb-input"
                      value={token.split(":")[1] ?? forms[0]}
                      onChange={(event) => {
                        const next = structuredClone(layout);
                        next[line][index] = id + ":" + event.target.value;
                        void save(next);
                      }}
                    >
                      {forms.map((form) => (
                        <option key={form} value={form}>
                          {formNames[form]}
                        </option>
                      ))}
                    </select>
                  )}
                  <select
                    aria-label={label + " · " + t("Line")}
                    className="sb-input"
                    value={line}
                    onChange={(event) => void save(moveLayoutItem(layout, line, index, event.target.value as Line))}
                  >
                    {lines
                      .filter((l) => l !== "hidden" || !["title", "spacer"].includes(id))
                      .map((l) => (
                        <option key={l} value={l}>
                          {labels[l]}
                        </option>
                      ))}
                  </select>
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-label={t("Move up") + " · " + label}
                    disabled={!index}
                    onClick={() => void save(moveLayoutItem(layout, line, index, line, index - 1))}
                  >
                    ↑
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    aria-label={t("Move down") + " · " + label}
                    disabled={index === layout[line].length - 1}
                    onClick={() => void save(moveLayoutItem(layout, line, index, line, index + 1))}
                  >
                    ↓
                  </Button>
                  {id === "spacer" && (
                    <Button
                      size="sm"
                      variant="secondary"
                      aria-label={t("Remove spacer")}
                      onClick={() => {
                        const next = structuredClone(layout);
                        next[line].splice(index, 1);
                        void save(next);
                      }}
                    >
                      ×
                    </Button>
                  )}
                </div>
              );
            })}
          </div>
        ))}
        <label>
          <input
            type="checkbox"
            checked={!!layout.keep?.length}
            onChange={(event) => void save({ ...layout, keep: event.target.checked ? ["middle", "bottom"] : [] })}
          />{" "}
          {t("Keep empty lines")}
        </label>
        <Button
          size="sm"
          variant="secondary"
          disabled={lines.flatMap((line) => layout[line]).filter((token) => token === "spacer").length >= 6}
          onClick={() => void save({ ...layout, top: [...layout.top, "spacer"] })}
        >
          {t("Add spacer")}
        </Button>
        <Button size="sm" variant="secondary" onClick={() => void save({})}>
          {t("Reset row layout")}
        </Button>
      </fieldset>
      {error && <p role="alert">{error}</p>}
    </details>
  );
}
