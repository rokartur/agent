// The parts of Settings → Client access, rendered to a string: what each state tells the owner and which controls
// it offers or withholds. The container that calls the app is exercised by e2e/client-access.e2e.ts.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { access } from "./client-access-fixtures";
import { PairingForm } from "./client-access-views";

const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the owner reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();

const ADDRESS = "https://studio.example.ts.net";

describe("the pairing dialog", () => {
  const drawn = (over: Partial<Parameters<typeof PairingForm>[0]> = {}) =>
    html(
      <PairingForm
        view={access({ addresses: [{ origin: ADDRESS, https: true }] })}
        label=""
        scopes={["orchestration:read", "orchestration:operate", "diagnostics:read"]}
        address=""
        busy={false}
        error=""
        onLabel={noop}
        onScope={noop}
        onPreset={noop}
        onAddress={noop}
        onSubmit={noop}
        onCancel={noop}
        {...over}
      />,
    );

  test("terminal links require separate confirmation and grant no ordinary device powers beyond read", () => {
    const form = drawn({
      terminal: true,
      confirmed: false,
      onConfirm: noop,
      view: access({ terminals: true, addresses: [{ origin: "http://insecure.example", https: false }] }),
      scopes: ["orchestration:read", "terminal:operate"],
    });
    expect(text(form)).toContain("run shell commands as your user");
    expect(text(form)).not.toContain("Operate tasks");
    expect(text(form)).not.toContain("insecure.example");
    const disabledSubmit = /<button[^>]*type="submit"[^>]*aria-disabled="true"/;
    expect(form).toMatch(disabledSubmit);
    expect(drawn({ terminal: true, confirmed: true, view: access({ terminals: true }) })).not.toMatch(disabledSubmit);
    expect(drawn({ terminal: true, confirmed: true, view: access({ terminals: false }) })).toMatch(disabledSubmit);
    expect(text(drawn())).not.toContain("run shell commands as your user");
  });
});
