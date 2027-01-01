// The projects page (#511): every project the sidebar lists, a folder added as one, and the selected project's
// overrides. An empty field inherits; its placeholder says what and from where. A field writes when it loses focus.
import { ProjectIconPicker } from "./project-icon-picker";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { RowLight } from "@rokartur/ui/row-light";
import { invoke } from "@tauri-apps/api/core";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useState } from "react";
import { useTranslation } from "./internationalization";
import { addProject, archivedProjects, setProjectArchived, projectForm, projects, saveProjectField } from "./ipc";

const WorktreeInventory = lazy(async () => ({ default: (await import("./worktrees.tsx")).WorktreeInventory }));

export function ProjectsPage({ selected: first, close }: { selected: string | undefined; close: () => void }) {
  const t = useTranslation();
  const [selected, setSelected] = useState(first);
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  const list = useQuery({ queryKey: ["projects"], queryFn: projects });
  const archive = useQuery({ queryKey: ["projects", "archive"], queryFn: archivedProjects });
  const archived = archive.data?.some((item) => item.path === selected);
  const form = useQuery({
    queryKey: ["project-form", selected],
    queryFn: () => projectForm(selected!),
    enabled: selected !== undefined,
  });
  const client = useQueryClient();
  const changed = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: ["projects"] }),
      client.invalidateQueries({ queryKey: ["project-form"] }),
      client.invalidateQueries({ queryKey: ["sidebar"] }),
    ]);
  const toggleArchive = useMutation({
    mutationFn: ({ path, next }: { path: string; next: boolean }) => setProjectArchived(path, next),
    onSuccess: changed,
    onError: (failure) => setError(String(failure)),
    onMutate: () => setError(""),
  });
  const add = async () => {
    try {
      setSelected(await addProject(folder));
      setFolder("");
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    await changed();
  };
  const save = async (field: number | null, text: string) => {
    try {
      if (await saveProjectField(selected!, field, text)) await changed();
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
  };
  const shown = form.data;
  return (
    <section
      aria-label={t("Projects")}
      className="flex min-h-0 flex-1 flex-col gap-3 p-4"
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.nativeEvent.isComposing) return;
        const target = event.target as HTMLElement;
        // React sends the keys of the worktree dialogs here too, though they stand outside the page.
        if (!event.currentTarget.contains(target)) return;
        // A field saves as it loses the focus.
        target.blur();
        close();
      }}
    >
      <header className="flex items-end gap-2">
        <h1 className="flex-1 text-lg font-semibold">{t("Projects")}</h1>
        {/* shortcut: a typed path stands in for the folder picker until the Tauri app has a native dialog. */}
        <Input label="Folder" value={folder} onChange={(event) => setFolder(event.target.value)} className="w-96" />
        <Button variant="secondary" disabled={!folder.trim()} onClick={() => void add()}>
          {t("Add project")}
        </Button>
        <Button variant="ghost" onClick={close}>
          {t("Done")}
        </Button>
      </header>
      {(error || shown?.error) && <p className="text-sm text-danger">{error || shown?.error}</p>}
      <div className="flex min-h-0 flex-1 gap-4">
        <nav aria-label="Project list" className="relative flex w-56 flex-none flex-col gap-0.5 overflow-y-auto">
          <RowLight className="bg-selected" />
          {[list, archive].map((query, index) => (
            <div key={index} className="flex flex-col gap-0.5">
              {index === 1 && !!query.data?.length && (
                <h2 className="px-2 pt-3 text-xs text-secondary">Archived projects</h2>
              )}
              {query.isError && <p role="alert">{String(query.error)}</p>}
              {query.data?.map((project) => (
                <button
                  key={project.path}
                  aria-current={project.path === selected ? "true" : undefined}
                  data-active={project.path === selected || undefined}
                  onClick={() => setSelected(project.path)}
                  className="relative flex flex-col rounded-md px-2 py-1 text-left not-data-active:hover:bg-hover focus-visible:[--focus-outline-offset:-2px]"
                >
                  <span className="truncate text-sm">{project.name}</span>
                  <span className="truncate text-xs text-secondary">{project.path}</span>
                </button>
              ))}
            </div>
          ))}
        </nav>
        {shown ? (
          <form
            key={selected}
            aria-label={selected}
            onSubmit={(event) => event.preventDefault()}
            className="flex max-w-xl min-w-0 flex-1 flex-col gap-3 overflow-y-auto pe-2"
          >
            <p className="text-sm font-medium">{selected}</p>
            {selected && <ProjectIconPicker path={selected} label={shown.name || shown.name_placeholder} />}
            {selected && archived !== undefined && (archived || list.data?.some((item) => item.path === selected)) && (
              <div className="flex items-center justify-between gap-3">
                <p className="text-xs text-secondary">
                  {archived ? "Hidden from project pickers." : "Archive to hide this project from pickers."} Files and
                  sessions are kept.
                </p>
                <Button
                  type="button"
                  variant="secondary"
                  disabled={toggleArchive.isPending}
                  onClick={() => toggleArchive.mutate({ path: selected, next: !archived })}
                >
                  {archived ? "Unarchive project" : "Archive project"}
                </Button>
              </div>
            )}
            <ProjectInput
              label={t("Name")}
              value={shown.name}
              placeholder={shown.name_placeholder}
              save={(text) => save(null, text)}
            />
            {shown.fields.map((field, at) => (
              <ProjectInput
                key={field.label}
                label={field.label}
                value={field.value}
                placeholder={field.placeholder}
                save={(text) => save(at, text)}
              />
            ))}
            {selected && <ProjectFolders key={selected} project={selected} />}
            {selected && (
              <details className="pb-6 text-sm">
                <summary className="cursor-pointer font-medium">Worktrees and script approvals</summary>
                <Suspense fallback={<p role="status">Reading worktrees…</p>}>
                  <WorktreeInventory key={selected} project={selected} />
                </Suspense>
              </details>
            )}
          </form>
        ) : (
          <p className="text-sm text-secondary">Pick a project to change its settings, or add a folder.</p>
        )}
      </div>
    </section>
  );
}

function ProjectInput({
  label,
  value,
  placeholder,
  save,
}: {
  label: string;
  value: string;
  placeholder: string;
  save: (text: string) => Promise<void>;
}) {
  return (
    <Input
      label={label}
      defaultValue={value}
      placeholder={placeholder}
      onBlur={(event) => void save(event.target.value)}
      onKeyDown={(event) => {
        if (event.key === "Enter") void save(event.currentTarget.value);
      }}
    />
  );
}

type FolderChange = { preview?: string; add?: string[]; remove?: string };
type FolderList = { detected: string[]; attached: string[]; proposed: string[]; skipped: string[] };
function ProjectFolders({ project }: { project: string }) {
  const t = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const [path, setPath] = useState("");
  const [preview, setPreview] = useState<FolderList | null>(null);
  const [selected, setSelected] = useState<string[]>([]);
  const request = (change: FolderChange) => invoke<FolderList>("project_folders", { project, ...change });
  const key = ["project-folders", project];
  const query = useQuery({ queryKey: key, queryFn: () => request({}), enabled: expanded });
  const client = useQueryClient();
  const action = useMutation({
    mutationFn: request,
    onSuccess: async (result, change) => {
      setSelected([]);
      if (change.preview) {
        setPreview(result);
        return;
      }
      setPath("");
      setPreview(null);
      await Promise.all(
        [key, ["worktree-options", project], ["worktree-plan", project], ["other-repositories"]].map((queryKey) =>
          client.invalidateQueries({ queryKey }),
        ),
      );
    },
  });
  const typed = path.trim();
  const importing = typed.endsWith(".code-workspace");
  const error = query.error || action.error;
  return (
    <details onToggle={(event) => setExpanded(event.currentTarget.open)} className="text-sm">
      <summary className="cursor-pointer font-medium">Project folders</summary>
      {expanded && (
        <div className="mt-2 flex flex-col gap-2">
          {query.data?.detected.map((dir) => (
            <p className="break-all font-mono text-xs text-secondary" key={dir}>
              {dir}
            </p>
          ))}
          <p className="text-xs text-secondary">
            Attach up to 128 folders or review a local .code-workspace file. Git repositories get separate checkouts.
            Other folders are linked, so edits change the original files. Detaching keeps existing checkouts and files.
          </p>
          {query.data?.attached.map((dir) => (
            <div key={dir} className="flex items-center justify-between gap-2">
              <span className="break-all font-mono text-xs">{dir}</span>
              <Button
                type="button"
                size="sm"
                variant="secondary"
                disabled={action.isPending}
                onClick={() => action.mutate({ remove: dir })}
                aria-label={"Detach " + dir}
              >
                Detach
              </Button>
            </div>
          ))}
          <Input
            label="Folder or .code-workspace path"
            disabled={action.isPending}
            value={path}
            onChange={(event) => {
              setPath(event.target.value);
              setPreview(null);
              action.reset();
            }}
          />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={action.isPending || !typed}
            onClick={() => action.mutate(importing ? { preview: typed } : { add: [typed] })}
          >
            {importing ? "Review workspace" : "Attach folder"}
          </Button>
          {preview && (
            <>
              {preview.proposed.length === 0 && <p>No new folders available.</p>}
              {preview.proposed.map((dir) => (
                <label key={dir} className="flex gap-2 break-all">
                  <input
                    type="checkbox"
                    checked={selected.includes(dir)}
                    onChange={(event) =>
                      setSelected(event.target.checked ? [...selected, dir] : selected.filter((d) => d !== dir))
                    }
                  />
                  {dir}
                </label>
              ))}
              {preview.skipped.length > 0 && (
                <p role="status">
                  {t("Skipped")} {preview.skipped.length} missing or unsupported folders.
                </p>
              )}
              <Button
                type="button"
                disabled={!selected.length || action.isPending}
                onClick={() => action.mutate({ add: selected })}
              >
                Attach selected folders
              </Button>
            </>
          )}
          {error && (
            <p role="alert" className="text-danger">
              {String(error)}
            </p>
          )}
        </div>
      )}
    </details>
  );
}
