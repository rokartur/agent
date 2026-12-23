// What Agent shows for a Codex account on its ChatGPT connection: there are no speed tiers and no limit windows, so a
// link to ChatGPT's own usage page stands in their place, as in T3 Code's ChatGptSharingControl and ChatGptUsageButton.
import { Button } from "@rokartur/ui/button";
import { MenuItem, MenuSeparator } from "@rokartur/ui/menu";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useId } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { sessionLimits } from "./providers-ipc";
import { ProviderMark } from "./usage-mark";

const USAGE_URL = "https://chatgpt.com/#settings/Usage";

function openUsage() {
  // A paired phone opens the page itself, not on the computer.
  if (!platformContext().isDesktop) return void window.open(USAGE_URL, "_blank", "noopener");
  void invoke("provider_chatgpt", { account: "", action: "usage" }).catch((failure: unknown) =>
    notify({ type: "error", title: String(failure) }),
  );
}

/** Whether session `id`, run by `agent`, is a Codex thread on its account's ChatGPT connection. */
export function useChatGptPlan(id: string, agent: readonly string[]) {
  return !!useQuery({
    queryKey: ["session-limits", id, "chatgpt"],
    queryFn: () => sessionLimits(id),
    enabled: agent.includes("app-server"),
    retry: false,
  }).data?.chatgpt;
}

export function ChatGptUsageButton({ variant = "ghost" }: { variant?: "ghost" | "secondary" }) {
  const t = useTranslation();
  return (
    <Button size="sm" variant={variant} onClick={openUsage}>
      <span className="flex items-center gap-1.5">
        {t("Manage usage")}
        <Icon name="external-link" className="size-3.5" />
      </span>
    </Button>
  );
}

/** The label that says why the speed options are missing, on hover, on focus and to a screen reader. */
function PlanLabel() {
  const t = useTranslation();
  const id = useId();
  const notice = t(
    "Fast and Ultrafast are unavailable with this ChatGPT connection. Use an existing Codex CLI login for speed options your account supports.",
  );
  return (
    <TooltipRoot>
      <TooltipTrigger>
        <span aria-describedby={id} tabIndex={0} className="flex items-center gap-2 rounded-sm text-xs text-muted">
          <ProviderMark provider="codex" className="size-3.5" />
          {t("Using ChatGPT plan")}
          <span id={id} className="sr-only">
            {notice}
          </span>
        </span>
      </TooltipTrigger>
      <TooltipContent side="top" className="max-w-80">
        {notice}
      </TooltipContent>
    </TooltipRoot>
  );
}

/** Stands where a thread's limit bars would. */
export function ChatGptPlan() {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 px-2.5">
      <PlanLabel />
      <ChatGptUsageButton />
    </div>
  );
}

/** The end of the model menu, where the speed options would be. The link is a menu item, so the arrow keys reach it. */
export function ChatGptPlanItems() {
  const t = useTranslation();
  return (
    <>
      <MenuSeparator />
      <div className="px-2 py-1">
        <PlanLabel />
      </div>
      <MenuItem onSelect={openUsage}>
        <Icon name="external-link" className="size-3.5" />
        {t("Manage usage")}
      </MenuItem>
    </>
  );
}

/** The usage page's row: these accounts report no limits here. */
export function ChatGptSharedUsage() {
  const t = useTranslation();
  return (
    <div className="flex flex-wrap items-center justify-between gap-2 text-sm text-secondary">
      <span className="flex items-center gap-2">
        <ProviderMark provider="codex" className="size-4" />
        {t("ChatGPT shared usage")}
      </span>
      <ChatGptUsageButton />
    </div>
  );
}
