// Settings → Projects → Repositories: the folders a project works in beside its own, attached one by one or from a
// VS Code workspace file. Adapted from T3 Code, apps/web/src/components/settings/ProjectRepositoriesSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { pickFolder } from "./project-sources-ipc";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { folderName } from "./settings-scope";

type FolderChange = { preview?: string; add?: string[]; remove?: string };
type FolderList = { detected: string[]; attached: string[]; proposed: string[]; skipped: string[] };

export function ProjectFolders({ project }: { project: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [adding, setAdding] = useState(false);
  const key = ["project-folders", project];
  const request = (change: FolderChange) => invoke<FolderList>("project_folders", { project, ...change });
  const query = useQuery({ queryKey: key, queryFn: () => request({}) });
  const change = useMutation({
    mutationFn: request,
    onSuccess: () =>
      Promise.all(
        [key, ["worktree-options", project], ["worktree-plan", project], ["other-repositories"]].map((queryKey) =>
          client.invalidateQueries({ queryKey }),
        ),
      ),
    onError: (error, { remove }) =>
      notify({
        type: "error",
        title: remove ? t("Failed to remove folder") : t("Failed to add folder"),
        description: String(error),
      }),
  });
  const { detected = [], attached = [] } = query.data ?? {};
  const row = (path: string, removable: boolean) => (
    <SettingsRow
      key={path}
      title={folderName(path)}
      description={
        <code dir="ltr" className="block max-w-full truncate font-mono" title={path}>
          {path}
        </code>
      }
      control={
        removable && (
          <Button
            size="sm"
            variant="ghost"
            disabled={change.isPending}
            aria-label={t("Remove {name} from the project", { name: folderName(path) })}
            onClick={() => change.mutate({ remove: path })}
          >
            {t("Remove")}
          </Button>
        )
      }
    />
  );
  return (
    <SettingsSection id="project-repositories" title={t("Repositories")}>
      <SettingsGroup>
        <SettingsRow
          title={t("This computer")}
          description={project}
          control={
            <Button
              size="sm"
              variant="secondary"
              className="pointer-fine:min-h-6! px-2 text-xs"
              disabled={change.isPending}
              onClick={() => setAdding(true)}
            >
              <Icon name="plus" className="size-3.5" />
              {t("Add folder")}
            </Button>
          }
        />
        {query.isSuccess && detected.length + attached.length === 0 && (
          <p className="px-3 py-2 text-sm text-muted sm:px-4">
            {t(
              "Repositories inside this folder are part of the project as soon as they are there. Add a folder to bring in one from somewhere else.",
            )}
          </p>
        )}
        {detected.map((path) => row(path, false))}
        {attached.map((path) => row(path, true))}
        {query.isError && (
          <p role="alert" className="settings-note py-2 text-warning">
            {String(query.error)}
          </p>
        )}
      </SettingsGroup>
      {adding && (
        <AddFolderDialog
          project={project}
          read={(path) => request({ preview: path })}
          add={async (paths) => {
            await change.mutateAsync({ add: paths });
            setAdding(false);
          }}
          busy={change.isPending}
          close={() => setAdding(false)}
        />
      )}
    </SettingsSection>
  );
}

function AddFolderDialog({
  project,
  read,
  add,
  busy,
  close,
}: {
  project: string;
  /** What a workspace file offers. */
  read: (path: string) => Promise<FolderList>;
  add: (paths: string[]) => Promise<void>;
  busy: boolean;
  close: () => void;
}) {
  const t = useTranslation();
  const [path, setPath] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const preview = useMutation({ mutationFn: read, onSuccess: (found) => setSelected(found.proposed) });
  const typed = path.trim();
  const change = (next: string) => {
    setPath(next);
    preview.reset();
  };
  const pick = useMutation({
    mutationFn: () => pickFolder(project),
    onSuccess: (picked) => picked && change(picked),
  });
  const offered = preview.data;
  const reads = typed.endsWith(".code-workspace") && !offered;
  const failure = preview.error ?? pick.error;
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && close()}>
      <DialogPopup className="w-[min(100%-2rem,32rem)]">
        <form
          onSubmit={(event) => {
            event.preventDefault();
            if (reads) preview.mutate(typed);
            // The toast already says what failed; the dialog keeps the path.
            else void add(offered ? selected : [typed]).catch(() => undefined);
          }}
        >
          <DialogHeader
            title={t("Add folder")}
            description={t(
              "Git repositories get their own checkout in each worktree. Any other folder is linked, so edits change the original files.",
            )}
          />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <div className="flex items-end gap-2">
                <div className="min-w-0 flex-1">
                  <Input
                    label={t("Folder path")}
                    description={t("A .code-workspace file offers the folders it lists.")}
                    className="font-mono"
                    autoFocus
                    autoComplete="off"
                    spellCheck={false}
                    placeholder="/path/to/repository"
                    value={path}
                    onChange={(event) => change(event.target.value)}
                  />
                </div>
                <Button
                  type="button"
                  variant="secondary"
                  className="mb-6"
                  disabled={pick.isPending}
                  onClick={() => pick.mutate()}
                >
                  {t("Browse…")}
                </Button>
              </div>
              {offered?.proposed.length === 0 && (
                <p className="text-sm text-muted">{t("No new folders in this file.")}</p>
              )}
              {offered?.proposed.map((dir) => (
                <Checkbox
                  key={dir}
                  label={dir}
                  checked={selected.includes(dir)}
                  onCheckedChange={(on) => setSelected(on ? [...selected, dir] : selected.filter((one) => one !== dir))}
                />
              ))}
              {!!offered?.skipped.length && (
                <p role="status" className="text-xs text-muted">
                  {t("Skipped, missing or unsupported: {folders}", { folders: offered.skipped.join(", ") })}
                </p>
              )}
              {failure && (
                <p role="alert" className="text-sm text-danger">
                  {String(failure)}
                </p>
              )}
            </div>
            <DialogFooter>
              <Button type="button" variant="secondary" disabled={busy} onClick={close}>
                {t("Cancel")}
              </Button>
              <Button
                type="submit"
                loading={busy || preview.isPending}
                disabled={!typed || (!!offered && selected.length === 0)}
              >
                {reads ? t("Review workspace") : t("Add folder")}
              </Button>
            </DialogFooter>
          </DialogBody>
        </form>
      </DialogPopup>
    </Dialog>
  );
}
