// A provider's mark where Agent ships one (ade/assets/brands), else its first letter: never another brand's logo.
import { cn } from "cn";
import { Brand } from "./icon";
import { brands } from "./brands";
import { providerLabel } from "./usage-model";

const BRAND: Record<string, string> = {
  anthropic: "claude",
  "openai-codex": "openai",
  codex: "openai",
  "github-copilot": "copilot",
  xai: "grok",
  "xai-grok": "grok",
  google: "gemini",
  agent: "agent",
};

export function brandOf(provider: string): string | undefined {
  const name = BRAND[provider] ?? (provider.startsWith("claude") ? "claude" : provider);
  return name in brands ? name : undefined;
}

export function ProviderMark({ provider, className }: { provider: string; className?: string }) {
  const name = brandOf(provider);
  if (name) return <Brand name={name} className={className} />;
  return (
    <span
      aria-hidden
      className={cn(
        "grid place-items-center rounded-sm bg-surface-muted text-2xs/none font-medium text-secondary uppercase",
        className,
      )}
    >
      {providerLabel(provider).slice(0, 1)}
    </span>
  );
}
