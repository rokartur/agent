import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { ManagedByFace } from "./managed-policy";
import { PanelText } from "./panel-text";

const policy = { owner: "Orchard", support_url: "https://example.org/help", channels: ["latest" as const] };

describe("managed policy (CFG-22)", () => {
  test("a lock names the organization and links its support page", () => {
    const markup = renderToStaticMarkup(<ManagedByFace policy={policy} />);
    expect(markup).toContain("Managed by Orchard.");
    expect(markup).toContain('href="https://example.org/help"');
    expect(markup).toContain("Get help");
    expect(renderToStaticMarkup(<ManagedByFace policy={{ ...policy, support_url: null }} />)).not.toContain("<a");
  });

  test("the address in a refusal is a link without the parenthesis around it", () => {
    const markup = renderToStaticMarkup(
      <PanelText text="Orchard (https://example.org/help) manages updates." session="" />,
    );
    expect(markup).toContain('href="https://example.org/help"');
    expect(markup).toContain("</a>) manages updates.");
  });
});
