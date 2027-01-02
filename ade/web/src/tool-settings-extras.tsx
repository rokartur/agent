// The Agent-only parts of Settings → Tools: plugins (`agent plugin`, `disabled_plugins`, `plugin_settings`), the
// before_tool and on_start hooks, a project's edit hooks, language servers (`lsp`) and Code mode. The keys are global in
// the CLI, since they run commands; a project only brings its `.agents/edit-hooks.json`, which runs once it is trusted.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useEffect, useState } from "react";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  runPluginCommand,
  saveEditHooks,
  saveLanguageServer,
  saveToolHooks,
  setCodeMode,
  setNativeWebSearch,
  setPluginEnabled,
  setPluginSetting,
  type EditHooksFile,
  type LspRow,
  type PluginAction,
  type PluginRow,
  type PluginSettingRow,
  type ToolSettingsView,
} from "./tool-settings-ipc";
import { ConfirmDialog, GroupNote, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import { listOf, pluginValueText } from "./tool-settings-model";
import type { Act } from "./tool-settings-page";

export function ToolExtras({ view, project, act }: { view: ToolSettingsView; project: string | undefined; act: Act }) {
  const t = useTranslation();
  return (
    <>
      <Plugins view={view.plugins} act={act} />
      <Hooks view={view.hooks} project={project} act={act} />
      <LanguageServers rows={view.lsp} act={act} />
      <ToolSection id="tools-web-search" title={t("Web search")}>
        <ToolRow
          title={t("Use provider search")}
          description={t(
            "WebSearch sends plain queries to the provider's own search when it has one, which can cost extra. Off, it uses only the local search chain.",
          )}
          control={
            <Switch
              aria-label={t("Use provider search")}
              checked={view.native_web_search}
              onCheckedChange={(on) => void act(t("Saving web search"), () => setNativeWebSearch(on))}
            />
          }
        />
      </ToolSection>
      <ToolSection id="tools-code-mode" title={t("Code mode")}>
        <ToolRow
          title={t("Code tool")}
          description={t(
            "Offer models the Code tool: one JavaScript script that makes several tool calls in a single step. Threads pick it up when they start.",
          )}
          control={
            <Switch
              aria-label={t("Code mode")}
              checked={view.code_mode}
              onCheckedChange={(on) =>
                void act(on ? t("Turning Code mode on") : t("Turning Code mode off"), () => setCodeMode(on))
              }
            />
          }
        />
      </ToolSection>
    </>
  );
}

function Plugins({ view, act }: { view: ToolSettingsView["plugins"]; act: Act }) {
  const t = useTranslation();
  const [folder, setFolder] = useState("");
  const [running, setRunning] = useState<string | null>(null);
  const [output, setOutput] = useState<string | null>(null);
  const [removing, setRemoving] = useState<PluginRow | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const editingPlugin = view.plugins.find((plugin) => plugin.name === editing);

  const run = async (action: PluginAction, target: string, what: string) => {
    setRunning(`${action}:${target}`);
    setOutput(null);
    let printed = "";
    const done = await act(what, async () => {
      printed = await runPluginCommand(action, target);
    });
    setRunning(null);
    if (done) setOutput(printed || null);
    return done;
  };
  const busy = (action: PluginAction, target: string) => running === `${action}:${target}`;

  return (
    <ToolSection
      id="tools-plugins"
      title={t("Plugins")}
      description={t(
        "Installed in {folder}. Installing, updating and removing run {command}; threads load the change when they next start.",
        { folder: view.dir, command: "agent plugin" },
      )}
    >
      <ToolRow
        title={t("Install from a folder")}
        description={t("The full path of a folder that holds plugin.json.")}
        control={
          <form
            className="flex items-start gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              const target = folder.trim();
              if (target) void run("install", target, t("Installing the plugin")).then((done) => done && setFolder(""));
            }}
          >
            <Input
              label={t("Plugin folder")}
              hideLabel
              placeholder="/path/to/plugin"
              value={folder}
              spellCheck={false}
              onChange={(event) => setFolder(event.target.value)}
              className="w-64"
            />
            <Button
              type="submit"
              variant="secondary"
              size="sm"
              disabled={!folder.trim() || running !== null}
              loading={busy("install", folder.trim())}
            >
              {t("Install")}
            </Button>
          </form>
        }
      />
      {!view.cli && (
        <GroupNote tone="warning">
          {t(
            "The agent command was not found. Bundled plugins can't be listed, and install, update and remove need it.",
          )}
          {view.cli_error && ` ${view.cli_error}`}
        </GroupNote>
      )}
      {output && (
        <GroupNote>
          <span className="flex items-start justify-between gap-2">
            <span className="tool-settings-mono whitespace-pre-wrap">{output}</span>
            <Button variant="ghost" size="sm" aria-label={t("Hide the output")} onClick={() => setOutput(null)}>
              <Icon name="close" />
            </Button>
          </span>
        </GroupNote>
      )}
      {view.plugins.length === 0 && <GroupNote>{t("No plugins installed or bundled.")}</GroupNote>}
      {view.plugins.map((plugin) => (
        <ToolRow
          key={plugin.name}
          label={t("Plugin {name}", { name: plugin.name })}
          title={
            <>
              {plugin.name}
              {plugin.version && <span className="text-xs font-normal text-muted">{plugin.version}</span>}
              {plugin.error ? (
                <StateBadge label={t("Broken")} tone="danger" detail={plugin.error} />
              ) : plugin.installed ? (
                <StateBadge label={plugin.enabled ? t("On") : t("Off")} tone={plugin.enabled ? "success" : "neutral"} />
              ) : (
                <StateBadge label={t("Not installed")} tone="neutral" />
              )}
              {plugin.bundled && (
                <Badge tone="neutral" size="sm">
                  {t("Bundled")}
                </Badge>
              )}
            </>
          }
          description={plugin.error ?? (plugin.description || t("No description."))}
          status={<PluginFacts plugin={plugin} />}
          control={
            plugin.installed ? (
              <>
                {plugin.settings.length > 0 && (
                  <Button variant="ghost" size="sm" onClick={() => setEditing(plugin.name)}>
                    {t("Settings…")}
                  </Button>
                )}
                {(plugin.source || plugin.bundled) && (
                  <Button
                    variant="ghost"
                    size="sm"
                    disabled={!view.cli || running !== null}
                    loading={busy("update", plugin.name)}
                    onClick={() => void run("update", plugin.name, t("Updating the plugin"))}
                  >
                    {t("Update")}
                  </Button>
                )}
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={!view.cli || running !== null}
                  onClick={() => setRemoving(plugin)}
                >
                  {t("Remove")}
                </Button>
                <Switch
                  aria-label={t("Enable {title}", { title: plugin.name })}
                  checked={plugin.enabled}
                  onCheckedChange={(on) =>
                    void act(on ? t("Turning the plugin on") : t("Turning the plugin off"), () =>
                      setPluginEnabled(plugin.name, on),
                    )
                  }
                />
              </>
            ) : (
              <Button
                variant="secondary"
                size="sm"
                disabled={!view.cli || running !== null}
                loading={busy("install", plugin.name)}
                onClick={() => void run("install", plugin.name, t("Installing the plugin"))}
              >
                {t("Install")}
              </Button>
            )
          }
        />
      ))}
      {removing && (
        <ConfirmDialog
          title={t("Remove {name}?", { name: removing.name })}
          description={t("Its folder in {folder} is deleted. Its settings stay in settings.json.", {
            folder: "~/.agents/plugins",
          })}
          confirmLabel={t("Remove")}
          danger
          onConfirm={() => run("remove", removing.name, t("Removing the plugin"))}
          onClose={() => setRemoving(null)}
        />
      )}
      {editingPlugin && <PluginSettings plugin={editingPlugin} act={act} onClose={() => setEditing(null)} />}
    </ToolSection>
  );
}

function PluginFacts({ plugin }: { plugin: PluginRow }) {
  const t = useTranslation();
  return (
    <span className="flex min-w-0 flex-col gap-0.5">
      {plugin.author && <span>{t("By {name}", { name: plugin.author })}</span>}
      {plugin.commands.length > 0 && (
        <span>{t("Commands: {names}", { names: plugin.commands.map((name) => `/${name}`).join(", ") })}</span>
      )}
      {plugin.tools.length > 0 && <span>{t("Tools: {names}", { names: plugin.tools.join(", ") })}</span>}
      {plugin.providers.length > 0 && (
        <span>{t("Sign-in providers: {names}", { names: plugin.providers.join(", ") })}</span>
      )}
      {plugin.source && (
        <span className="tool-settings-target" title={plugin.source}>
          {t("From {name}", { name: plugin.source })}
        </span>
      )}
    </span>
  );
}

function PluginSettings({ plugin, act, onClose }: { plugin: PluginRow; act: Act; onClose: () => void }) {
  const t = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup>
        <DialogHeader
          title={t("{name} settings", { name: plugin.name })}
          description={t("Saved in {file}.", { file: "~/.agents/settings.json" })}
        />
        <DialogBody>
          <div className="flex flex-col gap-4">
            {plugin.settings.map((setting) => (
              <PluginSettingField key={setting.key} plugin={plugin.name} setting={setting} act={act} />
            ))}
            <DialogFooter>
              <Button variant="primary" onClick={onClose}>
                {t("Done")}
              </Button>
            </DialogFooter>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function PluginSettingField({ plugin, setting, act }: { plugin: string; setting: PluginSettingRow; act: Act }) {
  const t = useTranslation();
  const hidden = setting.value.kind === "hidden";
  const stored = pluginValueText(setting.value);
  const [text, setText] = useState(stored);
  useEffect(() => setText(stored), [stored]);

  if (setting.kind === "bool")
    return (
      <Switch
        label={setting.description || setting.key}
        checked={setting.value.kind === "bool" && setting.value.value}
        onCheckedChange={(on) =>
          void act(t("Saving the setting"), () => setPluginSetting(plugin, setting.key, { kind: "bool", value: on }))
        }
      />
    );
  const changed = hidden ? text !== "" : text !== stored;
  return (
    <form
      className="flex items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (changed)
          void act(t("Saving the setting"), () =>
            setPluginSetting(plugin, setting.key, { kind: "string", value: text }),
          ).then((done) => done && hidden && setText(""));
      }}
    >
      <div className="min-w-0 flex-1">
        <Input
          label={setting.key}
          description={setting.description || undefined}
          type={hidden ? "password" : "text"}
          placeholder={hidden && setting.set ? t("Saved. Type to replace it.") : undefined}
          value={text}
          autoComplete="off"
          spellCheck={false}
          onChange={(event) => setText(event.target.value)}
        />
      </div>
      <Button type="submit" variant="secondary" size="sm" disabled={!changed}>
        {t("Save")}
      </Button>
    </form>
  );
}

type HookDraft = { id: number; match: string; command: string };
let nextHook = 1;

function Hooks({ view, project, act }: { view: ToolSettingsView["hooks"]; project: string | undefined; act: Act }) {
  const t = useTranslation();
  const fromView = () => view.before_tool.map((hook) => ({ id: nextHook++, match: hook.match, command: hook.command }));
  const [hooks, setHooks] = useState<HookDraft[]>(fromView);
  const [onStart, setOnStart] = useState(view.on_start.join("\n"));
  const [saving, setSaving] = useState(false);
  const stored = JSON.stringify([view.before_tool.map((hook) => [hook.match, hook.command]), view.on_start]);
  // A save, or another program writing settings.json, brings new hooks: the form follows them.
  useEffect(() => {
    setHooks(fromView());
    setOnStart(view.on_start.join("\n"));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `stored` stands for the hooks the view holds
  }, [stored]);

  const startLines = onStart
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);
  const dirty = JSON.stringify([hooks.map((hook) => [hook.match.trim(), hook.command.trim()]), startLines]) !== stored;
  const save = async () => {
    setSaving(true);
    await act(t("Saving the hooks"), () =>
      saveToolHooks(
        hooks.map((hook) => ({ match: hook.match.trim(), command: hook.command.trim() })),
        startLines,
      ),
    );
    setSaving(false);
  };
  const patch = (id: number, change: Partial<HookDraft>) =>
    setHooks(hooks.map((item) => (item.id === id ? { ...item, ...change } : item)));
  const errorOf = (index: number) => {
    const row = view.before_tool[index];
    const draft = hooks[index];
    return row && draft && row.match === draft.match.trim() && row.command === draft.command.trim() ? row.error : null;
  };

  return (
    <ToolSection
      id="tools-hooks"
      title={t("Hooks")}
      description={t(
        "Commands Agent runs, kept in {file}. A hook before a tool call that fails, crashes or times out refuses the call.",
        { file: "~/.agents/settings.json" },
      )}
      action={
        dirty && (
          <Button variant="primary" size="sm" loading={saving} onClick={() => void save()}>
            {t("Save hooks")}
          </Button>
        )
      }
    >
      <ToolRow
        title={t("Before a tool call")}
        description={t(
          "Match a tool by name, or one call with {pattern}, where * matches anything. Patterns work on {tools}.",
          { pattern: "Tool(pattern)", tools: view.pattern_tools.join(", ") },
        )}
        control={
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setHooks([...hooks, { id: nextHook++, match: "", command: "" }])}
          >
            <Icon name="plus" className="size-3.5" />
            {t("Add hook")}
          </Button>
        }
      >
        {hooks.length > 0 && (
          <div className="flex flex-col gap-2">
            {hooks.map((hook, index) => (
              <div key={hook.id} className="flex flex-col gap-1">
                <div className="tool-settings-pair">
                  <Input
                    label={t("Match")}
                    hideLabel={index > 0}
                    placeholder="Bash(git push*)"
                    value={hook.match}
                    spellCheck={false}
                    onChange={(event) => patch(hook.id, { match: event.target.value })}
                  />
                  <Input
                    label={t("Command")}
                    hideLabel={index > 0}
                    placeholder="./scripts/check-push.sh"
                    value={hook.command}
                    spellCheck={false}
                    onChange={(event) => patch(hook.id, { command: event.target.value })}
                  />
                  <Button
                    variant="ghost"
                    size="sm"
                    aria-label={t("Remove hook {match}", { match: hook.match })}
                    onClick={() => setHooks(hooks.filter((item) => item.id !== hook.id))}
                  >
                    <Icon name="close" />
                  </Button>
                </div>
                {errorOf(index) && (
                  <p role="alert" className="text-xs text-danger">
                    {errorOf(index)}
                  </p>
                )}
              </div>
            ))}
          </div>
        )}
      </ToolRow>
      <ToolRow
        title={t("When Agent starts")}
        description={t("Shell commands the terminal Agent runs in the background at start, one per line.")}
      >
        <Textarea
          label={t("Start commands")}
          hideLabel
          rows={3}
          value={onStart}
          spellCheck={false}
          placeholder="npm update -g some-tool"
          onChange={(event) => setOnStart(event.target.value)}
        />
      </ToolRow>
      <ToolRow
        title={t("Lifecycle hooks")}
        description={t(
          "Commands under hooks in the settings files of Agent and Claude Code, for events like PreToolUse, PostToolUse, UserPromptSubmit and Stop. Edit them in their file.",
        )}
      >
        {view.lifecycle.length > 0 ? (
          <ul aria-label={t("Lifecycle hooks")} className="flex flex-col gap-2 text-xs">
            {view.lifecycle.map((hook, index) => (
              <li key={index} className="flex flex-col gap-0.5">
                <span className="flex flex-wrap items-center gap-2">
                  {hook.event} · {hook.matcher || "*"}
                  {!hook.runs && <StateBadge label={t("Skipped until you trust the project")} tone="warning" />}
                </span>
                <Mono>{hook.command}</Mono>
                <span className="text-muted">{hook.path}</span>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-xs text-muted">{t("No lifecycle hooks are configured.")}</p>
        )}
      </ToolRow>
      {project &&
        view.edit_hooks.map((file, index) => (
          <EditHooks key={file.path} file={file} own={index === 0} project={project} act={act} />
        ))}
    </ToolSection>
  );
}

/** `own` is the project's `.agents/edit-hooks.json`, the one the page writes; files of folders above it are shown as they are. */
function EditHooks({ file, own, project, act }: { file: EditHooksFile; own: boolean; project: string; act: Act }) {
  const t = useTranslation();
  const initial = file.exists ? file.text : '{\n  "onStop": {\n    "**/*.rs": "rustfmt {files}"\n  }\n}\n';
  const [text, setText] = useState(initial);
  const [saving, setSaving] = useState(false);
  useEffect(() => setText(initial), [initial]);
  return (
    <ToolRow
      title={
        <>
          {t("Edit hooks")}
          {file.exists && !file.runs && <StateBadge label={t("Waits for trust")} tone="warning" />}
          {file.error && <StateBadge label={t("Not valid")} tone="danger" detail={file.error} />}
        </>
      }
      label={t("Edit hooks")}
      description={t(
        "When a turn ends, commands run for the files it edited that match each glob. They run once the project is trusted.",
      )}
      status={<Mono>{file.path}</Mono>}
      control={
        own && (
          <Button
            variant="secondary"
            size="sm"
            loading={saving}
            disabled={text === file.text && file.exists}
            onClick={() => {
              setSaving(true);
              void act(t("Saving the edit hooks"), () => saveEditHooks(project, text)).then(() => setSaving(false));
            }}
          >
            {file.exists ? t("Save") : t("Create")}
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-2">
        <Textarea
          label="edit-hooks.json"
          hideLabel
          rows={6}
          value={text}
          readOnly={!own}
          spellCheck={false}
          className="font-mono text-xs"
          onChange={(event) => setText(event.target.value)}
        />
        {file.error && (
          <p role="alert" className="text-xs text-danger">
            {file.error}
          </p>
        )}
        {file.rules.length > 0 && (
          <ul className="flex flex-col gap-0.5 text-xs text-muted">
            {file.rules.map((rule) => (
              <li key={rule.glob}>
                <Mono>{rule.glob}</Mono> → {rule.commands.join(" && ")}
              </li>
            ))}
          </ul>
        )}
      </div>
    </ToolRow>
  );
}

type LspEdit = { language: string; command: string; extensions: string; roots: string; adding: boolean };

function LanguageServers({ rows, act }: { rows: LspRow[]; act: Act }) {
  const t = useTranslation();
  const [editing, setEditing] = useState<LspEdit | null>(null);
  const edit = (row: LspRow) =>
    setEditing({
      language: row.language,
      command: row.command,
      extensions: row.extensions.join(", "),
      roots: row.roots.join(", "),
      adding: false,
    });
  return (
    <ToolSection
      id="tools-lsp"
      title={t("Language servers")}
      description={t(
        "After each edit Agent asks the language's server for errors in the file. An empty command turns a language off.",
      )}
      action={
        <Button
          variant="ghost"
          size="sm"
          className="text-muted"
          onClick={() => setEditing({ language: "", command: "", extensions: "", roots: "", adding: true })}
        >
          <Icon name="plus" className="size-3" />
          {t("Add language")}
        </Button>
      }
    >
      {rows.map((row) => (
        <ToolRow
          key={row.language}
          label={t("Language {name}", { name: row.language })}
          title={
            <>
              {row.language}
              {row.off ? (
                <StateBadge label={t("Off")} tone="neutral" />
              ) : row.found ? (
                <StateBadge label={t("Found")} tone="success" detail={t("The program is on this app's PATH.")} />
              ) : (
                <StateBadge
                  label={t("Not found")}
                  tone="warning"
                  detail={t("The program is not on this app's PATH, so Agent skips the check.")}
                />
              )}
              {row.customized && (
                <Badge tone="info" size="sm">
                  {row.builtin ? t("Changed") : t("Added")}
                </Badge>
              )}
            </>
          }
          description={row.off ? undefined : <Mono>{row.command}</Mono>}
          status={
            !row.off && (
              <span>
                {row.extensions.map((extension) => `.${extension}`).join(" ")}
                {row.roots.length > 0 && ` · ${t("root marked by {files}", { files: row.roots.join(", ") })}`}
              </span>
            )
          }
          control={
            <>
              {row.customized && (
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={() =>
                    void act(row.builtin ? t("Resetting the language") : t("Removing the language"), () =>
                      saveLanguageServer(row.language, null),
                    )
                  }
                >
                  {row.builtin ? t("Reset") : t("Remove")}
                </Button>
              )}
              <Button variant="ghost" size="sm" onClick={() => edit(row)}>
                {t("Edit")}
              </Button>
              <Switch
                aria-label={t("Enable {title}", { title: row.language })}
                checked={!row.off}
                disabled={row.off && !row.builtin}
                onCheckedChange={(on) =>
                  void act(on ? t("Turning the language on") : t("Turning the language off"), () =>
                    on
                      ? saveLanguageServer(row.language, null)
                      : saveLanguageServer(row.language, { command: "", extensions: row.extensions, roots: row.roots }),
                  )
                }
              />
            </>
          }
        />
      ))}
      {editing && (
        <LspDialog
          edit={editing}
          taken={rows.map((row) => row.language)}
          onSave={(language, command, extensions, roots) =>
            act(t("Saving the language server"), () => saveLanguageServer(language, { command, extensions, roots }))
          }
          onClose={() => setEditing(null)}
        />
      )}
    </ToolSection>
  );
}

function LspDialog({
  edit,
  taken,
  onSave,
  onClose,
}: {
  edit: LspEdit;
  taken: string[];
  onSave: (language: string, command: string, extensions: string[], roots: string[]) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState(edit);
  const [problem, setProblem] = useState<{ field: "language" | "extensions"; message: string } | null>(null);
  const [saving, setSaving] = useState(false);
  const submit = async () => {
    const language = draft.language.trim();
    const extensions = listOf(draft.extensions).map((extension) => extension.replace(/^\./, ""));
    if (!/^[A-Za-z0-9_-]{1,40}$/.test(language))
      return setProblem({ field: "language", message: t("Use up to 40 letters, digits, - and _.") });
    if (edit.adding && taken.includes(language))
      return setProblem({ field: "language", message: t("This language is listed already: edit it.") });
    if (draft.command.trim() && extensions.length === 0)
      return setProblem({ field: "extensions", message: t("List at least one file extension, such as rs.") });
    setProblem(null);
    setSaving(true);
    const done = await onSave(language, draft.command.trim(), extensions, listOf(draft.roots));
    setSaving(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogPopup>
        <DialogHeader
          title={edit.adding ? t("Add a language server") : t("Edit {server}", { server: edit.language })}
          description={t("Saved in {file}. The command speaks LSP on stdin and stdout.", {
            file: "~/.agents/settings.json",
          })}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            {edit.adding && (
              <Input
                label={t("Language")}
                placeholder="zig"
                value={draft.language}
                error={problem?.field === "language" ? problem.message : undefined}
                autoFocus
                onChange={(event) => setDraft({ ...draft, language: event.target.value })}
              />
            )}
            <Input
              label={t("Command")}
              description={t("The program and its arguments. Leave it empty to turn the language off.")}
              placeholder="zls"
              value={draft.command}
              spellCheck={false}
              onChange={(event) => setDraft({ ...draft, command: event.target.value })}
            />
            <Input
              label={t("File extensions")}
              description={t("Separated by commas or spaces.")}
              placeholder="zig, zon"
              value={draft.extensions}
              spellCheck={false}
              error={problem?.field === "extensions" ? problem.message : undefined}
              onChange={(event) => setDraft({ ...draft, extensions: event.target.value })}
            />
            <Input
              label={t("Root markers")}
              description={t("Files that mark the project's root, such as build.zig.")}
              value={draft.roots}
              spellCheck={false}
              onChange={(event) => setDraft({ ...draft, roots: event.target.value })}
            />
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose} disabled={saving}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={saving}>
                {t("Save")}
              </Button>
            </DialogFooter>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
