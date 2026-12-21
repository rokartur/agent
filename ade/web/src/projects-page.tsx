// The projects page (#511): every project the sidebar lists, a folder added as one, and the selected project's
// overrides. An empty field inherits; its placeholder says what and from where. A field writes when it loses focus.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useState } from "react";
import { addProject, projectForm, projects, saveProjectField } from "./ipc";

const WorktreeInventory = lazy(async () => ({ default: (await import("./worktrees.tsx")).WorktreeInventory }));

export function ProjectsPage({ selected: first, close }: { selected: string | undefined; close: () => void }) {
  const [selected, setSelected] = useState(first);
  const [folder, setFolder] = useState("");
  const [error, setError] = useState("");
  const list = useQuery({ queryKey: ["projects"], queryFn: projects });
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
    <section aria-label="Projects" className="flex min-h-0 flex-1 flex-col gap-3 p-4">
      <header className="flex items-end gap-2">
        <h1 className="flex-1 text-lg font-medium">Projects</h1>
        {/* shortcut: a typed path stands in for the folder picker until the Tauri app has a native dialog. */}
        <Input label="Folder" value={folder} onChange={(event) => setFolder(event.target.value)} className="w-96" />
        <Button variant="secondary" disabled={!folder.trim()} onClick={() => void add()}>
          Add project
        </Button>
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      {(error || shown?.error) && <p className="text-sm text-danger">{error || shown?.error}</p>}
      <div className="flex min-h-0 flex-1 gap-4">
        <nav aria-label="Project list" className="flex w-56 flex-none flex-col gap-0.5 overflow-y-auto">
          {list.data?.map((project) => (
            <button
              key={project.path}
              aria-current={project.path === selected ? "true" : undefined}
              onClick={() => setSelected(project.path)}
              className="flex flex-col rounded-md px-2 py-1 text-left aria-current:bg-surface-muted"
            >
              <span className="truncate text-sm">{project.name}</span>
              <span className="truncate text-xs text-secondary">{project.path}</span>
            </button>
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
            <ProjectInput
              label="Name"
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
