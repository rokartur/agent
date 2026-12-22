// Where a generated key's value comes from, as the chain T3 Code shows behind its layers button: the project's own
// settings, this device's settings.json, the repository's agent.json and the built-in default. Rust resolves the
// layers and says which one wins in the field's marker (ade/tauri/src/settings.rs); this reads the marker back, and
// the same key at device scope fills in the layers under the project's.
import { interpolate, msg } from "./internationalization";
import type { SettingField } from "./ipc";

export type Marker =
  | { readonly kind: "overrides"; readonly layer: string }
  | { readonly kind: "set"; readonly layer: string }
  | { readonly kind: "from"; readonly layer: string; readonly value?: string }
  | { readonly kind: "unset" }
  | { readonly kind: "locked"; readonly layer: string };

/** The marker Rust writes for a key: "Overrides settings.json", "120, from settings.json", "Locked by <policy>". */
export function parseMarker(marker: string): Marker {
  const text = marker.trim();
  if (text.startsWith("Locked by ")) return { kind: "locked", layer: text.slice("Locked by ".length) };
  if (text.startsWith("Overrides ")) return { kind: "overrides", layer: text.slice("Overrides ".length) };
  if (text.startsWith("Set in ")) return { kind: "set", layer: text.slice("Set in ".length) };
  if (text.startsWith("From ")) return { kind: "from", layer: text.slice("From ".length) };
  // A list's own commas come before the last ", from".
  const at = text.lastIndexOf(", from ");
  if (at < 0) return { kind: "unset" };
  const value = text.slice(0, at);
  return { kind: "from", layer: text.slice(at + ", from ".length), value: value === "Empty" ? "" : value };
}

export type InheritanceLayerKey = "project" | "device" | "repository" | "default";

export interface InheritanceLayer {
  readonly key: InheritanceLayerKey;
  /** The layer's English name; a project's is its folder. */
  readonly label: string;
  /** The value the layer sets as the page shows it, or null when it sets none or a layer over it hides it. */
  readonly value: string | null;
  /** Whether this layer's value is the one in effect. */
  readonly effective: boolean;
}

export type InheritanceState = "overridden" | "inherited" | "device" | "default" | "locked";

export interface FieldInheritance {
  readonly state: InheritanceState;
  /** One line in English, for the button's name. */
  readonly summary: string;
  /** The same line as a message and its values, for the active language. */
  readonly message: { readonly source: string; readonly values?: Readonly<Record<string, string>> };
  readonly layers: readonly InheritanceLayer[];
  /** At device scope: the projects whose own settings win over this value. */
  readonly overriddenBy: readonly { readonly project: string; readonly path?: string; readonly value: string }[];
}

/** A value as the page shows it; secrets stay as Rust masked them. */
export function displayValue(field: SettingField): string {
  if (field.path[0] === "env") return field.own;
  const { value } = field;
  if (field.kind === "switch") return value === true ? "On" : "Off";
  if (Array.isArray(value))
    return value.map((entry) => (typeof entry === "object" ? JSON.stringify(entry) : String(entry))).join(", ");
  if (value === null || value === undefined) return "";
  if (typeof value === "object") return field.set_here && field.own ? field.own : JSON.stringify(value);
  return String(value);
}

const LAYER_LABELS: Readonly<Record<Exclude<InheritanceLayerKey, "project">, string>> = {
  device: msg("This device"),
  repository: "agent.json",
  default: msg("Default"),
};

/**
 * The chain behind `field`, read at `scope`. `device` is the same key read at device scope, which gives a project's
 * chain the value under its own; `override` is the key read for `project` while the page shows this device.
 */
export function fieldInheritance(input: {
  scope: "device" | "project";
  /** The project's folder name. */
  project?: string;
  field: SettingField;
  device?: SettingField;
  override?: SettingField;
  projects?: FieldInheritance["overriddenBy"];
}): FieldInheritance {
  const { scope, field } = input;
  const marker = parseMarker(field.marker);
  const fromT3 =
    field.path[0] === "defaultThreadEnvMode" ||
    field.path[0] === "defaultProjectScripts" ||
    (field.path.join(".") === "worktree.submodules" &&
      (marker.kind === "from" || marker.kind === "overrides") &&
      marker.layer === "t3.json");
  const order: InheritanceLayerKey[] =
    scope === "project" ? ["project", "device", "repository", "default"] : ["device", "default"];
  const chain = (effective: InheritanceLayerKey | null, values: Partial<Record<InheritanceLayerKey, string | null>>) =>
    order.map((key) => ({
      key,
      label: key === "project" ? (input.project ?? "") : key === "repository" && fromT3 ? "t3.json" : LAYER_LABELS[key],
      value: values[key] ?? null,
      effective: key === effective,
    }));
  const summary = (source: string, values?: Record<string, string>) => ({
    summary: interpolate(source, values),
    message: values ? { source, values } : { source },
  });

  if (field.locked || marker.kind === "locked") {
    const policy = marker.kind === "locked" ? marker.layer : "";
    return {
      state: "locked",
      ...(policy
        ? summary(msg("Locked by {policy}"), { policy })
        : summary(field.marker || msg("Locked by your organization"))),
      layers: [],
      overriddenBy: [],
    };
  }

  const shown = displayValue(field);
  if (scope === "device") {
    const overriddenBy =
      input.projects ??
      (input.override?.set_here && input.project
        ? [{ project: input.project, value: displayValue(input.override) }]
        : []);
    if (field.set_here)
      return {
        state: "device",
        ...summary(msg("Set on this device")),
        layers: chain("device", { device: shown }),
        overriddenBy,
      };
    return {
      state: "default",
      ...summary(msg("Built-in default")),
      layers: chain("default", { default: shown }),
      overriddenBy,
    };
  }

  // What the layers under the project hold, as far as the device's own view shows them.
  const below: Partial<Record<InheritanceLayerKey, string | null>> = {};
  if (input.device) {
    if (input.device.set_here) below.device = displayValue(input.device);
    else if (parseMarker(input.device.marker).kind !== "unset") below.default = displayValue(input.device);
  }
  if (field.set_here)
    return {
      state: "overridden",
      ...summary(msg("Overridden for this project")),
      layers: chain("project", { ...below, project: shown }),
      overriddenBy: [],
    };
  const source = marker.kind === "from" ? marker.layer : "default";
  if (source === "settings.json")
    return {
      state: "inherited",
      ...summary(msg("Inherited from this device")),
      layers: chain("device", { ...below, device: shown }),
      overriddenBy: [],
    };
  if (source === "t3.json")
    return {
      state: "inherited",
      ...summary(msg("Inherited from {layer}"), { layer: source }),
      layers: chain("repository", { ...below, repository: shown }),
      overriddenBy: [],
    };
  if (source === "agent.json")
    return {
      state: "inherited",
      ...summary(msg("Inherited from the repository's agent.json")),
      layers: chain("repository", { ...below, repository: shown }),
      overriddenBy: [],
    };
  if (source === "default")
    return {
      state: "default",
      ...summary(msg("Built-in default")),
      layers: chain("default", { ...below, default: marker.kind === "unset" ? null : shown }),
      overriddenBy: [],
    };
  return {
    state: "inherited",
    ...summary(msg("Inherited from {layer}"), { layer: source }),
    layers: chain(null, below),
    overriddenBy: [],
  };
}
