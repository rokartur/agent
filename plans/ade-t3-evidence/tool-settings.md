# Ustawienia → Narzędzia (T3-099…T3-102 oraz skille, profile, pluginy, MCP, OAuth, Code mode, hooki i LSP Agent CLI)

Wzorzec: [ToolsSettingsPanel w T3 Code 6517](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/apps/web/src/components/settings/ToolsSettingsPanel.tsx), [McpServerDialog](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/apps/web/src/components/settings/McpServerDialog.tsx) i [docs/user/tools.md](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/docs/user/tools.md). Lokalna kopia tylko do odczytu: `/tmp/ade-t3-6517.S7fUck/t3`.

Źródłem prawdy są pliki i reguły Agent CLI, nie `settings.json` T3: `~/.agents/settings.json` (`disabled_mcp`, `approved_mcp`, `disabled_skills`, `skill_profiles`, `active_profiles`, `conflict_priority`, `disabled_plugins`, `plugin_settings`, `code_mode`, `before_tool`, `on_start`, `lsp`, `trusted_projects`), `~/.agents/mcp.json`, `<projekt>/.mcp.json`, `<projekt>/.agents/mcp.json`, `~/.agents/mcp-auth.json`, `~/.agents/plugins/<nazwa>/plugin.json`, `<katalog>/.agents/edit-hooks.json` i katalogi skilli `.agents/skills` oraz `.claude/skills`. Strona zapisuje te same pliki co `/mcp`, `/skills`, `/profile`, `/plugins`, `/trust` i `/settings` w CLI, więc zmiana jest widoczna w obu klientach po starcie lub `/reload` sesji.

## Kontrakt dla właściciela okablowania

Moduł Rust: `ade/tauri/src/tool_settings.rs` z podmodułami w `ade/tauri/src/tool_settings/` (`files.rs`, `mcp.rs`, `found.rs`, `skills.rs`, `plugins.rs`, `hooks.rs`, `sha256.rs`, `tests.rs`). Bez nowych zależności: SHA-256 klucza zgody i parser podzbioru TOML (dla `~/.codex/config.toml`) są w module.

Web (wszystko w `ade/web/src/`): strona `tool-settings-page.tsx`, sekcje `tool-settings-skills.tsx` i `tool-settings-extras.tsx` (pluginy, hooki, serwery językowe, Code mode), okno serwera `tool-settings-mcp-dialog.tsx`, układ `tool-settings-layout.tsx`, IPC `tool-settings-ipc.ts`, model `tool-settings-model.ts` z testem `tool-settings-model.test.ts`, style `tool-settings.css` (importuje je strona). E2E: `ade/web/e2e/tool-settings.e2e.ts`.

### Rejestracja

1. `mod tool_settings;` w `ade/tauri/src/main.rs`.
2. Do `commands::all!` dopisz 15 komend z tabeli niżej (`tool_settings::tool_settings_view`, …).
3. Uprawnienia w `ade/tauri/capabilities/default.json`: `allow-<komenda z myślnikami>` dla każdej komendy, np. `allow-tool-settings-view`, `allow-tool-settings-mcp-save`, … `allow-tool-settings-set-trust`.
4. W generatorze `bindings.ts` (`ade/tauri/src/ipc.rs`, test `bindings`): `.register::<crate::tool_settings::X>()` dla `ToolSettingsView`, `McpSaveInput`, `SkillChange`, `PluginValue`, `PluginAction`, `ToolHookInput`, `LspInput`, `McpScope`. Resztę typów specta dociąga przez zależności. Potem `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings` i ten sam test bez zmiennej.
5. Stan Tauri: komendy nie używają `State`; czytają katalog domowy procesu (`std::env::home_dir`), ten sam, którego używa `agent`.

Typy z polami `Option` (także pośrednio) mają w `bindings.ts` warianty `X_Serialize`/`X_Deserialize`. `tool-settings-ipc.ts` importuje `X_Serialize` pod krótką nazwą (`ToolSettingsView_Serialize as ToolSettingsView` itd.), tak jak inne strony. Wszystko kompiluje się dopiero po kroku 4.

Sprawdzone w scratchu `/tmp/ade-t3-6517.S7fUck/tools-settings` z dokładnie tą rejestracją (kroki 1–4), patrz „Dowody”.

### Komendy Tauri

Wszystkie są `async` i pracują w `spawn_blocking`. Błąd to tekst dla użytkownika: co się stało, co zostało zachowane i co zrobić. Żadna nie wysyła do strony wartości sekretu (patrz „Prywatność”). Argumenty z JS idą w camelCase, jak zawsze w Tauri: `beforeTool`, `onStart`.

| Komenda | Argumenty (JS) | Wynik |
|---|---|---|
| `tool_settings_view` | `project: string \| null` | `ToolSettingsView` |
| `tool_settings_mcp_save` | `input: McpSaveInput` | `null` |
| `tool_settings_mcp_remove` | `project: string \| null, scope: McpScope, name: string` | `null` |
| `tool_settings_mcp_set_enabled` | `project: string \| null, name: string, enabled: boolean, here: boolean` | `null` |
| `tool_settings_mcp_approve` | `project: string, name: string, key: string` | `null` |
| `tool_settings_mcp_sign_out` | `project: string \| null, name: string` | `null` |
| `tool_settings_skills_change` | `project: string \| null, change: SkillChange` | `null` |
| `tool_settings_plugin_set_enabled` | `name: string, enabled: boolean` | `null` |
| `tool_settings_plugin_setting` | `name: string, key: string, value: PluginValue` | `null` |
| `tool_settings_plugin_run` | `action: PluginAction, target: string` | `string` (wyjście CLI) |
| `tool_settings_hooks_save` | `beforeTool: ToolHookInput[], onStart: string[]` | `null` |
| `tool_settings_edit_hooks_save` | `project: string, text: string` | `null` |
| `tool_settings_lsp_save` | `language: string, server: LspInput \| null` | `null` |
| `tool_settings_set_code_mode` | `on: boolean` | `null` |
| `tool_settings_set_trust` | `project: string, trusted: boolean` | `null` |

`project` musi być bezwzględną ścieżką istniejącego katalogu, inaczej komenda zwraca błąd.

Semantyka:

- `here: true` w `mcp_set_enabled` wyłącza serwer tylko w projekcie, wpisem `{"enabled": false}` w `<projekt>/.agents/mcp.json`. Włączenie usuwa ten klucz z `.mcp.json` i `.agents/mcp.json` (pusty wpis znika), nie dopisuje `true`, więc nie zmienia klucza zgody. `here: false` zmienia `disabled_mcp` w `~/.agents/settings.json`, jak spacja w `/mcp` (włączenie usuwa też `"enabled": false` z pliku globalnego).
- `mcp_approve` liczy klucz zgody od nowa z plików (`sha256:` z `"<cwd> <nazwa> <wpis>"`, wpis w kolejności CLI: `command`, `args`, `url`, `cwd`, potem reszta posortowana) i dopisuje go do `approved_mcp` tylko wtedy, gdy zgadza się z `key`, który użytkownik widział. Zmiana pliku między odczytem a kliknięciem daje błąd i nic nie zapisuje.
- `mcp_save` z zakresem projektu od razu zatwierdza zapisany wpis, bo wpisał go użytkownik. Wpis z repozytorium, którego nie zapisano w oknie, dalej czeka na zgodę.
- `mcp_remove` usuwa wpis z pliku `scope`; nazwę z `disabled_mcp` usuwa dopiero wtedy, gdy nie ma jej już w żadnym pliku.
- `mcp_sign_out` usuwa z `~/.agents/mcp-auth.json` (pod `mcp-auth.json.lock`) tylko login dla rozwiniętego URL-a tego serwera. Nic nie idzie do sieci.
- `plugin_run` uruchamia prawdziwe `agent plugin install|update|remove <cel>` z `PATH` aplikacji (limit 120 s; lista wbudowanych 15 s). `install` przyjmuje nazwę wbudowanego pluginu albo bezwzględną ścieżkę folderu z `plugin.json`. `update` może pobrać pliki jak CLI.
- `set_trust` zapisuje korzeń zaufania CLI (git root, a dla worktree jego główny checkout) w `trusted_projects`, jak `/trust`.

### Wejścia

- `McpScope`: `"global"` (`~/.agents/mcp.json`), `"project"` (`<projekt>/.mcp.json`), `"project_agents"` (`<projekt>/.agents/mcp.json`).
- `McpSaveInput`: `{ project, scope, original: { scope, name } | null, name, transport: "stdio" | "http", command, args: McpArgInput[], cwd, env: PairInput[], url: string | null, headers: PairInput[], enabled }`.
  - `McpArgInput = { kind: "keep", index } | { kind: "set", value }`: `keep` przepisuje ukryty argument `index` wpisu `original` bez przesyłania go przez stronę.
  - `PairInput = { name, value: string | null }`: `null` zachowuje zapisaną wartość; brak zapisanej wartości to błąd.
  - `url: null` zachowuje zapisany (ukryty) URL.
  - Klucze nieznane formularzowi (`oauth`, `timeout`, `type`, …) przechodzą bez zmian. Zmiana nazwy lub pliku przenosi wpis i nazwę w `disabled_mcp`. Nazwa: 1–48 znaków `[A-Za-z0-9_-]`, bez `__`.
- `SkillChange` (`kind`): `toggle_skill {name}`, `toggle_repo {source}`, `create_profile {name}`, `rename_profile {from, to}`, `delete_profile {name}`, `toggle_profile {name}`, `toggle_profile_skill {profile, skill}`, `toggle_profile_repo {profile, source}`, `conflict_priority {value: "project" | "global"}`. Reguły jak w `cli/src/settings.rs`; nazwa profilu do 40 znaków `[A-Za-z0-9_-]`.
- `PluginValue`: `{ kind: "bool", value } | { kind: "string", value }`. Typ musi zgadzać się z `default` z manifestu (CLI zignorowałby inną wartość).
- `PluginAction`: `"install" | "update" | "remove"`.
- `ToolHookInput`: `{ match, command }`. Walidacja CLI: `Tool` albo `Tool(pattern)`, wzorzec tylko dla `SUBJECT_TOOLS`, niepuste polecenie; puste polecenie `on_start` jest odrzucane.
- `LspInput`: `{ command, extensions, roots }`; `null` przywraca wartości wbudowane (albo usuwa własny język), pusty `command` wyłącza język, przy niepustym wymagane jest co najmniej jedno rozszerzenie.

### Wynik `ToolSettingsView`

- `agents_dir`, `settings_error` (zepsuty `settings.json`: strona to pokazuje, zapisy są odrzucane), `project: { path, trust_root, trusted, untrusted_files } | null`.
- `mcp: { servers, found, files, errors }`.
  - `McpServerRow`: `name`, `transport` (`stdio`/`http`/`unsupported`), `target` (zamaskowany), `scope` (plik decydujący o uruchomieniu, ten, który edytuje formularz), `origins` (wszystkie pliki z tym serwerem), `file_enabled`, `disabled`, `project_off`, `approval: { key, entry, approved } | null` (tylko dla wpisów z plików projektu), `signed_in`, `error`, `spec: McpSpecView`, `missing_env`.
  - `McpSpecView`: `{ transport, command, args: {value, hidden}[], cwd, env: {name, value, hidden}[], url, url_hidden, headers, enabled, extra_keys }`.
  - `FoundServer`: serwery z Claude Code (`$CLAUDE_CONFIG_DIR` lub `~/.claude.json`, z projektami), Codex (`$CODEX_HOME/config.toml`), Cursor (`~/.cursor/mcp.json`), Kiro (`~/.kiro/settings/mcp.json`), Antigravity (`~/.gemini/antigravity/mcp_config.json`) i fx (`$FX_HOME/mcp.json`). Pola: `agents`, `files`, `name`, `project`, `transport`, `target`, `unsupported` (np. SSE, WebSocket), `disabled`, `added`, `values_to_enter`, `dropped`, `draft`. Duplikaty (ta sama nazwa, cel, wpis i projekt) są łączone. `${env:X}` jest zamieniane na `${X}`.
- `skills: { skills: SkillRow[], profiles: ProfileRow[], repos, conflict_priority, context_source, project_loaded }`. `SkillRow`: `name`, `description`, `path`, `global`, `source`, `model_invocable`, `shadows`, `disabled`, `enabled` (z uwzględnieniem profili), `profiles`, `argument_hint`.
- `plugins: { plugins: PluginRow[], cli, cli_error, dir }`. `PluginRow`: `name`, `version`, `description`, `author`, `installed`, `enabled`, `bundled`, `source` (z `.installed-from`), `settings: { key, description, kind, value: {kind: bool|string|hidden}, set }[]`, `commands`, `tools`, `providers`, `error`.
- `hooks: { before_tool: {match, command, error}[], on_start, edit_hooks: EditHooksFile[], pattern_tools }`. `EditHooksFile`: `path`, `exists`, `text`, `rules`, `error`, `runs`; pierwszy plik to `<projekt>/.agents/edit-hooks.json` (zapisywany przez stronę), kolejne to istniejące pliki folderów wyżej, do korzenia gita.
- `lsp: LspRow[]` (`language`, `command`, `extensions`, `roots`, `builtin`, `customized`, `off`, `found`).
- `code_mode: boolean`.

### Powierzchnia UI dla okablowania

- `ToolSettingsPage` z `ade/web/src/tool-settings-page.tsx`, właściwości `{ close: () => void; project?: string }`. `project` to bezwzględna ścieżka katalogu projektu czatu albo `undefined`.
- Renderuje `<section role="region" aria-label="Tools">` (fokusowalną, `flex-1`, z własnym przewijaniem) z nagłówkiem „Tools” i zakresem („This device” albo „This device and <folder>”), przyciskami Refresh i Done (`close`). Escape zamyka stronę, chyba że otwarte jest okno dialogowe.
- Sekcje w kolejności T3: **This project** (zaufanie, tylko z projektem), **MCP servers**, **This project's servers** (tylko z projektem), **Found in your agents**, **Skills**, **Skill profiles**, potem tylko-Agent: **Plugins**, **Hooks**, **Language servers**, **Code mode**. Każda sekcja ma `id` (`tools-mcp`, `tools-found`, `tools-skills`, `tools-skill-profiles`, `tools-plugins`, `tools-hooks`, `tools-lsp`, `tools-code-mode`, `tools-trust`, `tools-mcp-project`) do przewijania z linku.
- TanStack Query: klucz `["tool-settings", project ?? null]`. Po każdej zmianie strona unieważnia `["tool-settings"]` i `["settings"]`. Eksport `TOOL_SETTINGS_KEY = "tool-settings"`.
- Komponenty `@rokartur/ui`: `alert`, `badge`, `button`, `checkbox`, `dialog`, `input`, `segmented-control`, `select`, `skeleton`, `switch`, `textarea`. Ikony przez `./icon`: `plus`, `refresh-cw`, `close`.

## Prywatność

- Do strony nie trafia wartość nagłówka, zmiennej środowiskowej ani argumentu serwera MCP, chyba że wartość nagłówka to same odwołania (`${NAME}`, `${env:NAME}`, z opcjonalnym `Bearer`/`Basic`/`Token`, reguła T3), a zmienna lub argument nie wyglądają na sekret (nazwa z `token`, `secret`, `password`, `key`, `auth`, `credential`, `cookie`, `session`, `signature`, `pat`…; wartość ≥20 znaków z cyframi i literami bez spacji; wartość po fladze o takiej nazwie lub `--flaga=wartość`). Ukryte wartości mają `hidden: true` i pusty tekst. Parametry zapytania URL są maskowane (`••••`), wtedy `url_hidden: true`. `oauth.clientSecret` w `entry` zgody jest zamaskowany.
- Tokeny OAuth z `mcp-auth.json` nie opuszczają Rusta; strona widzi tylko `signed_in`.
- `plugin_settings`: tylko klucze z manifestu. Wartość tekstowa o kluczu wyglądającym na sekret jest `hidden`; pole hasła na stronie zapisuje nową wartość, nie pokazuje starej. Niezadeklarowane klucze zostają w pliku.
- Formularz nigdy nie wysyła wartości, której nie wpisał użytkownik: zachowanie zapisanej idzie jako `null`/`keep`.
- Polecenia hooków i `edit-hooks.json` nie są sekretami w modelu CLI i są pokazywane w całości.

## Zapisy

- `~/.agents/settings.json` i `~/.agents/mcp.json`: odczyt i zapis pod blokadą `File::lock` na `<plik>.json.lock` (ta sama co CLI), zmiana tylko swoich kluczy, nieznane pola zostają. Zapis przez plik tymczasowy `json.<pid>.tmp`, prawa 0600, rename.
- Pliki projektu (`.mcp.json`, `.agents/mcp.json`, `.agents/edit-hooks.json`) są zapisywane bez pliku blokady (żeby nie zostawiać go w repo) i zachowują dotychczasowe prawa.
- Symlink (np. do repo dotfiles) zostaje symlinkiem: zapis idzie do celu.
- Zepsuty JSON nie jest nadpisywany: błąd podaje ścieżkę i mówi, że plik został bez zmian.
- Klucze zapisanego JSON-a są posortowane, bo `serde_json` w ade-tauri nie ma `preserve_order`. Tak samo zapisuje je CLI, więc diff po zapisie z CLI i ze strony jest taki sam.

## Oczekiwane zachowanie i przypadki brzegowe

Oczekiwania zapisano przed implementacją. Klucz zgody najpierw nie przechodził z placeholderem zamiast wartości z CLI; po nagraniu wartości przeszedł.

| Przypadek | Test |
|---|---|
| Plik projektu nadpisuje serwer globalny jak w CLI; `disabled`/`project_off`/`origins` | `tool_settings::tests::project_files_override_global_servers_like_the_cli` |
| Klucz zgody bajt w bajt jak w CLI (wartości nagrane z `agent`, patrz „Dowody”) | `approval_key_is_the_clis` |
| Żaden sekret nie trafia do widoku (nagłówki, env, argumenty, URL, `oauth`) | `the_page_never_receives_a_secret`; e2e „the page gets every server and skill, and no secret” |
| Edycja zachowuje ukryte wartości i nieznane klucze, zmiana nazwy przenosi `disabled_mcp` | `saving_keeps_hidden_values_and_unknown_keys`; e2e „edits keep hidden values…” |
| Serwer projektu zapisany w oknie jest zatwierdzony, z repo nie; zmieniony wpis traci zgodę | `a_project_server_saved_here_is_approved_and_one_from_the_repo_is_not` |
| Wyłączenie w jednym projekcie i z powrotem, bez zmiany klucza zgody | `switching_off_for_one_project_and_back` |
| Wylogowanie usuwa tylko login tego serwera | `sign_out_removes_only_that_login` |
| Zepsuty `settings.json` nie jest nadpisywany | `a_broken_settings_file_is_never_written_over`; e2e „a refused change writes nothing” |
| Zapis zachowuje inne klucze, bierze blokadę CLI, prawa 0600 | `settings_writes_keep_other_keys_take_the_clis_lock_and_stay_private` |
| Serwery znalezione u innych agentów: odwołania przechodzą, wpisane wartości trzeba podać | `found_servers_carry_references_and_ask_for_written_values` |
| Znalezione: `added`, deduplikacja | `found_servers_are_marked_added_and_deduplicated` |
| Skille: kolejność wygrywania, `shadows`, profile i repo według reguł CLI | `skills_load_like_the_cli_and_profiles_follow_its_rules` |
| Zaufanie worktree to jego główny checkout | `trust_of_a_worktree_is_its_main_checkout` |
| Pluginy: zainstalowane i wbudowane, ukryte sekretne ustawienia | `plugins_list_installed_and_bundled_and_hide_secret_settings` |
| Hooki i LSP: walidacja CLI | `hooks_and_language_servers_follow_the_clis_checks` |
| Prawdziwe CLI czyta to, co zapisała strona (`agent plugin install usagefleet`, wyłączenie, `agent plugin list` → disabled, ustawienie) | `the_real_cli_reads_what_the_page_writes` (z `AGENT_CLI`) |
| SHA-256 na wektorach znanych (``, `abc`, dwa bloki, 1000×`a`, sprawdzone `shasum`) | `tool_settings::sha256::tests` |
| Formularz: `keep`/`null` zamiast sekretu, ukryty URL, znaleziony serwer bez ukrytych wartości, walidacja jak Rust, stan wiersza | `ade/web/src/tool-settings-model.test.ts` (11 testów) |

## Dowody

Wszystko uruchomione na Studio w `/tmp/ade-t3-6517.S7fUck/tools-settings` (kopia `cp -cR` mirrora z rejestracją z kroków 1–4), `CARGO_BUILD_JOBS=2 RUSTUP_TOOLCHAIN=1.100.1`; testy używają katalogów tymczasowych, nie HOME.

- Digest zgody nagrany z CLI: tymczasowy moduł w scratchowym `cli/src/mcp/config.rs` wypisał dla `web` `sha256:6c18eb5a6966dde98dabf0d774da838046de56a2105af6864979b7270182714e` i dla `local` `sha256:522ea446e72504483813382dd7ef7be6cf2d78f831ca5d1143678d04755a2eb5`. Test sprawdza obie wartości.
- `AGENT_CLI=…/cli/target/debug/agent cargo test -p ade-tauri --locked tool_settings`: 17 passed, 0 failed, łącznie z testem prawdziwego CLI.
- `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings`, potem bez zmiennej: passed.
- `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings`: czysto. `rustfmt --edition 2024` na plikach modułu: bez zmian po formatowaniu.
- `bun run tauri build --bundles app` w scratchu (release, bez ostrzeżeń Rust), potem `ADE_APP=…/Agent.app/Contents/MacOS/ade-tauri ADE_E2E_PORT=29733 bun run e2e e2e/tool-settings.e2e.ts --workers=1`: 3 passed (13,2 s). BetterDisplay na Studio nie odpowiadał, więc testy szły bez `test-studio.sh`, na izolowanych HOME z `app.ts`.
- Web: `oxlint` i `oxfmt --check` na `src/tool-settings*`: czysto. `tsc --noEmit`: zero błędów w plikach `tool-settings*`; pozostałe błędy w scratchu pochodzą z `environment-*` innego zadania (brak `environment-bindings`). `vitest run src/tool-settings-model.test.ts`: 11 passed.

## Luki

- **Logowanie OAuth w oknie**: CLI nie ma nieinteraktywnej komendy logowania (tylko `/mcp` → `l` w TUI), więc strona pokazuje stan `signed_in` i pozwala się wylogować, a do zalogowania kieruje do CLI.
- **Sprawdzanie serwera na żywo** („Check again” z T3): niezaimplementowane, bo wymagałoby uruchamiania serwerów MCP z ustawień. Stan pochodzi z plików.
- **T3-102 (sekrety z menedżera haseł, `op://`)**: zablokowane, bo CLI nie rozwija takich odwołań. Strona przyjmuje tylko `${NAME}`.
- **MCP gateway z Labs T3 i własny klient OAuth (`clientId`/`clientSecret`)**: CLI ich nie obsługuje. Klucz `oauth` jest zachowywany przy edycji, ale nie edytowany.
- **Ukrywanie skilli w jednym projekcie**: `disabled_skills` i profile to klucze tylko globalne w CLI, więc strona tego nie oferuje i mówi o tym w opisie sekcji.
- **Zmienne środowiskowe** w `missing_env` i `${NAME}` w zgodzie są brane ze środowiska aplikacji, które może różnić się od terminala.
- **Klucz zgody zależy od ścieżki projektu** (jak w CLI): przeniesienie repo wymaga ponownej zgody.
- **UI nie było wyrenderowane w aplikacji**: e2e sprawdza komendy przez IPC zbudowanej aplikacji, a strona przeszła typecheck, lint i testy modelu. Test UI (nagłówki sekcji, brak sekretu w DOM, przełączniki Code mode i `disabled_mcp`, edycja bez sekretu, axe, Escape) leży tylko w scratchu jako `e2e/tool-settings-ui-scratch.e2e.ts`, razem z tymczasowym hookiem `#tools-scratch` w scratchowym `workspace.tsx`. Nie został uruchomiony, bo orkiestrator wstrzymał zadania na Studio. Po zamontowaniu strony wystarczy w nim zamienić `show(page, "tools-scratch")` na właściwe otwarcie.
