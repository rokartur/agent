import { Button } from "@rokartur/ui/button";
import type { ProviderRouting } from "./bindings";
import { useTranslation } from "./internationalization";
import { SettingsSection } from "./settings-layout";

const example = JSON.stringify(
  {
    custom_providers: [
      {
        name: "local",
        base_url: "http://127.0.0.1:1234/v1",
        api: "openai",
        api_key_env: "",
        models: [{ id: "sample", context_window: 32768, max_tokens: 16384 }],
      },
    ],
  },
  null,
  2,
);

export function CliCustomProviders({
  data,
  disabled,
  edit,
  refresh,
  refreshing,
  error,
}: {
  data: ProviderRouting["custom"];
  disabled: boolean;
  edit: () => void;
  refresh: () => void;
  refreshing: boolean;
  error: boolean;
}) {
  const t = useTranslation();
  return (
    <SettingsSection
      id="agent-custom-providers"
      title={t("Custom CLI providers")}
      description={t(
        "Edit custom_providers in ~/.agents/settings.json on this device. Save the file, then reload the list. New sessions use your changes.",
      )}
    >
      <div className="flex flex-col gap-2.5 px-3 sm:px-4">
        <div className="flex flex-wrap gap-2">
          <Button size="sm" variant="secondary" disabled={disabled} onClick={edit}>
            {t("Edit CLI settings in system editor")}
          </Button>
          <Button size="sm" variant="secondary" disabled={refreshing} onClick={refresh}>
            {t("Reload providers")}
          </Button>
        </div>
        {error && <p role="alert">{t("The CLI settings could not be reloaded. Check the JSON in your editor.")}</p>}
        {data.hidden && <p role="status">{t("Some entries are invalid or hidden. Check them in your editor.")}</p>}
        {data.providers.map(({ name, api, models, discover }, index) => (
          <details key={name + index} className="text-sm">
            <summary className="cursor-pointer break-all">
              {name} · {api === "openai" ? "Chat Completions" : api === "anthropic" ? t("Messages") : "Responses"}
            </summary>
            {discover ? (
              <p className="text-secondary">{t("The CLI requests the model list from the provider.")}</p>
            ) : (
              <ul>
                {models.map(({ id, context_window, max_tokens }, i) => (
                  <li className="break-all" key={id + i}>
                    <code>
                      {name}/{id}
                    </code>{" "}
                    · {t("Context {window}, output {tokens}", { window: context_window, tokens: max_tokens })}
                  </li>
                ))}
              </ul>
            )}
          </details>
        ))}
        <details className="text-sm">
          <summary className="cursor-pointer">{t("How to add a provider")}</summary>
          <p>
            {t(
              "Merge the example into your settings. Use a unique name without / and choose openai, anthropic or responses. A preset such as groq supplies the URL and key variable when omitted.",
            )}
          </p>
          <p>
            {t(
              "Use a trusted URL. Set api_key_env to a variable name, never a key. An empty string sends no key. Leave models empty to discover them.",
            )}
          </p>
          <pre className="mt-2 max-w-full overflow-x-auto rounded-control border bg-background p-2 text-xs select-text">
            {example}
          </pre>
        </details>
      </div>
    </SettingsSection>
  );
}
