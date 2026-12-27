import { Button } from "@rokartur/ui/button";
import {
  EmptyStateActions,
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { Icon } from "../../src/icon";

export default () => (
  <div style={{ width: 640 }}>
    <EmptyStateRoot>
      <EmptyStateIcon><Icon name="inbox" /></EmptyStateIcon>
      <EmptyStateBody>
        <EmptyStateTitle>No activity yet</EmptyStateTitle>
        <EmptyStateDescription>Codex and Claude Code report their limits while a session runs here, and Codex also writes them to its own files.</EmptyStateDescription>
      </EmptyStateBody>
      <EmptyStateActions>
        <Button variant="secondary" size="sm">Open a session</Button>
        <Button size="sm">Try again</Button>
      </EmptyStateActions>
    </EmptyStateRoot>
    <EmptyStateRoot className="w-full max-w-lg px-8 py-12">
      <EmptyStateIcon><Icon name="triangle-alert" className="size-6" /></EmptyStateIcon>
      <EmptyStateBody>
        <EmptyStateTitle>The settings of this computer could not be read and nothing below is what it seems to be</EmptyStateTitle>
        <EmptyStateDescription>Type an address, a search or a file path above.</EmptyStateDescription>
        <Button variant="secondary" size="sm">Retry</Button>
      </EmptyStateBody>
    </EmptyStateRoot>
  </div>
);
