import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import type { ProviderRouting } from "./bindings";
import { SessionBehavior } from "./settings-session-behavior";

test("SET-30: only Windows offers the shell picker and restart notice", () => {
  const render = (windows: boolean, shell: string) => {
    const data = {
      locked: [] as string[],
      behavior: { windows, shell, shell_snapshot: true, notifications: true, progress_bar: true },
    } as ProviderRouting;
    return renderToStaticMarkup(
      <SessionBehavior area="general" data={data} disabled={false} save={async () => false} />,
    );
  };
  const unix = render(false, "auto");
  expect(unix).toContain("Load login shell environment");
  expect(unix).not.toContain("Windows command shell");
  for (const shell of ["auto", "bash", "pwsh", "powershell", "cmd"]) {
    const html = render(true, shell);
    expect(html).toContain("Windows command shell");
    expect(html).toContain("Restart the CLI");
    expect(html).not.toContain("Load login shell environment");
    expect(html).toContain(shell);
  }
});
