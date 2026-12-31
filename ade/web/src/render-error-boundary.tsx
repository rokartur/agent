import { Button } from "@rokartur/ui/button";
import { Component, type ReactNode } from "react";
import { useTranslation } from "./internationalization";

/** Show the message only on request. Render errors can include the user's own file names and text. */
export function RenderFailure({ error, reset }: { error: unknown; reset: () => void }) {
  const t = useTranslation();
  const detail = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  return (
    <section role="alert" className="flex h-full flex-col items-start justify-center gap-3 overflow-auto p-5 text-sm">
      <h2 className="font-medium">{t("Could not display this view")}</h2>
      <p className="text-secondary">{t("Try opening this view again. You can still use the other panels.")}</p>
      {detail && (
        <details className="w-full">
          <summary className="cursor-pointer">{t("Error details")}</summary>
          <pre className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap break-words">{detail}</pre>
        </details>
      )}
      <Button size="sm" onClick={reset}>
        {t("Try again")}
      </Button>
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
