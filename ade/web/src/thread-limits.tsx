import { QuotaLimits } from "./usage-quota";
import { ChatGptPlan } from "./chatgpt-plan";
import { useTranslation } from "./internationalization";
import { useDetailsSource, useThreadLimits } from "./thread-details-source";
import { cardLimit } from "./thread-usage-model";
import { DetailsSection, LimitGroup } from "./thread-usage-rows";

/** Whose limits an agent of its own reports: Agent names the provider with its model instead. */
export function limitProvider(agent: string) {
  const name = agent.toLowerCase();
  if (name.startsWith("claude")) return "anthropic";
  return name.startsWith("codex") ? "codex" : name;
}

export function ThreadLimits({ session, openUsage }: { session: string; openUsage?: () => void }) {
  const t = useTranslation();
  const data = useThreadLimits(session);
  const model = useDetailsSource(session)?.provider;
  if (!data) return null;
  if (data.chatgpt)
    return (
      <DetailsSection label={t("Usage limits")}>
        <ChatGptPlan />
      </DetailsSection>
    );
  const provider = (data.agent_cli && model) || limitProvider(data.agent);
  const limits = (data.limits?.windows ?? []).map(cardLimit);
  return (
    <DetailsSection label={t("Usage limits")}>
      <LimitGroup key={provider} id={provider} provider={provider} limits={limits} openUsage={openUsage} />
      {!limits.length && data.limits?.credits && (
        <p className="flex h-6 items-center px-2.5 text-xs font-normal text-muted">{data.limits.credits}</p>
      )}
      <QuotaLimits instance={data.account || data.agent.toLowerCase()} provider={provider} openUsage={openUsage} />
    </DetailsSection>
  );
}
