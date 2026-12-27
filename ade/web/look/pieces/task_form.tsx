import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useState } from "react";
import type { Definition } from "../../src/automations-ipc";
import { emptyForm, type TaskForm } from "../../src/automations-model";
import { TaskFields } from "../../src/automations-tasks";
import data from "./automations.json";

/** The dialog of a new task: `TaskDialog` of automations-tasks.tsx, which that file keeps to itself. */
export default () => {
  const [form, setForm] = useState<TaskForm>(emptyForm("/work/site"));
  return (
    <div style={{ padding: 24 }}>
      <Dialog open>
        <DialogPopup className="w-[min(96vw,40rem)]">
          <DialogHeader
            title="New task"
            description="The session it runs in uses your settings and permission mode, as one you start yourself."
          />
          <DialogBody>
            <form className="flex flex-col gap-4">
              <TaskFields
                form={form}
                problem={null}
                session={undefined}
                definitions={data.definitions as Definition[]}
                change={setForm}
              />
              <div className="flex justify-end gap-2 pt-1">
                <Button type="button" variant="ghost">
                  Cancel
                </Button>
                <Button type="submit" variant="primary">
                  Add task
                </Button>
              </div>
            </form>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </div>
  );
};
