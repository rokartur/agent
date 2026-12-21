# Okno natywne: menu, zoom, wklejanie, własny frontend, polecenie CLI, otwieranie z CLI i linki

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, źródła w `/tmp/ade-t3-6517.S7fUck/t3` (bez Connect).
- **Wiersze:** WIN-01..08, WIN-12..22, CHAT-83..85.
- **Pliki (wszystkie nowe):** `ade/tauri/src/desktop.rs`, `ade/tauri/src/desktop/*`, `ade/web/src/desktop-*`, `ade/web/e2e/desktop*`, ten dokument.
- **Stan:** część 1 (kontrakt integracji) jest wiążąca dla nazw. Wyniki testów i dowody per wiersz są w części 3; do czasu ich wpisania żaden wiersz nie jest udowodniony.

## 1. Kontrakt integracji (do włączenia przez właściciela `main.rs`, `commands.rs`, `workspace.tsx`, `keys.ts`)

### 1.1 Model bezpieczeństwa własnego frontendu (różnica wobec T3 Code, celowa)

T3 Code ładuje własny frontend w głównym oknie i daje mu pełny most (`desktopBridge`). Agent tego nie robi: `SECURITY.md` zalicza do błędów stronę, która każe agentowi działać poza trybem uprawnień, a `capabilities/default.json` dopuszcza tylko lokalne okna `main` i `pop-*`.

- Własny frontend działa w ramce `<iframe sandbox>` wewnątrz wbudowanej powłoki, pod adresem `http://127.0.0.1:<port>/` (dozwolonym już przez `frame-src http://127.0.0.1:*`). Nigdy przez schemat URI Tauri (Tauri uznaje każdy własny schemat za lokalny i daje mu IPC) i nigdy przez `remote` w capability.
- Ramka nie ma `allow-top-navigation` ani `allow-popups`, więc nie zastąpi powłoki ani nie otworzy okna.
- Katalog `dist` serwuje własny serwer statyczny na pętli zwrotnej (sprawdza nagłówek `Host`, tylko `GET`/`HEAD`, bez wyjścia poza katalog). Serwer deweloperski (pętla zwrotna, LAN, tailnet) jest widoczny przez przekaźnik TCP na pętli zwrotnej, więc CSP powłoki się nie zmienia.
- Skutek dla użytkownika, opisany w oknie zaufania: własny frontend **nie może** czytać sesji, plików ani ustawień i nie może uruchamiać poleceń. Tekst T3 „can access your connected environments and run commands with your permissions” nie jest w Agencie prawdą i nie został skopiowany.
- Tożsamość serwera deweloperskiego: wyzwanie i podpis jak w T3 (`/@t3code/desktop-frontend`), ale Ed25519 zamiast ML-DSA-44 (`ring` nie ma ML-DSA). Ścieżka `/@agent/desktop-frontend`, nagłówki `x-agent-desktop-frontend`, `x-agent-frontend-key`, `x-agent-frontend-proof`. Odcisk jak w T3: pierwsze 24 znaki SHA-256 klucza, grupy po 4.
- Nic w `tauri.conf.json` ani w `capabilities/default.json` nie rozszerza uprawnień; test `permissions.rs` zostaje bez zmian poza nowymi nazwami poleceń.

### 1.2 Rust: `main.rs`

```rust
mod desktop;

// w main(), przed Builderem (root, instance jak dziś):
let desktop = desktop::Desktop::new(desktop::Env::detect(&root), &instance.args, &instance.cwd);

tauri::Builder::default()
    .runtime(cef)
    .enable_macos_default_menu(false)                 // menu buduje desktop::start
    .on_menu_event(desktop::menu_event)
    .manage(desktop)
    // linki agent:// przejmuje desktop; Inbox dostaje tylko katalogi
    .manage(os::Inbox::new(desktop::projects(&instance.args, &instance.cwd)))
    ...
    .setup(move |app| {
        ...
        if bench.is_none() {
            desktop::start(&handle)?;                 // menu, gniazdo app-control, zapisany własny frontend
            ade_core::instance::listen(&socket, move |launch| desktop::deliver(&handle, &launch.args, &launch.cwd))?;
        }
        Ok(())
    })

// pętla zdarzeń:
tauri::RunEvent::Opened { urls } =>
    desktop::deliver(app, &urls.iter().map(ToString::to_string).collect::<Vec<_>>(), Path::new("/")),
tauri::RunEvent::Exit => { desktop::stop(app); ade_core::store::settle() }
```

- `desktop::deliver` zastępuje oba wywołania `os::deliver(.., os::from_args(..))`: linki `agent://` trafiają w kolejności do bufora (`desktop_take_links`, zdarzenie `desktop-links`), katalogi i adresy `file://` do `os::deliver` (które jak dziś wysuwa okno i emituje `opened`).
- `os::from_args` i `Opened::Draft` przestają być używane przez nowy kod (link `agent://new` obsługuje strona); można je usunąć razem z testem albo zostawić.
- DevTools w wydaniu: dziś `open_devtools` istnieje tylko w buildzie debug. Żeby `Toggle Developer Tools` działało w paczce jak w T3, dodaj `devtools` do cech `tauri` w `ade/tauri/Cargo.toml` i zamień w `desktop/menu.rs` oba `cfg(debug_assertions)` oznaczone `// devtools` na `cfg(any(debug_assertions, feature = "devtools"))` z cechą `devtools = ["tauri/devtools"]`. Bez tego pozycja menu jest w paczce wyłączona, z opisem.

### 1.3 Rust: `commands.rs` i `capabilities/default.json`

Do `commands::all!` (i odpowiednio `allow-<nazwa-z-myślnikami>` w capability):

```
desktop::desktop_state,
desktop::desktop_menu_action,
desktop::desktop_menu_popup,
desktop::desktop_take_links,
desktop::desktop_take_control,
desktop::desktop_control_reply,
desktop::desktop_paste_text,
desktop::desktop_frontend_state,
desktop::desktop_frontend_check,
desktop::desktop_frontend_use,
desktop::desktop_frontend_restore,
desktop::desktop_frontend_retry,
desktop::desktop_cli_state,
desktop::desktop_cli_install,
desktop::desktop_cli_uninstall,
desktop::desktop_cli_add_to_path,
```

Zdarzenia do okna `main`: `desktop-menu` (`{ action }`), `desktop-links`, `desktop-control`, `desktop-frontend` (`FrontendState`). Typy TypeScript generuje test `desktop_bindings_match_the_rust_types` do `ade/web/src/desktop-bindings.ts` (`UPDATE_BINDINGS=1 cargo test -p ade-tauri`), jak `update-bindings.ts`.

### 1.4 Web: `keys.ts` (jeden rejestr, bez drugiego systemu skrótów)

Dodaj do `COMMANDS` (tytuły i klawisze jak w menu T3; `secondary` = cmd/ctrl):

```ts
{ id: "desktop::Reload", title: "Reload", key: "secondary-r" },
{ id: "desktop::ForceReload", title: "Force reload", key: "secondary-shift-r" },
{ id: "desktop::ToggleDevTools", title: "Toggle developer tools", key: mac ? "alt-cmd-i" : "ctrl-shift-i" },
{ id: "desktop::ZoomReset", title: "Actual size", key: "secondary-0", alternates: ["secondary-numpad0"], repeats: true },
{ id: "desktop::ZoomIn", title: "Zoom in", key: "secondary-=", alternates: ["secondary-shift-=", "secondary-+", "secondary-numpadadd"], repeats: true },
{ id: "desktop::ZoomOut", title: "Zoom out", key: "secondary--", alternates: ["secondary-numpadsubtract"], repeats: true },
{ id: "desktop::ToggleFullScreen", title: "Toggle full screen", key: mac ? "ctrl-cmd-f" : "f11" },
{ id: "desktop::PasteAsText", title: "Paste as text", key: "secondary-shift-v" },
{ id: "desktop::CustomFrontend", title: "Custom frontend: Configure…", key: null },
{ id: "desktop::RestoreFrontend", title: "Custom frontend: Restore bundled frontend", key: null },
{ id: "desktop::CopyPromptLink", title: "Copy prompt link", key: null },
{ id: "desktop::CopyPromptLinkWithContext", title: "Copy prompt link with context", key: null },
{ id: "desktop::CopyReference", title: "Copy thread reference", key: "secondary-shift-c", context: "!Terminal" },
```

i do `NAMED` w `keys.ts` nazwy klawiatury numerycznej, żeby `codeOf` znał `numpad0`, `numpadadd`, `numpadsubtract`: `"Numpad0", "NumpadAdd", "NumpadSubtract"`.

Powód rejestracji w stronie zamiast samych akceleratorów menu: `muda` nie ma pozycji `visible: false`, a w runtime CEF strona dostaje klawisz przed menu, więc ukryte akceleratory T3 (`CmdOrCtrl+Plus`, `CmdOrCtrl+Shift+=`, `num0`/`numadd`/`numsub`) są klawiszami alternatywnymi komend, nie dublowanymi pozycjami menu. Pozycje menu pokazują te same akceleratory i działają także wtedy, gdy strona nie odpowiada.

### 1.5 Web: `workspace.tsx`, `composer.tsx`, ustawienia

```tsx
import { Desktop, runDesktopCommand } from "./desktop-shell";
import { LinkedPromptInbox } from "./desktop-linked-prompt";
import { CliCommandRow } from "./desktop-cli-row";

// w run(id), na początku:
if (runDesktopCommand(id, { session: chat })) return;

// raz, w drzewie okna głównego (nie w pop-out):
<Desktop
  run={run}                                   // (id: CommandId) => void
  sessions={list.data ?? []}
  current={chat}
  openProject={openProject}                   // (dir: string) => Promise<void>
  openSession={setCurrent}                    // (id: string) => void
  newSession={(project) => newSession(project, true)}   // Promise<void>, nowa sesja staje się bieżącą
  flushDrafts={flushDrafts}
  checkForUpdates={() => settings("Updates")}
/>

// w composer.tsx, wewnątrz dostawcy PromptInput, obok <DraftBridge>:
<LinkedPromptInbox id={session.id} />

// Ustawienia → O aplikacji:
<CliCommandRow />
```

`Desktop` sam: czyta `desktop_state`, słucha `desktop-menu`, `desktop-links`, `opened`, `desktop-control`, `desktop-frontend`; wykrywa samotny `Alt` (Windows/Linux); zakłada blokadę wklejania środkowym przyciskiem, gdy system ją wyłącza; rysuje okno wyboru i zaufania własnego frontendu oraz ramkę z własnym frontendem. Strona dotąd nie wołała `take_opened`; `Desktop` robi to przy starcie i na każde `opened` (`Project` → `openProject`, `Session` → `openSession`).

### 1.6 Kontrakt dla `cli/`: `agent app [path]`

Odpowiednik `t3 app [path]`. Implementacja wzorcowa i testy: `ade/tauri/src/desktop/control.rs` (moduł `client`, tylko `std`, `serde_json`, SHA-256).

- **Adres:** `<tmp>/agent-app-<uid>/<h>.sock`, gdzie `<tmp>` to `std::env::temp_dir()`, `<uid>` to numer użytkownika, `<h>` to pierwsze 24 znaki szesnastkowe SHA-256 ze ścieżki magazynu aplikacji (`<home>/.agents/app`, bajty UTF-8). Gdy ścieżka gniazda ma ponad 103 bajty (macOS) albo 107 (Linux), `<tmp>` to `/tmp`. Windows: ta sama ścieżka przez AF_UNIX (`local_socket`).
- **Prywatność:** aplikacja tworzy katalog z prawami `0700` i gniazdo `0600`. Klient odmawia, gdy katalog nie należy do użytkownika albo `mode & 0o077 != 0`: `The desktop app socket directory is not private or owned by this user.`
- **SSH:** gdy ustawione `SSH_CONNECTION` albo `SSH_TTY`, klient nie łączy się wcale: ``` `agent app` only controls a desktop app on the same machine. It cannot run over SSH. ```
- **Żądanie** (jedna linia JSON, do 64 KiB): `{"version":1,"requestId":"<uuid>","type":"open-workspace","workspaceRoot":"<ścieżka bezwzględna>","platform":"macos"|"linux"|"windows"}` (`std::env::consts::OS`).
- **Odpowiedź** (jedna linia JSON): `{"version":1,"requestId":…,"ok":true,"projectId":"<katalog>","threadId":"<id sesji>"}` albo `{"version":1,"requestId":…,"ok":false,"code":…,"message":…}` z kodami T3: `invalid-request`, `renderer-unavailable`, `environment-unavailable`, `platform-mismatch`, `project-create-failed`, `thread-open-failed`, `request-timeout`, `internal-error`.
- **Limity:** aplikacja czeka na linię 5 s i na stronę 15 s; klient czeka łącznie 17 s, potem: `Could not reach the Agent desktop app. Open Agent, then try again.` Sukces: `Opened <path> in Agent.`, kod wyjścia 0; każdy błąd kod 1 i komunikat na stderr.
- **Ścieżka:** `path` domyślnie `.`; klient rozwiązuje ją do ścieżki bezwzględnej i sprawdza, że to katalog, zanim się połączy.

### 1.7 Kontrakt dla pakowania: polecenie `agent` z aplikacji (WIN-15)

Wiersz „CLI command” instaluje program startowy `~/.agents/app/bin/agent` (skrypt ze znacznikiem) i dowiązanie w `~/.local/bin` albo `~/bin`. Program startowy uruchamia CLI dołączone do aplikacji: plik `agent` obok pliku wykonywalnego aplikacji (`Contents/MacOS/agent` na macOS). Dzisiejsza paczka go nie zawiera, więc `Install` jest wtedy niedostępne z opisem, a wiersz pokazuje istniejącą instalację z `PATH` i pozwala dodać jej katalog do `PATH`. Dołączenie binarium to zmiana w `ade/scripts/package-tauri.sh` (poza moim zakresem).

## 2. Oczekiwany rezultat i przypadki brzegowe (zapisane przed zmianami)

Uzupełniane razem z implementacją, sekcja po sekcji.

## 3. Dowody

Uzupełniane po uruchomieniu testów na Studio w `/tmp/ade-t3-6517-desktop-S7fUck`.
