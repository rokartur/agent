import type { ComponentProps, ReactNode } from "react";

type Props = Omit<ComponentProps<"button">, "name" | "children"> & {
  /** "Model: Opus 5.6". */
  name: string;
  icon?: ReactNode;
  /** Without one the icon stands alone. */
  label?: string;
  after?: ReactNode;
};

/** The button of a picker in the composer's tray. */
export function PickerButton({ name, icon, label, after, ...button }: Props) {
  return (
    <button {...button} type="button" aria-label={name} data-slot="composer-picker">
      {icon}
      {label && <span className="truncate">{label}</span>}
      {after}
    </button>
  );
}
