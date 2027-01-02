import { useState } from "react";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { motion } from "motion/react";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import { spring } from "./motion";
import { SettingResetButton, SettingsRow } from "./settings-layout";
import { isKnown, itemId, lines, moveLayoutItem, resolveLayout, type StoredLayout } from "./sidebar-layout";
import { useSidebarPrefs } from "./sidebar-prefs";
import { useTranslation } from "./internationalization";

/** Appearance → Interface: what a thread's row in the sidebar shows and where. */
export function SidebarLayoutRow() {
  const [prefs, set] = useSidebarPrefs();
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const t = useTranslation();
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
  const title = t("Sidebar thread rows");
  const description = t("Choose what sidebar thread cards show, and where.");
  const problem = error && <p role="alert">{error}</p>;
  return (
    <>
      <SettingsRow
        id="sidebar-row-layout"
        title={title}
        description={description}
        status={!open && problem}
        reset={
          Object.keys(prefs.rowLayout).length > 0 && (
            <SettingResetButton label={t("Reset sidebar thread rows to default")} onReset={() => void save({})} />
          )
        }
        control={
          <Button size="sm" variant="secondary" className="w-40" onClick={() => setOpen(true)}>
            {t("Customize")}
          </Button>
        }
      />
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogPopup size="xl">
          <DialogHeader title={title} description={description} />
          <DialogBody>
            <Fields stored={prefs.rowLayout} busy={busy} save={(value) => void save(value)} />
            {problem}
            <div className="flex justify-end pt-2">
              <Button onClick={() => setOpen(false)}>{t("Done")}</Button>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}

function Fields({ stored, busy, save }: { stored: StoredLayout; busy: boolean; save: (value: StoredLayout) => void }) {
  const t = useTranslation();
  const layout = resolveLayout(stored);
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
  return (
    <fieldset disabled={busy} className="flex flex-col gap-2 py-2">
      {lines.map((line) => (
        <div key={line}>
          <h4 className="text-xs text-secondary">{labels[line]}</h4>
          {layout[line].map((token, index) => {
            const id = itemId(token);
            if (!isKnown(token)) return null;
            const label = names[id] ?? id;
            // Spacers are all alike: which one of them it is.
            const nth = layout[line].slice(0, index).filter((each) => each === token).length;
            const forms =
              id === "title"
                ? ["truncate", "wrap"]
                : id === "branch" || id === "environment"
                  ? ["wide", "compact"]
                  : [];
            return (
              <motion.div
                key={id + nth}
                layout="position"
                transition={spring.smooth}
                className="flex items-center gap-1 py-1"
              >
                <span className="flex-1">{label}</span>
                {forms.length > 0 && (
                  <ChoiceSelect
                    small
                    label={label + " · " + t("Style")}
                    disabled={busy}
                    value={token.split(":")[1] ?? forms[0]!}
                    options={forms.map((form) => ({ value: form, label: formNames[form]! }))}
                    onChange={(form) => {
                      const next = structuredClone(layout);
                      next[line][index] = id + ":" + form;
                      save(next);
                    }}
                  />
                )}
                <ChoiceSelect
                  small
                  label={label + " · " + t("Line")}
                  disabled={busy}
                  value={line}
                  options={lines
                    .filter((l) => l !== "hidden" || !["title", "spacer"].includes(id))
                    .map((l) => ({ value: l, label: labels[l] }))}
                  onChange={(to) => save(moveLayoutItem(layout, line, index, to))}
                />
                <Button
                  size="icon-sm"
                  variant="secondary"
                  aria-label={t("Move up") + " · " + label}
                  disabled={!index}
                  onClick={() => save(moveLayoutItem(layout, line, index, line, index - 1))}
                >
                  <Icon name="arrow-up" className="size-3.5" />
                </Button>
                <Button
                  size="icon-sm"
                  variant="secondary"
                  aria-label={t("Move down") + " · " + label}
                  disabled={index === layout[line].length - 1}
                  onClick={() => save(moveLayoutItem(layout, line, index, line, index + 1))}
                >
                  <Icon name="arrow-down" className="size-3.5" />
                </Button>
                {id === "spacer" && (
                  <Button
                    size="icon-sm"
                    variant="secondary"
                    aria-label={t("Remove spacer")}
                    onClick={() => {
                      const next = structuredClone(layout);
                      next[line].splice(index, 1);
                      save(next);
                    }}
                  >
                    <Icon name="close" className="size-3.5" />
                  </Button>
                )}
              </motion.div>
            );
          })}
        </div>
      ))}
      <label>
        <input
          type="checkbox"
          checked={!!layout.keep?.length}
          onChange={(event) => save({ ...layout, keep: event.target.checked ? ["middle", "bottom"] : [] })}
        />{" "}
        {t("Keep empty lines")}
      </label>
      <Button
        size="sm"
        variant="secondary"
        disabled={lines.flatMap((line) => layout[line]).filter((token) => token === "spacer").length >= 6}
        onClick={() => save({ ...layout, top: [...layout.top, "spacer"] })}
      >
        {t("Add spacer")}
      </Button>
      <Button size="sm" variant="secondary" onClick={() => save({})}>
        {t("Reset row layout")}
      </Button>
    </fieldset>
  );
}
