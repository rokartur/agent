// The layers button of a row several computers hold: each value with the computers it is on, and a button that writes
// it on all of them. Adapted from T3 Code, apps/web/src/components/settings/SettingInheritance.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { hostGroups, type HostField } from "./settings-hosts";
import { SettingsIcon } from "./settings-icons";

export function HostLayers({
  field,
  names = {},
  describedBy,
  apply,
}: {
  field: HostField;
  /** The name of each value of a choice. */
  names?: Readonly<Record<string, string>>;
  /** The row's title. */
  describedBy?: string;
  /** Writes a value on every computer of the scope; what each did with it is told over the page. */
  apply: (value: unknown) => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const groups = hostGroups(field);
  const summary = field.mixed ? t("The computers hold different values") : t("Same on all computers");
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        aria-label={t("{overrideSummary}. Show where this value comes from", { overrideSummary: summary })}
        aria-describedby={describedBy}
        title={summary}
        data-accent={field.mixed ? "" : undefined}
        className="settings-micro"
      >
        <SettingsIcon name="layers" />
      </PopoverTrigger>
      <PopoverContent align="start" className="settings-inheritance">
        <div className="settings-inheritance-part">
          <ul className="settings-host-groups">
            {groups.map((group) => {
              const shown = (names[group.shown] ? t(names[group.shown]!) : group.shown) || t("Not set");
              const computers = group.computers.join(", ");
              return (
                <li key={JSON.stringify(group.value)}>
                  <span className="min-w-0">
                    <span className="block truncate text-foreground">{shown}</span>
                    <span className="block text-xs">
                      {group.isDefault ? `${computers} · ${t("Default")}` : computers}
                    </span>
                  </span>
                  {group.applies && (
                    <Button
                      size="sm"
                      variant="secondary"
                      className="h-6 min-h-6 shrink-0 px-2 text-xs"
                      aria-label={t("Apply {value} to all computers", { value: shown })}
                      onClick={() => {
                        setOpen(false);
                        apply(group.value);
                      }}
                    >
                      {t("Apply to all")}
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
          {!field.mixed && <p className="px-2 pt-1.5 text-xs text-muted">{t("Same on all computers")}</p>}
        </div>
      </PopoverContent>
    </Popover>
  );
}
