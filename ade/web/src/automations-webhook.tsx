// A webhook task's address and the requests it received. Adapted from T3 Code,
// apps/web/src/components/settings/ScheduledTasksSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import {
  AUTOMATIONS_KEY,
  rotateWebhook,
  webhookAddress,
  webhookDeliveries,
  type Delivery,
  type Task,
} from "./automations-ipc";
import { curlExample, DELIVERY_OUTCOME, errorText } from "./automations-model";
import { since } from "./client-access-model";
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ConfirmDialog } from "./tool-settings-layout";
import { useNow } from "./use-now";

/** The address that starts the task. Whoever has it can use it, so it is read only where it is shown. */
export function WebhookAddressField({ task }: { task: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = [AUTOMATIONS_KEY, "address", task];
  const address = useQuery({ queryKey: key, queryFn: () => webhookAddress(task), gcTime: 0 });
  const [copied, setCopied] = useState("");
  const [asking, setAsking] = useState(false);
  if (address.isError) return <p className="text-sm text-danger">{errorText(address.error)}</p>;
  if (!address.data) return null;
  const { url, path, has_secret } = address.data;
  const curl = has_secret ? null : curlExample(address.data);
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(text);
    } catch (error) {
      notify({
        type: "error",
        title: t("Failed to copy webhook URL to the clipboard."),
        description: errorText(error),
      });
    }
  };
  const rotate = async () => {
    try {
      client.setQueryData(key, await rotateWebhook(task));
      return true;
    } catch (error) {
      notify({ type: "error", title: t("Could not rotate webhook URL"), description: errorText(error) });
      return false;
    }
  };
  return (
    <div className="space-y-1.5">
      <div className="flex items-center gap-2">
        <div className="min-w-0 flex-1">
          <Input
            label={t("Webhook URL")}
            hideLabel
            readOnly
            value={url ?? path}
            onFocus={(event) => event.currentTarget.select()}
          />
        </div>
        <Button type="button" size="sm" variant="secondary" disabled={!url} onClick={() => url && void copy(url)}>
          <Icon name={url && copied === url ? "check" : "copy"} className="size-3.5" />
          {url && copied === url ? t("Copied") : t("Copy")}
        </Button>
        <Button type="button" size="sm" variant="secondary" onClick={() => setAsking(true)}>
          {t("Rotate")}
        </Button>
      </div>
      <p className="text-xs text-muted">
        {url
          ? t("Reaches this computer only. Send a POST request.")
          : t("Turn on “Receive webhooks on this computer” to get the full address.")}{" "}
        {curl && (
          <button type="button" className="underline underline-offset-2" onClick={() => void copy(curl)}>
            {copied === curl ? t("Copied") : t("Copy a curl example")}
          </button>
        )}
      </p>
      {asking && (
        <ConfirmDialog
          title={t("Rotate this webhook URL?")}
          description={t("The current URL stops working.")}
          confirmLabel={t("Rotate")}
          onConfirm={rotate}
          onClose={() => setAsking(false)}
        />
      )}
    </div>
  );
}

/** The address of a task whose other fields are kept in a workflow. */
export function AddressDialog({ task, onClose }: { task: Task; onClose: () => void }) {
  const t = useTranslation();
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader title={t("Webhook URL")} description={task.title} />
        <DialogBody>
          <WebhookAddressField task={task.id} />
          <DialogFooter>
            <Button size="sm" onClick={onClose}>
              {t("Done")}
            </Button>
          </DialogFooter>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export function DeliveriesDialog({ task, onClose }: { task: Task; onClose: () => void }) {
  const t = useTranslation();
  const now = useNow();
  const deliveries = useQuery({
    queryKey: [AUTOMATIONS_KEY, "deliveries", task.id],
    queryFn: () => webhookDeliveries(task.id),
  });
  const [selected, setSelected] = useState<Delivery | null>(null);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="flex w-[min(96vw,42rem)] flex-col overflow-hidden">
        <DialogHeader
          title={t("Deliveries · {title}", { title: task.title })}
          description={t("Recent requests to this task's webhook URL.")}
        />
        <DialogBody className="flex min-h-0 flex-col">
          <div className="-mx-6 min-h-0 overflow-y-auto px-6 pb-6">
            {deliveries.isError ? (
              <p className="text-sm text-danger">{errorText(deliveries.error)}</p>
            ) : selected ? (
              <DeliveryDetail delivery={selected} now={now} />
            ) : !deliveries.data ? (
              <p role="status" className="text-sm text-muted">
                {t("Loading deliveries…")}
              </p>
            ) : deliveries.data.length === 0 ? (
              <p className="text-sm text-muted">{t("No requests yet.")}</p>
            ) : (
              <ul className="divide-y divide-border">
                {deliveries.data.map((delivery) => (
                  <li key={delivery.id}>
                    <button
                      type="button"
                      className="flex w-full flex-wrap items-center gap-2 py-2 text-left text-sm hover:bg-surface-muted/40"
                      onClick={() => setSelected(delivery)}
                    >
                      <OutcomeBadge delivery={delivery} />
                      <span>{delivery.method}</span>
                      <span className="text-muted">{since(delivery.at, now, t)}</span>
                      {delivery.detail && <span className="text-muted">{delivery.detail}</span>}
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
          <DialogFooter className="mt-0">
            {selected ? (
              <Button size="sm" variant="secondary" onClick={() => setSelected(null)}>
                {t("Back")}
              </Button>
            ) : (
              <Button
                size="sm"
                variant="secondary"
                disabled={deliveries.isFetching}
                onClick={() => void deliveries.refetch()}
              >
                {t("Refresh")}
              </Button>
            )}
            <Button size="sm" onClick={onClose}>
              {t("Done")}
            </Button>
          </DialogFooter>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function OutcomeBadge({ delivery }: { delivery: Delivery }) {
  const t = useTranslation();
  const { label, tone } = DELIVERY_OUTCOME[delivery.outcome];
  return (
    <Badge tone={tone} size="sm">
      {t(label)}
    </Badge>
  );
}

function DeliveryDetail({ delivery, now }: { delivery: Delivery; now: number }) {
  const t = useTranslation();
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <OutcomeBadge delivery={delivery} />
        <span>
          {delivery.method} · {since(delivery.at, now, t)}
        </span>
      </div>
      {delivery.detail && <p className="text-sm text-muted">{delivery.detail}</p>}
      <Block title={t("Prompt sent to the agent")}>
        {delivery.prompt ?? t("No run was started for this request.")}
      </Block>
      {delivery.headers.length > 0 && <Block title={t("Headers")}>{delivery.headers.join("\n")}</Block>}
      {delivery.query && <Block title={t("Query")}>{delivery.query}</Block>}
      <Block title={delivery.truncated ? t("Body (truncated)") : t("Body")}>{delivery.body || t("(empty)")}</Block>
    </div>
  );
}

function Block({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="space-y-1">
      <p className="text-sm font-medium">{title}</p>
      <pre className="max-h-64 overflow-auto rounded-md bg-surface-muted p-2 text-xs break-all whitespace-pre-wrap select-text">
        {children}
      </pre>
    </div>
  );
}
