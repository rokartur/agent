// The app behind the keymap's pieces: keybindings.json as a text the page holds. Import it before anything of src.
const PATH = "/home/.agents/app/keybindings.json";
let text = "{}";
const file = () => ({ path: PATH, text });
const answers: Record<string, (args: Record<string, unknown>) => unknown> = {
  keybinding_file: file,
  write_keybinding_file: (args) => {
    text = String(args.text);
    return file();
  },
  project_clones: () => [],
  "plugin:event|listen": () => 1,
};

export function holds(value: string) {
  text = value;
}

let callbacks = 0;
Object.assign(window, {
  __TAURI_INTERNALS__: {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback: () => ++callbacks,
    unregisterCallback: () => undefined,
    convertFileSrc: (path: string) => path,
    invoke: async (command: string, args: Record<string, unknown> = {}) => {
      if (!answers[command]) throw `not stubbed: ${command}`;
      return answers[command](args) ?? null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener: () => undefined },
});
