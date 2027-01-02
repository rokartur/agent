import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { BannerButton, ComposerBanner } from "./composer-banner";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { sendPrompt, type SessionRecord } from "./ipc";
import { sessionLimits } from "./providers-ipc";
import type { ProviderProfileView } from "./provider-profile";
import type { LiveThread } from "./thread";

export function IdleCompaction({
  id,
  records,
  current,
}: {
  id: string;
  records: SessionRecord[];
  current: LiveThread;
}) {
  const [returned] = useState(Date.now);
  const last = records.at(-1);
  if (
    !last ||
    last.seq !== current.seq ||
    current.working ||
    current.thread.failed ||
    (current.thread.usage?.used ?? 0) < 200_000 ||
    !current.thread.commands.some((command) => command.name === "compact")
  )
    return null;
  const latest = records.findLast((record) => ["turn_end", "compacted", "user"].includes(record.event.type));
  if (!latest?.at || latest.event.type !== "turn_end" || returned - latest.at < 3_600_000) return null;
  return <Choice key={latest.at} id={id} ended={latest.at} />;
}

function Choice({ id, ended }: { id: string; ended: number }) {
  const t = useTranslation();
  const key = "ade:idle-kept:" + id;
  const [dismissed, dismiss] = useState(() => sessionStorage.getItem(key) === String(ended));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const limits = useQuery({ queryKey: ["session-limits", id], queryFn: () => sessionLimits(id), enabled: !dismissed });
  const account = limits.data?.account;
  const profile = useQuery({
    queryKey: ["provider-profile", "claudeAgent", account],
    queryFn: () => invoke<ProviderProfileView>("provider_profile", { id: "claudeAgent", account }),
    enabled: !dismissed && account !== undefined,
  });
  if (
    dismissed ||
    !profile.data ||
    profile.error ||
    limits.error ||
    !["", "onReturn"].includes(profile.data.profile.idleCompaction)
  )
    return null;
  async function compact() {
    setBusy(true);
    try {
      await sendPrompt(id, "/compact");
      dismiss(true);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setBusy(false);
    }
  }
  return (
    <ComposerBanner
      variant={error ? "error" : undefined}
      icon={<Icon name={error ? "circle-alert" : "clock"} className="size-3" />}
      title={t("Compact idle thread")}
      description={error || t("This long thread was idle for over an hour. Compact its context?")}
      actions={
        <>
          <BannerButton disabled={busy} onClick={() => void compact()}>
            {t("Compact now")}
          </BannerButton>
          <BannerButton
            disabled={busy}
            onClick={() => {
              sessionStorage.setItem(key, String(ended));
              dismiss(true);
            }}
          >
            {t("Keep")}
          </BannerButton>
        </>
      }
    />
  );
}
