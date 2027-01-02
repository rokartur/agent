// The header of Usage, after T3 Code's UsagePage.tsx (MIT): what is counted on the left, the period and the metric on the
// right. Under 896 px the two rows of buttons become lists.
import { Button } from "@rokartur/ui/button";
import { Menu, MenuCheckboxItem, MenuContent, MenuItem, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import { SegmentedControlItem, SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { cn } from "cn";
import type { ReactNode } from "react";
import { Icon, ToolbarGlyph } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { label as keyLabel, parse } from "./keys";
import { platformContext } from "./keys-context";
import { ProviderMark } from "./usage-mark";
import {
  METRICS,
  WINDOWS,
  providerLabel,
  windowRange,
  type Preferences,
  type UsageWindow,
  type WindowDays,
} from "./usage-model";
import { WorkspaceBreadcrumb } from "./workspace-breadcrumb";

type Props = {
  preferences: Preferences;
  update: (change: Partial<Preferences>) => void;
  /** Every provider the figures name, the hidden ones too. */
  providers: readonly string[];
  span: UsageWindow;
  busy: boolean;
  refresh: () => void;
  close: () => void;
  /** Left out while there is nothing to price. */
  openPrices?: () => void;
  openAccess?: () => void;
};

type Option = { value: string; label: string; title: string };

export function UsageHeader(props: Props) {
  const { preferences, update, providers, span, busy, refresh, close } = props;
  const { translate: t, formattingLocale } = useLocale();
  const { metric, windowDays } = preferences;
  const limits = metric === "limits";
  const period = {
    label: t("Usage period"),
    value: String(windowDays),
    options: WINDOWS.map(({ days, label }, index) => option(t(label), String(days), periodKey(index))),
    onChange: (value: string) => update({ windowDays: Number(value) as WindowDays }),
  };
  const view = {
    label: t("Usage metric"),
    value: metric,
    options: METRICS.map(({ value, label, key }) => option(t(label), value, key)),
    onChange: (value: string) => update({ metric: METRICS.find((each) => each.value === value)!.value }),
  };
  return (
    <header className="@container/usage-header flex min-h-12 shrink-0 items-center gap-1 border-b border-border ps-5 pe-2">
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <WorkspaceBreadcrumb
          label={t("Usage breadcrumb")}
          items={[
            <h1>{t("Usage")}</h1>,
            <SourceMenu {...props} />,
            <ProviderMenu
              all={providers}
              hidden={new Set(preferences.hiddenProviders)}
              onChange={(hiddenProviders) => update({ hiddenProviders })}
            />,
          ]}
        />
        {!limits && (
          <span className="hidden min-w-0 truncate text-xs text-muted @7xl/usage-header:block">
            {t("{start} to {end}", windowRange(span, formattingLocale))}
          </span>
        )}
        <div className="ms-auto hidden shrink-0 items-center gap-2 @4xl/usage-header:flex">
          {!limits && <Segments {...period} />}
          <Segments {...view} />
        </div>
        <div className="ms-auto flex shrink-0 items-center gap-1 @4xl/usage-header:hidden">
          {!limits && <Compact {...period} />}
          <Compact {...view} />
        </div>
      </div>
      <Button
        variant="ghost"
        size="sm"
        className="ms-1"
        disabled={busy}
        aria-busy={busy}
        aria-label={limits ? t("Refresh limits") : t("Refresh usage")}
        title={`${limits ? t("Refresh limits") : t("Refresh usage")} (R)`}
        onClick={refresh}
      >
        <Icon name="refresh-cw" className={cn("size-3.5", busy && "motion-safe:animate-spin")} />
      </Button>
      <Button variant="ghost" size="sm" aria-label={t("Close")} title={`${t("Close")} (Esc)`} onClick={close}>
        <Icon name="close" />
      </Button>
    </header>
  );
}

const option = (label: string, value: string, key: string): Option => ({
  value,
  label,
  title: `${label} (${keyLabel(parse(key)!)})`,
});

/** Command 3 and 4 with Shift are macOS screenshots, so those two take Option as well. */
const periodKey = (index: number) =>
  `${platformContext().isMac && index >= 2 ? "alt-shift-" : ""}secondary-${index + 1}`;

type ChoiceProps = { label: string; value: string; options: Option[]; onChange: (value: string) => void };

function Segments({ label, value, options, onChange }: ChoiceProps) {
  return (
    <SegmentedControlRoot label={label} options={options} value={value} onValueChange={onChange}>
      <SegmentedControlList
        renderItem={(each) => (
          <SegmentedControlItem
            key={each.value}
            option={each}
            title={options.find((candidate) => candidate.value === each.value)?.title}
          />
        )}
      />
    </SegmentedControlRoot>
  );
}

function Compact({ label, value, options, onChange }: ChoiceProps) {
  return (
    <SelectRoot label={label} options={options} value={value} onValueChange={onChange}>
      <SelectControl>
        <SelectTrigger
          aria-label={label}
          className="min-h-7 w-auto gap-1 border-transparent bg-transparent px-2 text-muted hover:border-transparent"
        />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

function CrumbTrigger({ children }: { children: ReactNode }) {
  return (
    <MenuTrigger className="group flex max-w-full min-w-0 items-center gap-1 rounded-sm text-foreground">
      <span className="min-w-0 truncate">{children}</span>
      <Icon
        name="chevron-down"
        className="size-3.5 text-muted opacity-60 transition-opacity group-hover:opacity-100 group-data-open:opacity-100"
      />
    </MenuTrigger>
  );
}

function SourceMenu({ openPrices, openAccess }: Props) {
  const t = useTranslation();
  return (
    <Menu>
      <CrumbTrigger>{t("This computer")}</CrumbTrigger>
      <MenuContent align="start">
        <MenuItem disabled={!openPrices} onSelect={openPrices}>
          <Icon name="settings-2" />
          {t("Model prices")}
        </MenuItem>
        {openAccess && (
          <MenuItem onSelect={openAccess}>
            <ToolbarGlyph name="shield" />
            {t("Usage access")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}

function ProviderMenu({
  all,
  hidden,
  onChange,
}: {
  all: readonly string[];
  hidden: ReadonlySet<string>;
  onChange: (hidden: string[]) => void;
}) {
  const t = useTranslation();
  const shown = all.filter((provider) => !hidden.has(provider));
  const text = () => {
    if (shown.length === all.length) return t("All providers");
    if (shown.length === 0) return t("No providers");
    return shown.length === 1 ? providerLabel(shown[0]) : t("{count} providers", { count: shown.length });
  };
  const toggle = (provider: string, show: boolean) => {
    const next = new Set(hidden);
    if (show) next.delete(provider);
    else next.add(provider);
    onChange([...next].sort());
  };
  return (
    <Menu>
      <CrumbTrigger>{text()}</CrumbTrigger>
      <MenuContent align="start">
        <MenuCheckboxItem
          value="all"
          checked={shown.length === all.length}
          onCheckedChange={(checked) => onChange(checked ? [] : [...all])}
        >
          {t("All providers")}
        </MenuCheckboxItem>
        {all.length > 0 && <MenuSeparator />}
        {all.map((provider) => (
          <MenuCheckboxItem
            key={provider}
            value={`provider:${provider}`}
            checked={!hidden.has(provider)}
            onCheckedChange={(checked) => toggle(provider, checked)}
          >
            <span className="flex min-w-0 items-center gap-2">
              <ProviderMark provider={provider} className="size-3.5" />
              <span className="truncate">{providerLabel(provider)}</span>
            </span>
          </MenuCheckboxItem>
        ))}
      </MenuContent>
    </Menu>
  );
}
