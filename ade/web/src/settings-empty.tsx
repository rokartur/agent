// What a settings page shows while it has nothing to list. Adapted from T3 Code,
// apps/web/src/components/PageEmptyState.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";

export function SettingsEmpty({
  icon,
  title,
  description,
  children,
}: {
  icon: IconName;
  title: string;
  description: string;
  children?: ReactNode;
}) {
  return (
    <div className="settings-empty">
      <span className="settings-empty-icon" aria-hidden>
        <span>
          <Icon name={icon} className="size-4.5" />
        </span>
      </span>
      <div>
        <h2>{title}</h2>
        <p>{description}</p>
      </div>
      {children}
    </div>
  );
}

export function SettingsTile({ icon, title, description }: { icon: IconName; title: string; description: string }) {
  return (
    <div className="settings-empty-tile">
      <span>
        <Icon name={icon} className="size-3.5 text-muted" />
        {title}
      </span>
      <span>{description}</span>
    </div>
  );
}
