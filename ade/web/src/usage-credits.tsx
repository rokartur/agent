import { Input } from "@rokartur/ui/input";
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { useLocale, useTranslation, type Translate } from "./internationalization";
import { platformContext } from "./keys-context";
import { useUsageAccess } from "./usage-access";
import { ResetAction } from "./usage-hub";

type Credits = {
  account: string;
  plan?: string;
  count: number;
  ticket?: string;
  expires?: number;
  kind?: string;
  session?: number;
  week?: number;
};
const request = <T,>(fields: Record<string, unknown>) => invoke<T>("usage_credits", { request: fields });
function outcome(t: Translate, status: string) {
  switch (status) {
    case "reset":
      return t("Limits reset. Read the plan again to see the new balance.");
    case "nothingToReset":
    case "not_limited":
      return t("No limit needs resetting.");
    case "alreadyRedeemed":
    case "already_used":
      return t("The reset was already used.");
    case "cooldown":
      return t("Wait before using another reset.");
    default:
      return t("No reset is available for this account.");
  }
}
function Plan({ provider, account = "" }: { provider: "claude" | "codex"; account?: string }) {
  const { translate: t, formattingLocale } = useLocale();
  const title = provider === "claude" ? "Claude" : "Codex" + (account ? " · " + account : "");
  const [data, setData] = useState<Credits>();
  const [pending, setPending] = useState(false);
  const [message, setMessage] = useState("");
  const args = { account, provider, consent: true };
  async function read() {
    setPending(true);
    setData(undefined);
    setMessage("");
    try {
      setData(await request<Credits>({ ...args, action: "read" }));
    } catch (error) {
      setMessage(String(error));
    } finally {
      setPending(false);
    }
  }
  async function reset() {
    setPending(true);
    setMessage("");
    try {
      const result = await request<{ status: string }>({
        ...args,
        action: "reset",
        confirmed: true,
        ticket: data?.ticket,
      });
      setMessage(outcome(t, result.status));
    } catch (error) {
      setMessage(String(error));
    } finally {
      setPending(false);
      setData(undefined);
    }
    return "";
  }
  return (
    <div className="space-y-1">
      <Button size="sm" variant="secondary" disabled={pending} onClick={() => void read()}>
        {t("Read {provider} plan", { provider: title })}
      </Button>
      {pending && <p role="status">{t("Contacting provider…")}</p>}
      {message && <p role="status">{message}</p>}
      {data && (
        <>
          <p className="break-words">{[title, data.account, data.plan, data.kind].filter(Boolean).join(" · ")}</p>
          <p>
            {[
              data.session != null ? t("Session used {used}%", { used: data.session }) : "",
              data.week != null ? t("Week used {used}%", { used: data.week }) : "",
              t("Reset credits available — {count}", { count: data.count }),
              data.expires
                ? t("Expires {date}", { date: new Date(data.expires).toLocaleString(formattingLocale) })
                : "",
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          {data.ticket && <ResetAction key={data.ticket} label={title + " · " + data.account} run={reset} />}
        </>
      )}
    </div>
  );
}
function ClaudeAccess({ ready, refresh }: { ready: boolean; refresh: () => Promise<unknown> }) {
  const t = useTranslation();
  const token = useRef<HTMLInputElement>(null),
    organization = useRef<HTMLInputElement>(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  async function configure() {
    setPending(true);
    setError("");
    try {
      const field = token.current;
      const value = field?.value;
      if (field) field.value = "";
      await request(
        ready
          ? { provider: "claude", action: "forget" }
          : {
              provider: "claude",
              action: "configure",
              consent: true,
              organization: organization.current?.value.trim(),
              token: value,
            },
      );
      await refresh();
    } catch (e) {
      setError(String(e));
    } finally {
      setPending(false);
    }
  }
  return (
    <div className="space-y-2">
      <p>
        {t(
          "Claude access lasts until you remove it, revoke usage access or quit the app. Reset credits are unavailable for macOS Keychain logins.",
        )}
      </p>
      {!ready && (
        <>
          <Input label={t("Claude organization ID")} autoComplete="off" disabled={pending} ref={organization} />
          <Input label={t("Claude usage token")} type="password" autoComplete="off" disabled={pending} ref={token} />
        </>
      )}
      <Button size="sm" variant="secondary" disabled={pending} onClick={() => void configure()}>
        {ready ? t("Remove Claude access") : t("Allow Claude for this session")}
      </Button>
      {error && <p role="alert">{error}</p>}
      {ready && <Plan provider="claude" />}
    </div>
  );
}
export function UsageCredits() {
  const { access } = useUsageAccess();
  const t = useTranslation();
  const allowed = access?.agents.filter((a) => a.state === "allowed").map((a) => a.agent) ?? [];
  const { data, refetch } = useQuery({
    queryKey: ["usage", "credit-providers", allowed],
    queryFn: () => request<{ codex: string[]; claude: boolean; configured: boolean }>({ action: "list" }),
    retry: false,
    enabled: platformContext().isDesktop && allowed.length > 0 && access?.locked === false,
  });
  if (!data || access?.locked || !allowed.length || (!data.codex.length && !data.claude)) return null;
  return (
    <section aria-label={t("Plan and reset credits")} className="space-y-2 py-2 text-sm not-first:border-t">
      <h3 className="font-medium">{t("Plan and reset credits")}</h3>
      <p>
        {t(
          "Reading a plan contacts the provider for account limits and credits. Using a reset requires separate confirmation.",
        )}
      </p>
      {allowed.includes("codex") && data.codex.map((name) => <Plan key={name} provider="codex" account={name} />)}
      {allowed.includes("claude") && data.claude && <ClaudeAccess ready={data.configured} refresh={refetch} />}
    </section>
  );
}
