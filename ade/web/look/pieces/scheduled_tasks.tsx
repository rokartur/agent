import type { AutomationsView, Upcoming } from "../../src/automations-ipc";
import { TasksFace } from "../../src/automations-tasks";
import data from "./automations.json";

const none = () => {};

export default () => (
  <div style={{ padding: 24 }}>
    <TasksFace
      view={data.view as unknown as AutomationsView}
      upcoming={data.upcoming as Upcoming[]}
      loadError={null}
      failure="Saving the task failed. Give the task a name."
      now={Date.now()}
      expanded={null}
      runsOf={() => null}
      onDismiss={none}
      onNew={none}
      onEdit={none}
      onDelete={none}
      onAddress={none}
      onDeliveries={none}
      onExpand={none}
      onEnable={none}
      onRun={none}
      onPostpone={none}
      onSkip={none}
      onWebhooks={none}
    />
  </div>
);
