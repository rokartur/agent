// The saved views of a list: its search, filters and order under a name. After T3 Code's SavedViewsMenu.tsx at
// 146d4b69. Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { forgeSettings, forgeSettingsSave, type ForgeKind, type ForgeView } from "./forge-ipc";
import { filtersOf, viewMatches, viewNameError, viewOf, type Filters } from "./forge-list-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

export function ViewsMenu({
  kind,
  filters,
  apply,
}: {
  kind: ForgeKind;
  filters: Filters;
  apply: (filters: Filters) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const [picked, setPicked] = useState("");
  /** The name being typed; `old` is the view it renames. */
  const [editor, setEditor] = useState<{ old?: string; name: string }>();
  const pulls = kind === "pull_requests";
  const views = (settings.data?.views ?? []).filter((view) => view.kind === kind);
  const chosen = views.find((view) => view.name === picked) ?? views.find((view) => viewMatches(view, kind, filters));
  const modified = !!chosen && !viewMatches(chosen, kind, filters);
  const problem = editor ? viewNameError(editor.name, views, editor.old) : "";

  const store = async (change: (views: ForgeView[]) => ForgeView[]) => {
    try {
      // Another window may have saved since: change what is stored now, not what is shown.
      const stored = await forgeSettings();
      const own = change(stored.views.filter((view) => view.kind === kind));
      const others = stored.views.filter((view) => view.kind !== kind);
      client.setQueryData(["forge-settings"], await forgeSettingsSave({ ...stored, views: [...others, ...own] }));
      return true;
    } catch (failure) {
      notify({
        type: "error",
        title: t(pulls ? "Could not save PR views" : "Could not save issue views"),
        description: String(failure),
      });
      return false;
    }
  };
  const save = async () => {
    if (!editor || problem) return;
    const name = editor.name.trim();
    const saved = await store((own) =>
      editor.old
        ? own.map((view) => (view.name === editor.old ? { ...view, name } : view))
        : [...own, viewOf(name, kind, filters)],
    );
    if (!saved) return;
    setPicked(name);
    setEditor(undefined);
  };
  const title = editor?.old
    ? t(pulls ? "Rename PR view" : "Rename issue view")
    : t(pulls ? "Save PR view" : "Save issue view");
  return (
    <>
      <Menu>
        <MenuTrigger
          aria-label={t(pulls ? "Saved pull request views" : "Saved issue views")}
          title={chosen?.name}
          disabled={!settings.data}
          className={buttonClass({ variant: "secondary" })}
        >
          <Icon name="bookmark" className="-mx-0.5 size-4 text-muted" />
          <span className="max-w-40 truncate">{chosen?.name ?? t("Views")}</span>
          {modified && <span aria-label={t("Modified view")}>*</span>}
          <Icon name="chevron-down" className="-mx-0.5 size-3 text-muted" />
        </MenuTrigger>
        <MenuContent>
          {views.map((view) => (
            <MenuItem
              key={view.name}
              onSelect={() => {
                setPicked(view.name);
                apply(filtersOf(view, kind));
              }}
            >
              <Icon name={view === chosen && !modified ? "check" : "bookmark"} className="size-4 text-muted" />
              <span className="max-w-72 min-w-0 truncate">{view.name}</span>
            </MenuItem>
          ))}
          {views.length > 0 && <MenuSeparator />}
          <MenuItem onSelect={() => setEditor({ name: "" })}>
            <Icon name="plus" className="size-4 text-muted" />
            {t("Save current view…")}
          </MenuItem>
          {modified && (
            <MenuItem
              onSelect={() =>
                void store((own) =>
                  own.map((view) => (view.name === chosen.name ? viewOf(view.name, kind, filters) : view)),
                )
              }
            >
              {t("Update saved view")}
            </MenuItem>
          )}
          {chosen && (
            <>
              <MenuItem onSelect={() => setEditor({ old: chosen.name, name: chosen.name })}>
                {t("Rename view…")}
              </MenuItem>
              <MenuItem
                variant="danger"
                onSelect={() => {
                  setPicked("");
                  void store((own) => own.filter((view) => view.name !== chosen.name));
                }}
              >
                {t("Delete view")}
              </MenuItem>
            </>
          )}
        </MenuContent>
      </Menu>
      <Dialog open={!!editor} onOpenChange={(open) => !open && setEditor(undefined)}>
        <DialogPopup>
          <DialogHeader title={title} description={t("Save your search, filters, and sort order on this device.")} />
          <DialogBody>
            <form
              className="flex flex-col gap-6"
              onSubmit={(event) => {
                event.preventDefault();
                void save();
              }}
            >
              <Input
                autoFocus
                label={t("View name")}
                maxLength={80}
                placeholder={t(pulls ? "PRs Requesting My Review" : "Issues Assigned to Me")}
                value={editor?.name ?? ""}
                error={editor?.name && problem ? t(problem) : undefined}
                onChange={(event) => setEditor((now) => now && { ...now, name: event.target.value })}
              />
              <div className="flex justify-end gap-2">
                <Button type="button" variant="secondary" onClick={() => setEditor(undefined)}>
                  {t("Cancel")}
                </Button>
                <Button type="submit" disabled={!!problem}>
                  {t("Save")}
                </Button>
              </div>
            </form>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}
