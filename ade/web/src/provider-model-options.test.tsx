import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { Children, isValidElement, type ReactElement, type ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { ProviderModelOptions } from "./provider-model-options";
import { providerModelsKey, type ProviderModels } from "./provider-models-ipc";

/** The form below the page's fold, as React tells it from the one it drew before: by type and key. */
function formOf(customModels: string[]) {
  const client = new QueryClient();
  const data: ProviderModels = { defaultModel: "", fallbackModel: "", customModels, names: {} };
  client.setQueryData(providerModelsKey("codex"), data);
  let shown: ReactElement<{ children: ReactNode }>;
  function Probe() {
    shown = ProviderModelOptions({ id: "codex", locked: false });
    return null;
  }
  renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <Probe />
    </QueryClientProvider>,
  );
  const form = Children.toArray(shown!.props.children).filter(isValidElement).at(-1)!;
  expect(form.props).toMatchObject({ data });
  return { type: form.type, key: form.key };
}

test("adding a custom model keeps the form, with the text not saved yet", () => {
  expect(formOf(["mine"])).toEqual(formOf([]));
});
