// Settings → Chat: where a subagent, a side chat or a fork opens, T3 Code's "Subagents and side chats" row
// (`sideThreadOpenTarget`). The choice is the device's, and only says where the next one opens.
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SettingRow } from "./sidebar-settings";
import { DEFAULT_SIDE_THREAD_OPEN_TARGET, OPEN_TARGET, type SideThreadOpenTarget } from "./side-chat-model";
import { useSideThreadOpenTarget, type SideChatPrefsStore } from "./side-chat-prefs";

const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

/** The row as a plain view of the choice. */
export function OpenTargetRow({
  target,
  onChange,
  onReset,
  apple = mac,
}: {
  target: SideThreadOpenTarget;
  onChange: (target: SideThreadOpenTarget) => void;
  onReset: () => void;
  /** The device names its "open elsewhere" key ⌘, not Ctrl. */
  apple?: boolean;
}) {
  const t = useTranslation();
  return (
    <SettingRow
      title={t(OPEN_TARGET.title)}
      description={OPEN_TARGET.description(target, apple)}
      reset={
        target === DEFAULT_SIDE_THREAD_OPEN_TARGET ? null : (
          <button
            type="button"
            aria-label={t(OPEN_TARGET.reset)}
            title={t(OPEN_TARGET.reset)}
            className="sb-setting-reset"
            onClick={onReset}
          >
            <Icon name="undo-2" className="size-3.5" />
          </button>
        )
      }
      control={
        <SelectRoot
          label={t(OPEN_TARGET.title)}
          options={OPEN_TARGET.options.map(({ value, label }) => ({ value, label: t(label) }))}
          value={target}
          onValueChange={(next) => onChange(next as SideThreadOpenTarget)}
        >
          <SelectControl>
            <SelectTrigger aria-label={t(OPEN_TARGET.title)} className="w-full" />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
      }
    />
  );
}

/** The row with the device's choice. Open side chats stay where they are when it changes. */
export function SideChatOpenTargetSetting({ store }: { store?: SideChatPrefsStore }) {
  const [target, set, reset] = useSideThreadOpenTarget(store);
  return <OpenTargetRow target={target} onChange={set} onReset={reset} />;
}
