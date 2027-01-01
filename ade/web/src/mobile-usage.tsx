// Usage limits on the paired device (MOB-06): the desktop's own limits view over the computer's answer, read again
// each minute, and what was read last while the computer cannot be reached, labelled stale.
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { Icon } from "./icon";
import { go } from "./mobile-routes";
import { useStaleAt } from "./mobile-runtime";
import { ScreenTitle, StaleNote, useMinute } from "./mobile-ui";
import { usageLimits } from "./usage-ipc";
import { LimitsView } from "./usage-limits";

export function UsageScreen() {
  const limits = useQuery({ queryKey: ["usage-limits"], queryFn: usageLimits, refetchInterval: 60_000 });
  const stale = useStaleAt("usage_limits", {});
  const now = useMinute();
  return (
    <section className="m-screen" aria-labelledby="usage-title">
      <ScreenTitle
        actions={
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Read the limits again"
            loading={limits.isFetching}
            onClick={() => void limits.refetch()}
          >
            <Icon name="refresh-cw" />
          </Button>
        }
      >
        <span id="usage-title">Usage limits</span>
      </ScreenTitle>
      <StaleNote at={stale} what="these limits" />
      {limits.isError && !limits.data && (
        <p className="m-banner" data-tone="danger" role="alert">
          <Icon name="circle-alert" />
          <span className="m-banner-text">{String(limits.error)}</span>
        </p>
      )}
      {limits.isPending && <p className="m-hint">Reading the limits…</p>}
      {limits.data && (
        <div className="m-usage">
          <LimitsView limits={limits.data} now={now} openSession={(id) => go({ name: "session", id })} />
        </div>
      )}
    </section>
  );
}
