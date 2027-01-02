// The two rows most settings are: one with a switch and one with a list of choices, each with a reset while its value
// is not the one it ships with.
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useState, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { SettingResetButton, SettingsRow } from "./settings-layout";

interface RowWords {
  id?: string;
  title: string;
  description?: ReactNode;
  status?: ReactNode;
  managed?: boolean;
  disabled?: boolean;
  /** What the reset is called and does; false while the value is the default. */
  reset?: false | { label: string; run: () => void };
  children?: ReactNode;
}

const resetButton = (reset: RowWords["reset"]) =>
  reset ? <SettingResetButton label={reset.label} onReset={reset.run} /> : undefined;

export function SwitchRow({
  checked,
  disabled,
  onChange,
  reset,
  ...row
}: RowWords & { checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <SettingsRow
      {...row}
      reset={resetButton(reset)}
      control={
        <Switch aria-label={row.title} checked={checked} disabled={disabled} onCheckedChange={(on) => onChange(!!on)} />
      }
    />
  );
}

export function ChoiceRow<T extends string>({
  value,
  options,
  disabled,
  onChange,
  reset,
  width,
  shown,
  ...row
}: RowWords & {
  /** The text on the button, where it is not the chosen option's own. */
  shown?: string;
  value: T;
  options: readonly { value: T; label: string; disabled?: boolean }[];
  onChange: (value: T) => void;
  /** A width utility of the list's button, where T3 Code gives it one. */
  width?: string;
}) {
  return (
    <SettingsRow
      {...row}
      reset={resetButton(reset)}
      control={
        <ChoiceSelect
          label={row.title}
          value={value}
          options={options}
          disabled={disabled}
          onChange={onChange}
          shown={shown}
          className={width}
        />
      }
    />
  );
}

type NativeSwitch = { enabled: boolean; locked: boolean };

/** A switch the app itself keeps: `command` takes the new value, or null to read it. */
export function NativeSwitchRow({
  command,
  ...row
}: Omit<RowWords, "disabled" | "managed" | "reset"> & { command: string }) {
  const client = useQueryClient();
  const queryKey = ["native-switch", command];
  const setting = useQuery({ queryKey, queryFn: () => invoke<NativeSwitch>(command, { enabled: null }), retry: false });
  const save = useMutation({
    mutationFn: (enabled: boolean) => invoke<NativeSwitch>(command, { enabled }),
    onSuccess: (kept) => client.setQueryData(queryKey, kept),
  });
  const problem = save.error ?? setting.error;
  return (
    <SwitchRow
      {...row}
      status={problem ? <span role="alert">{String(problem)}</span> : row.status}
      managed={setting.data?.locked}
      disabled={!setting.data || setting.data.locked || save.isPending}
      checked={setting.data?.enabled ?? false}
      onChange={(on) => save.mutate(on)}
    />
  );
}

/** A whole number, saved when the field is left or Enter is pressed. Escape puts the saved one back. */
export function NumberField({
  label,
  value,
  min,
  max,
  disabled,
  placeholder,
  onSave,
  onClear,
}: {
  label: string;
  value: number | null;
  min: number;
  max: number;
  disabled?: boolean;
  placeholder?: string;
  onSave: (value: number) => void;
  /** An emptied field is a value of its own; without this it goes back to the saved number. */
  onClear?: () => void;
}) {
  const [draft, setDraft] = useState<string>();
  const save = () => {
    if (draft === undefined) return;
    setDraft(undefined);
    if (!draft.trim()) return onClear?.();
    const typed = Math.round(Number(draft));
    if (typed >= min && typed <= max && typed !== value) onSave(typed);
  };
  return (
    <div className="settings-field-number">
      <Input
        label={label}
        hideLabel
        type="number"
        min={min}
        max={max}
        disabled={disabled}
        placeholder={placeholder}
        value={draft ?? value ?? ""}
        onChange={(event) => setDraft(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing || event.keyCode === 229) return;
          if (event.key === "Enter") save();
          if (event.key !== "Escape" || draft === undefined) return;
          // The Escape that drops a draft does not close the page too.
          event.preventDefault();
          event.stopPropagation();
          setDraft(undefined);
        }}
      />
    </div>
  );
}
