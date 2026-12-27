import { AlertContent, AlertDescription, AlertDismiss, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";

const tones = ["info", "success", "warning", "danger"] as const;

export default () => (
  <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 24 }}>
    {tones.map((tone) => (
      <AlertRoot key={tone} tone={tone}>
        <AlertIcon />
        <AlertContent>
          <AlertTitle>Nothing was changed</AlertTitle>
          <AlertDescription>Changes that write it are refused until it is fixed, so nothing in it is lost.</AlertDescription>
        </AlertContent>
        {tone === "warning" && <Button variant="secondary" size="sm">Turn on</Button>}
        {tone === "success" && <Button variant="ghost" size="sm">Dismiss</Button>}
      </AlertRoot>
    ))}
    <AlertRoot tone="warning" role="status">
      <AlertIcon />
      <AlertContent>
        <AlertDescription>The saved answers cannot be used as they are.</AlertDescription>
      </AlertContent>
    </AlertRoot>
    <AlertRoot tone="danger" onDismiss={() => {}}>
      <AlertIcon />
      <AlertContent>
        <AlertTitle>The device did not answer</AlertTitle>
        <AlertDescription>
          It was asked to start and has not said that it did for more than two minutes, so this window stopped waiting. Try to start it again.
        </AlertDescription>
      </AlertContent>
      <AlertDismiss aria-label="Dismiss device error" />
    </AlertRoot>
  </div>
);
