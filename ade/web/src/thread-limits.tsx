import { QuotaLimits } from "./usage-quota";
import { ChatGptPlan } from "./chatgpt-plan";
import { useTranslation } from "./internationalization";
import { useThreadLimits } from "./thread-details-source";
import { cardLimit } from "./thread-usage-model";
import { DetailsSection, LimitRows } from "./thread-usage-rows";

export function ThreadLimits({ session, openUsage }: { session: string; openUsage?: () => void }) {
  const t = useTranslation();
  const data = useThreadLimits(session);
  if (!data) return null;
  if (data.chatgpt)
    return (
      <DetailsSection label={t("Usage limits")}>
        <ChatGptPlan />
      </DetailsSection>
    );
  const limits = (data.limits?.windows ?? []).map(cardLimit);
  return (
    <DetailsSection label={t("Usage limits")}>
      <LimitRows limits={limits} openUsage={openUsage} />
      {!limits.length && data.limits?.credits && (
        <p className="flex h-6 items-center px-2.5 text-xs font-normal text-muted">{data.limits.credits}</p>
      )}
      <QuotaLimits instance={data.account || data.agent.toLowerCase()} openUsage={openUsage} />
    </DetailsSection>
  );
}
