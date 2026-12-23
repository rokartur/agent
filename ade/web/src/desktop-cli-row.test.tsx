// WIN-15/16: what the "CLI command" row says and offers for each state of the `agent` command.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { cliButtons, cliDescription, CliCommandRowFace, FAILURE_TITLES } from "./desktop-cli-row";
import type { CliCommandState } from "./desktop-ipc";

const base: CliCommandState = {
  supported: true,
  reason: null,
  installed_path: null,
  on_path: false,
  existing: null,
  shadowed_by: null,
  path_setup: null,
  launcher_path: null,
  bundled: true,
};
const installed: CliCommandState = {
  ...base,
  installed_path: "/Users/me/.local/bin/agent",
  launcher_path: "/Users/me/.agents/app/bin/agent",
};
const noop = () => {};

/** The buttons of a markup, in order: each one's text, with " (disabled)" where it cannot be used. */
function buttons(html: string): string[] {
  return [...html.matchAll(/<button([^>]*)>(.*?)<\/button>/g)].map(
    ([, attributes = "", inner = ""]) =>
      `${inner.replace(/<[^>]+>/g, "")}${/\sdisabled=""/.test(attributes) ? " (disabled)" : ""}`,
  );
}

describe("the row's words", () => {
  test("follow T3 Code's, with agent for t3", () => {
    expect(cliDescription(base)).toBe("Run Agent's CLI as `agent` from any terminal.");
    expect(cliDescription({ ...installed, on_path: true })).toBe(
      "Installed at /Users/me/.local/bin/agent. Open a new terminal to use it.",
    );
    expect(cliDescription({ ...installed, path_setup: { file: "~/.zshrc", added: true } })).toBe(
      "Installed at /Users/me/.local/bin/agent and added to PATH in ~/.zshrc. Open a new terminal to use it.",
    );
    expect(cliDescription({ ...installed, path_setup: { file: "~/.zshrc", added: false } })).toBe(
      "Installed at /Users/me/.local/bin/agent, which is not on your PATH yet.",
    );
    expect(cliDescription(installed)).toBe(
      "Installed at /Users/me/.local/bin/agent, which is not on your PATH yet. Add its folder to your PATH to run `agent`.",
    );
    expect(cliDescription({ ...installed, shadowed_by: "/opt/homebrew/bin/agent" })).toBe(
      "Another agent at /opt/homebrew/bin/agent runs first in a new terminal. Remove it to use Agent's.",
    );
  });

  test("say when an agent CLI is already installed, when there is none to install, and when the system is not handled", () => {
    expect(cliDescription({ ...base, existing: { path: "/usr/local/bin/agent", version: "0.1.149" } })).toBe(
      "The agent command is already installed at /usr/local/bin/agent (version 0.1.149). Agent leaves it in place and adds no second one.",
    );
    expect(cliDescription({ ...base, bundled: false })).toMatch(
      /does not include the CLI.*install command in the README/,
    );
    expect(
      cliDescription({
        ...base,
        supported: false,
        reason: "Agent cannot install the agent command on this system yet.",
      }),
    ).toBe("Agent cannot install the agent command on this system yet.");
  });
});

describe("the row's buttons", () => {
  test("Install when nothing is installed, Remove when the app's own command is", () => {
    expect(cliButtons(base)).toEqual({
      addToPath: false,
      main: { action: "install", label: "Install", disabled: false },
    });
    expect(cliButtons({ ...installed, on_path: true })).toEqual({
      addToPath: false,
      main: { action: "uninstall", label: "Remove", disabled: false },
    });
  });

  test("Add to PATH only for an installed command a startup file can add and has not", () => {
    expect(cliButtons({ ...installed, path_setup: { file: "~/.zshrc", added: false } }).addToPath).toBe(true);
    expect(cliButtons({ ...installed, path_setup: { file: "~/.zshrc", added: true } }).addToPath).toBe(false);
    expect(cliButtons(installed).addToPath).toBe(false);
    expect(cliButtons({ ...base, path_setup: { file: "~/.zshrc", added: false } }).addToPath).toBe(false);
  });

  test("Install is off where it would duplicate or replace a command, or has nothing to link", () => {
    expect(cliButtons({ ...base, existing: { path: "/usr/local/bin/agent", version: "0.1.149" } }).main?.disabled).toBe(
      true,
    );
    expect(cliButtons({ ...base, shadowed_by: "/opt/homebrew/bin/agent" }).main?.disabled).toBe(true);
    expect(cliButtons({ ...base, bundled: false }).main?.disabled).toBe(true);
    // The app's own command can always be removed, even while another runs first.
    expect(cliButtons({ ...installed, shadowed_by: "/opt/homebrew/bin/agent" }).main).toEqual({
      action: "uninstall",
      label: "Remove",
      disabled: false,
    });
    expect(cliButtons({ ...base, supported: false, reason: "no" })).toEqual({ addToPath: false, main: null });
  });

  test("each failure has a title that names the action", () => {
    expect(FAILURE_TITLES).toEqual({
      install: "Could not install agent",
      uninstall: "Could not remove agent",
      addToPath: "Could not add agent to PATH",
    });
  });
});

describe("the row as drawn", () => {
  test("names the setting, describes the state and offers its buttons", () => {
    const html = renderToStaticMarkup(
      <CliCommandRowFace
        state={{ ...installed, path_setup: { file: "~/.zshrc", added: false } }}
        busy={false}
        run={noop}
      />,
    );
    expect(html).toContain('id="cli-command"');
    expect(html).toContain("CLI command");
    expect(html).toContain("which is not on your PATH yet.");
    expect(buttons(html)).toEqual(["Add to PATH", "Remove"]);
  });

  test("every button waits while an action runs, and an unsupported system has none", () => {
    const busy = renderToStaticMarkup(<CliCommandRowFace state={base} busy run={noop} />);
    expect(buttons(busy)).toEqual(["Install (disabled)"]);
    const taken = { ...base, existing: { path: "/usr/local/bin/agent", version: "0.1.149" } };
    expect(buttons(renderToStaticMarkup(<CliCommandRowFace state={taken} busy={false} run={noop} />))).toEqual([
      "Install (disabled)",
    ]);
    const unsupported = renderToStaticMarkup(
      <CliCommandRowFace
        state={{ ...base, supported: false, reason: "Not on this system yet." }}
        busy={false}
        run={noop}
      />,
    );
    expect(unsupported).toContain("Not on this system yet.");
    expect(unsupported).not.toContain("<button");
  });
});
