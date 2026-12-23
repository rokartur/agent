// The keep awake button of the sidebar's footer, the one ADE's native footer has (`render_sidebar_footer` in
// ade/src/main.rs): pressed while `keep_awake` is on and warm while the app holds the computer awake. A click flips
// the setting, and the app takes or drops the hold at once; the hold itself ends with the last turn or the window.
import { cn } from "cn";
import { useEffect, useState } from "react";
import { useManagedPolicy } from "./managed-policy";
import { errorText, setKeepAwake, useBackgroundState, type Awake } from "./background-ipc";
import { awakeTitle } from "./background-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

/** A turn's end reaches the page about when the app drops the hold, so the button asks once more after this long. */
const SETTLE_MS = 1_000;

/**
 * `running` is any value that changes when a turn starts or ends in the window, such as the number of working
 * threads: the button reads the hold again when it changes. It also reads when the pointer or the focus reaches it.
 */
export function KeepAwakeToggle({ running }: { running?: unknown }) {
  const { state, apply, refresh } = useBackgroundState();
  const [failure, setFailure] = useState<string | null>(null);
  useEffect(() => {
    refresh();
    const again = setTimeout(refresh, SETTLE_MS);
    return () => clearTimeout(again);
  }, [running, refresh]);
  // Nothing to press before the app says what the setting is.
  if (!state) return null;
  const { awake } = state;
  return (
    <KeepAwakeFace
      awake={awake}
      failure={failure}
      onLook={refresh}
      onToggle={() => {
        setFailure(null);
        void setKeepAwake(!awake.enabled).then(apply, (problem: unknown) => setFailure(errorText(problem)));
      }}
    />
  );
}

/** The button for one state, without the app around it. */
export function KeepAwakeFace({
  awake,
  failure,
  onToggle,
  onLook,
}: {
  awake: Awake;
  /** Why the last click changed nothing. */
  failure: string | null;
  onToggle: () => void;
  onLook?: () => void;
}) {
  const t = useTranslation();
  const policy = useManagedPolicy();
  return (
    <>
      <button
        type="button"
        aria-label={t("Keep awake while agents work")}
        aria-pressed={awake.enabled}
        // Not `disabled`: the button keeps the focus and its tooltip, which says the policy sets it.
        aria-disabled={awake.locked || undefined}
        title={
          failure ??
          awakeTitle(awake, t) +
            (awake.locked && policy ? " " + t("Managed by {organization}.", { organization: policy.owner }) : "")
        }
        data-testid="keep-awake"
        data-held={awake.held}
        onClick={awake.locked ? undefined : onToggle}
        onPointerEnter={onLook}
        onFocus={onLook}
        className={cn(
          "rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground aria-pressed:text-foreground",
          awake.held && "text-warning hover:text-warning aria-pressed:text-warning",
          failure && "text-danger hover:text-danger aria-pressed:text-danger",
          !awake.enabled && "opacity-50",
          awake.locked && "cursor-not-allowed",
        )}
      >
        <Icon name="sun" />
      </button>
      {failure && (
        <span role="alert" className="sr-only">
          {failure}
        </span>
      )}
    </>
  );
}
