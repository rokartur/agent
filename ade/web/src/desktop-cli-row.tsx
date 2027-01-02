// The "CLI command" settings row, after T3 Code's `apps/web/src/components/settings/CliCommandSettingsRow.tsx` at
// 3f4e5a2: installs the `agent` command that runs the CLI shipped with this app, adds its folder to PATH, and removes
// it again. The app never overwrites a command it did not install (ade/host/src/desktop/cli_command.rs), so the row
// also says when another `agent` is already there.
import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { notify } from "./add-project-toasts";
import {
  cliAddToPath,
  cliInstall,
  CLI_STATE_KEY,
  cliState,
  cliUninstall,
  errorText,
  type CliCommandState,
} from "./desktop-ipc";
import { msg, useTranslation, type Translate } from "./internationalization";
import { SettingsRow } from "./settings-layout";

export type CliAction = "install" | "uninstall" | "addToPath";

const FAILURE_TITLES: Record<CliAction, string> = {
  install: msg("Could not install agent"),
  uninstall: msg("Could not remove agent"),
  addToPath: msg("Could not add agent to PATH"),
};

const ACTIONS: Record<CliAction, () => Promise<CliCommandState>> = {
  install: cliInstall,
  uninstall: cliUninstall,
  addToPath: cliAddToPath,
};

/** What the row says about the command, in T3 Code's words with `agent` for `t3`. */
export function cliDescription(state: CliCommandState, t: Translate): string {
  if (!state.supported) return state.reason ?? "";
  const installed = state.installed_path;
  if (state.shadowed_by)
    return t("Another agent at {path} runs first in a new terminal. Remove it to use Agent's.", {
      path: state.shadowed_by,
    });
  if (installed === null) {
    if (state.existing)
      return t(
        "The agent command is already installed at {path} (version {version}). Agent leaves it in place and adds no second one.",
        { path: state.existing.path, version: state.existing.version },
      );
    return state.bundled
      ? t("Run Agent's CLI as `agent` from any terminal.")
      : t(
          "Run Agent's CLI as `agent` from any terminal. This copy of Agent does not include the CLI, so there is nothing to install here: use the install command in the README.",
        );
  }
  if (state.on_path) return t("Installed at {path}. Open a new terminal to use it.", { path: installed });
  if (state.path_setup?.added)
    return t("Installed at {path} and added to PATH in {file}. Open a new terminal to use it.", {
      path: installed,
      file: state.path_setup.file,
    });
  if (state.path_setup) return t("Installed at {path}, which is not on your PATH yet.", { path: installed });
  return t("Installed at {path}, which is not on your PATH yet. Add its folder to your PATH to run `agent`.", {
    path: installed,
  });
}

/** The row's buttons for a state: which are shown, and whether the main one can be used. */
export function cliButtons(state: CliCommandState): {
  addToPath: boolean;
  main: { action: "install" | "uninstall"; label: "Install" | "Remove"; disabled: boolean } | null;
} {
  if (!state.supported) return { addToPath: false, main: null };
  const installed = state.installed_path !== null;
  return {
    addToPath: installed && state.path_setup !== null && !state.path_setup.added,
    main: installed
      ? { action: "uninstall", label: "Remove", disabled: false }
      : {
          action: "install",
          label: "Install",
          // Nothing to link, or a command of someone else's that the app will not replace.
          disabled: !state.bundled || Boolean(state.shadowed_by) || state.existing !== null,
        },
  };
}

export function CliCommandRowFace({
  state,
  busy,
  run,
}: {
  state: CliCommandState;
  busy: boolean;
  run: (action: CliAction) => void;
}) {
  const t = useTranslation();
  const buttons = cliButtons(state);
  return (
    <SettingsRow
      id="cli-command"
      title={t("CLI command")}
      description={cliDescription(state, t)}
      control={
        buttons.main && (
          <div className="flex gap-2">
            {buttons.addToPath && (
              <Button size="sm" variant="secondary" disabled={busy} onClick={() => run("addToPath")}>
                {t("Add to PATH")}
              </Button>
            )}
            <Button
              size="sm"
              variant="secondary"
              disabled={busy || buttons.main.disabled}
              onClick={() => buttons.main && run(buttons.main.action)}
            >
              {t(buttons.main.label)}
            </Button>
          </div>
        )
      }
    />
  );
}

/** The `agent` command's state, and its actions with a toast on failure. */
function useCliCommand() {
  const t = useTranslation();
  const client = useQueryClient();
  const query = useQuery({ queryKey: CLI_STATE_KEY, queryFn: cliState, staleTime: 0, retry: false });
  const change = useMutation({
    mutationFn: (action: CliAction) => ACTIONS[action](),
    onSuccess: (state) => client.setQueryData(CLI_STATE_KEY, state),
    onError: (error, action) => {
      notify({ type: "error", title: t(FAILURE_TITLES[action]), description: errorText(error) });
      // What the command did before it failed shows: the row is read again.
      void client.invalidateQueries({ queryKey: CLI_STATE_KEY });
    },
  });
  return {
    state: query.data,
    busy: change.isPending || query.isPending,
    run: (action: CliAction) => !change.isPending && change.mutate(action),
  };
}

/** Settings → General (or About): hidden only until the first read, and where the app has nothing to say. */
export function CliCommandRow() {
  const { state, busy, run } = useCliCommand();
  if (!state || (!state.supported && !state.reason)) return null;
  return <CliCommandRowFace state={state} busy={busy} run={run} />;
}
