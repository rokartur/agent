import { Button } from "@rokartur/ui/button";
import { Component, type ReactNode } from "react";
import { useTranslation } from "./internationalization";

/** Show the message only on request. Render errors can include the user's own file names and text. */
export function RenderFailure({ error, reset }: { error: unknown; reset: () => void }) {
  const t = useTranslation();
  const detail = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return (
    <section role="alert" className="h-full overflow-auto p-5 text-sm text-foreground">
      <div className="mx-auto flex min-h-full max-w-md flex-col items-start justify-center gap-3">
        <h2 className="text-base font-semibold">{t("Could not display this view")}</h2>
        <p className="text-secondary">{t("Try opening this view again. You can still use the other panels.")}</p>
        {detail && (
          <details className="w-full">
            <summary className="w-fit cursor-pointer rounded-md font-medium hover:text-accent-ink">
              {t("Error details")}
            </summary>
            <pre className="mt-2 max-h-48 overflow-auto rounded-panel border border-border bg-surface-muted p-3 text-xs whitespace-pre-wrap [overflow-wrap:anywhere]">
              {detail}
            </pre>
          </details>
        )}
        <Button onClick={reset}>{t("Try again")}</Button>
      </div>
    </section>
  );
}

type Props = { children: ReactNode; resetKey: string };
type State = { failed: boolean; error?: unknown; resetKey: string };

export class RenderErrorBoundary extends Component<Props, State> {
  override state: State = { failed: false, resetKey: this.props.resetKey };

  static getDerivedStateFromProps(props: Props, state: State) {
    return props.resetKey === state.resetKey ? null : { failed: false, error: undefined, resetKey: props.resetKey };
  }

  static getDerivedStateFromError(error: unknown) {
    return { failed: true, error };
  }

  override render() {
    if (this.state.failed)
      return (
        <RenderFailure error={this.state.error} reset={() => this.setState({ failed: false, error: undefined })} />
      );
    return this.props.children;
  }
}
