# Przeglądarka, lokalny podgląd, Page i MCP Apps

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (źródła w `/tmp/ade-t3-6517.S7fUck/t3`; wiersze T3-071, T3-119 (HTML), T3-132, T3-133, T3-134 i T3-135 w [t3-actions.md](t3-actions.md)). CLI: TOOL-19, EVT-09 i ENV-03 w [ade-t3-parity.md](../ade-t3-parity.md). Do tego ADR 0003 i 0008 oraz `SECURITY.md`.
- **Zakres tego wkładu:**
  - wbudowana przeglądarka: nawigacja, pasek adresu z wyszukiwarką, ostatnie strony, serwery lokalne, zoom, wyszukiwanie na stronie, DevTools, czyszczenie danych, motyw strony;
  - lokalny podgląd plików HTML;
  - wybór elementu DOM;
  - zrzut ekranu i rysowanie na nim, z przekazaniem do kompozytora;
  - karty `Page` z CLI;
  - host MCP Apps.
- **Bez T3 Connect** i bez wystawiania danych. Serwer podglądu słucha tylko na `127.0.0.1`, a każda trasa wymaga losowego 128-bitowego identyfikatora. Do sieci trafiają wyłącznie strony, które użytkownik sam otworzył.
- **Pliki tego wkładu (wyłącznie nowe):**
  - Rust: `ade/tauri/src/browser.rs` i `browser/{agent_page,cdp,history,pick,policy,scripts}.rs`; `ade/tauri/src/local_page.rs` i `local_page/{app_document,server}.rs`.
  - Web: `ade/web/src/browser-{address,capture,ipc,keys,servers,tab,views}.ts(x)`, `mcp-app.ts`, `mcp-app-{frame,host,link}.ts(x)`, `page-view.ts`, `page-view-card.tsx` oraz ich testy `*.test.ts(x)`.
  - E2E: `ade/web/e2e/{browser,local-page,mcp-app}.e2e.ts` i `ade/web/e2e/browser-helpers.ts`.
  - Ten dokument.
- **Podział pracy:** integracja z resztą aplikacji należy do wątku głównego (§1). Stan integracji w drzewie opisuje §1.9.
- **Weryfikacja:** od dyrektywy „buildy i testy tylko na Mac Studio” nic nie było budowane ani uruchamiane lokalnie; wyniki i polecenia do uruchomienia są w §4.

## 0. Ustalenia bezpieczeństwa (przed zmianą)

1. **Wcześniejszy podgląd lokalny (`HEAD:ade/tauri/src/local_page.rs`) dawał plikowi HTML pełne IPC.**
   - Tauri 3.0.0-alpha.7 uznaje każdy URL zarejestrowanego protokołu (`http://adefile.localhost/…`) za lokalny (`Webview::is_local_url`, gałąź „custom protocol registered by the user”).
   - `tauri-runtime-cef` 3.0.0-alpha.8 wstrzykuje skrypty inicjalizacyjne z `__TAURI_INVOKE_KEY__` do HTML każdej odpowiedzi protokołu w ramce głównej (`inject_scripts_into_html_body`).
   - Dziecko `preview-main-…` leży w oknie `main`, które pasuje do `capabilities/default.json` (`windows: ["main","pop-*"]`, `local`).
   - Skrypt dowolnego pliku HTML otwartego w podglądzie mógł więc wywołać np. `term_open` i `term_write`.
   - **Nowy podgląd nie rejestruje protokołu.** Pliki serwuje serwer pętli zwrotnej `127.0.0.1:<port>`. To pochodzenie zdalne, które ACL odrzuca.
2. **CEF w stylu Alloy bez własnej obsługi przyznaje uprawnienia** (kamera, mikrofon, monity; `TauriCefPermissionHandler`, gałąź `NoOpinion`). Każda karta przeglądarki ma `on_permission_request(|_, _| PermissionResponse::Deny)`.
3. **Pochodzenie `devUrl`** (`http://localhost:5173`) jest lokalne w kompilacji deweloperskiej. Polityka nawigacji odrzuca w ramce głównej karty:
   - to pochodzenie;
   - każdy host `*.localhost` poza samym `localhost`;
   - schematy inne niż `http` i `https`.

   Nowe okno otwiera się w tej samej karcie, jeśli polityka na to pozwala; w przeciwnym razie jest odrzucane.
4. **Treść MCP App:**
   - `iframe sandbox="allow-scripts allow-forms"` bez `allow-same-origin`;
   - dokument z serwera pętli zwrotnej z nagłówkiem CSP `sandbox` i `default-src 'none'`;
   - `connect-src` tylko z zadeklarowanych domen publicznych. Odrzucane są `localhost`, `*.localhost`, adresy IP, `.local`, `.internal`, `.lan`, `.home.arpa`, `.ts.net` i `.intranet`;
   - `frame-ancestors` równe pochodzeniu okna.

   Most JSON-RPC wiąże się z dokumentem przez prywatny `MessageChannel` i dowód, który dokument dostaje z serwera. Działania w imieniu użytkownika wymagają jego udziału:
   - wiadomość wymaga potwierdzenia w oknie dialogowym;
   - link i pełny ekran wymagają kliknięcia w ramce.

   ADE nie jest klientem MCP (§5), więc nie ogłasza ani nie obsługuje `tools/call`, `resources/read`, `ui/update-model-context` i `ui/download-file`.

**Adresy narzędzia `Page`** (`http://<ip>:<port>/<token 32 hex>/<numer>`, `cli/src/tools/page.rs`): kto ma token, ten wczytuje strony sesji i na nie odpowiada. Przeglądarka nigdy nie zapisuje takiego adresu i nie powtarza tokenu (`browser/agent_page.rs`):
- nie ma go wśród ostatnich stron, także gdy użytkownik wpisał adres sam albo zapisała go wcześniejsza wersja;
- notatka wybranego elementu i jego pola mają token zastąpiony przez `…` (według adresu karty, nie tego, który podaje strona);
- `BrowserCapture.url` też ma token zastąpiony;
- kod tego wkładu nie loguje adresów.

Adres z tokenem widzi tylko pasek adresu (`BrowserState`, wyłącznie okno), jak w T3.

**Ustalenie w trakcie pracy:** dowiązanie symboliczne do ukrytego pliku w obsługiwanym folderze (`env.txt -> .env`) przechodziło filtr nazw, bo ten sprawdzał tylko żądaną ścieżkę. Serwer sprawdza teraz każdy składnik ścieżki po `canonicalize`, względem korzenia folderu (`local_page/server.rs`, `folder_file`). Pokrywa to test `nothing_outside_the_folder_or_hidden_in_it_is_served`.

## 1. Kontrakt integracji (dokładny stan kodu, 2026-12-20)

### 1.0 Toolchain i MSRV

- `ade/rust-toolchain.toml`: `channel = "1.100.1"`. `ade/Cargo.toml`: `edition = "2024"` dla workspace. Żaden manifest nie ustala `rust-version`.
- **Minimalna wersja Rusta dla kodu tego wkładu to 1.88.** Wymagają jej let chains (`if … && let …`) w edycji 2024 (`browser.rs`). Reszta to API standardowe starsze niż 1.88, np. `Option::is_some_and` i `RandomState`. Przypięty toolchain 1.100.1 spełnia ten warunek.
- Web: TypeScript z `ade/web/package.json` (`tsc --noEmit`), React 19, `@rokartur/ui` 6.0.1 i `@tanstack/react-query`. Żadna nowa paczka. Wszystkie użyte elementy biblioteki (`button`, `input`, `dialog`, `dropdown-menu`, `context-menu`, `empty-state`) mają już style w `index.css`.

### 1.1 Manifest `ade/tauri/Cargo.toml` (zrobione w drzewie)

```toml
tauri = { version = "=3.0.0-alpha.7", features = ["unstable"] }
tauri-runtime-cef = { version = "=3.0.0-alpha.8", features = ["unstable"] }
```

Pozostałe zależności już są w manifeście:
- `serde`, `serde_json`, `base64 = "0.23"`, `async-channel = "2"`, `specta = "=2.0.0-rc.29"` (z `derive`), `ade-core`;
- w testach `specta-serde`, `specta-typescript` i `specta-util` `=0.0.16` (`[dev-dependencies]`).

Nie potrzeba nowej zależności. MIME, dekodowanie procentów i serwer HTTP są w kodzie. Losowość pochodzi z `/dev/urandom`, a poza Uniksem z kluczy `RandomState`.

### 1.2 `ade/tauri/src/main.rs` (zrobione w drzewie)

```rust
mod browser;
mod local_page;
// Builder:
.manage(local_page::LocalPages::default())
.manage(browser::Browsers::default())
// app.run(|app, event| match event {
tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => browser::forget_window(app, &label),
```

- `forget_window` zamyka karty okna i sam wywołuje `LocalPages::close_window`.
- Obecne w drzewie drugie wywołanie `app.state::<local_page::LocalPages>().close_window(&label)` jest więc zbędne, choć nieszkodliwe (za drugim razem nie ma już czego usuwać).
- W drzewie stoi `browser::forget_window(app,&label);` bez spacji, co zgłosi `cargo fmt --check`.
- Komendy korzystają z `Browsers`, `LocalPages` i istniejącego już stanu `std::sync::Mutex<ade_core::store::Store>`, potrzebnego `browser_servers`, `browser_recent` i `browser_forget`.
- Nie rejestrować żadnego `register_*_uri_scheme_protocol` dla podglądu (§0.1).

### 1.3 Komendy (zarejestrowane w drzewie: `commands.rs` `all!`, `capabilities/default.json`)

Tauri przyjmuje argumenty w camelCase. Tu wszystkie nazwy parametrów to jedno słowo, więc są takie same jak w Ruście.

| Komenda | Argumenty | Wynik | Uprawnienie | Wrapper w `browser-ipc.ts` |
|---|---|---|---|---|
| `browser::browser_open` | `{ id: string; address: BrowserAddress; bounds: BrowserBounds; remember: boolean }` | `null` | `allow-browser-open` | `browserOpen(id, address, bounds, remember)` |
| `browser::browser_place` | `{ id: string; bounds: BrowserBounds \| null }` | `null` | `allow-browser-place` | `browserPlace(id, bounds)` |
| `browser::browser_action` | `{ id: string; action: BrowserAction }` | `null` | `allow-browser-action` | `browserAction(id, action)` |
| `browser::browser_find` | `{ id: string; query: string; forward: boolean; next: boolean }` | `FindResult` | `allow-browser-find` | `browserFind(id, query, forward, next)` |
| `browser::browser_pick` | `{ id: string; on: boolean }` | `null` (element przychodzi zdarzeniem `browser-pick`) | `allow-browser-pick` | `browserPick(id, on)` |
| `browser::browser_capture` | `{ id: string }` | `BrowserCapture` | `allow-browser-capture` | `browserCapture(id)` |
| `browser::browser_servers` | `{ id: string }` (id **sesji**) | `LocalServer[]` | `allow-browser-servers` | `browserServers(session)` |
| `browser::browser_recent` | `{}` | `RecentPage[]` | `allow-browser-recent` | `browserRecent()` |
| `browser::browser_forget` | `{ url: string \| null }` (`null` czyści wszystkie) | `null` | `allow-browser-forget` | `browserForget(url)` |
| `local_page::mcp_app_document` | `{ html: string; csp: McpAppCsp \| null }` | `McpAppDocument` | `allow-mcp-app-document` | `serveMcpApp(html, csp)` |
| `local_page::mcp_app_release` | `{ url: string }` | `null` | `allow-mcp-app-release` | `releaseMcpApp(url)` |

**Wywołujący:**
- Komendy kart i obie komendy MCP App przyjmują wywołanie tylko od strony okna (etykieta webview równa etykiecie okna). Inaczej zwracają błąd „Only the window's own page can ask for this.”. Strona w karcie i ramka MCP App nie mają IPC.
- `id` karty to UUID nadany przez komponent (36 znaków `[0-9a-fA-F-]`). Inny identyfikator daje błąd „This is not a browser tab.”. Etykieta dziecka to `preview-<okno>-<id>`.

**Położenie i nawigacja:**
- `BrowserBounds` podaje się w pikselach CSS strony okna. Liczby muszą być skończone, a szerokość i wysokość ≥ 1; inaczej błąd „The preview has no room to show the page.”.
- `browser_open` na otwartej karcie tylko nawiguje, a granice zostają; nowa karta powstaje z `bounds`.
- `browser_place(bounds)` ustawia granice i pokazuje widok. `browser_place(null)` go chowa (CEF `was_hidden`, więc strona widzi `visibilityState = "hidden"`).
- `remember: true` dopisuje stronę do ostatnich po zatwierdzeniu jej dokumentu. Dotyczy adresu wpisanego lub wybranego przez użytkownika; adres od agenta ma `false`. Adresu serwera `Page` Rust nie zapisuje nigdy (§0).
- `BrowserAddress { kind: "file", path }` przyjmuje ścieżkę bezwzględną albo `~/…`. Folder pokazuje swój `index.html`. Błędy:
  - plik ukryty: „Agent does not show hidden files.”;
  - folder bez `index.html`: „… has no index.html to show.”;
  - ścieżka względna: „Open a file by its full path, such as /Users/me/site/index.html.”.

**Komendy pomocnicze:**
- `browser_servers` listuje serwery nasłuchujące w folderze sesji, bez procesu aplikacji. Sesja na innym hoście daje `[]`, a nieznana sesja błąd „This session is closed.”.
- `mcp_app_document`:
  - HTML musi mieć ≤ 5 MB (limit T3); inaczej błąd.
  - Wynik ma postać `{ url: "http://127.0.0.1:<port>/<32 znaki hex>" }`.
  - Serwer odpowiada tylko na `GET`/`HEAD` z `Sec-Fetch-Dest: iframe` i właściwym `Host`.
  - Odpowiedź niesie nagłówek CSP złożony z polityki aplikacji, `sandbox allow-scripts allow-forms` i `frame-ancestors <pochodzenie okna>`.
- `mcp_app_release` usuwa tylko dokument tego okna.
- Każdy błąd to `string`: komunikat gotowy do pokazania użytkownikowi.

### 1.4 Zdarzenia (Rust → wyłącznie webview okna karty, `emit_to(EventTarget::webview(okno))`)

| Zdarzenie | Stała Rust / TS | Ładunek |
|---|---|---|
| `browser-state` | `browser::STATE_EVENT` / `STATE_EVENT` | `BrowserState` |
| `browser-pick` | `browser::PICK_EVENT` / `PICK_EVENT` | `BrowserPick` |
| `browser-key` | `browser::KEY_EVENT` / `KEY_EVENT` | `BrowserKeyEvent` |

Każdy ładunek ma pole `tab`. `onTabEvent(event, tab, handler)` z `browser-ipc.ts` słucha na webview okna i filtruje zdarzenia po karcie.

**Klawisze w `browser-key`** (`KEYS_SCRIPT` w izolowanym świecie `ade`; tylko zdarzenia `isTrusted`, poza kompozycją IME):

| Klawisz | `key` | Fokus wraca do okna? |
|---|---|---|
| `mod+f` | `find` | tak |
| `mod+l` | `address` | tak |
| `mod+shift+j` | `toggle` | tak |
| `mod+[` | `back` | tak |
| `mod+]` | `forward` | tak |
| `F6` | `focusNext` | tak |
| `shift+F6` | `focusPrevious` | tak |
| `mod+r` | `reload` | nie |
| `mod+shift+r` | `hardReload` | nie |
| `mod+=` / `mod++` | `zoomIn` | nie |
| `mod+-` | `zoomOut` | nie |
| `mod+0` | `zoomReset` | nie |

- `mod` to Cmd na macOS i Ctrl gdzie indziej.
- Dla klawiszy z „tak” Rust najpierw oddaje fokus webview okna.
- `find`, `zoomIn`, `zoomOut` i `zoomReset` najpierw trafiają do strony. Okno dostaje je tylko wtedy, gdy strona nie wywołała `preventDefault` (jak `PAGE_FIRST_FORWARDED_COMMANDS` w T3). Pozostałe nie trafiają do strony wcale.
- Powtarzanie przy przytrzymaniu dotyczy tylko zoomu.
- Escape nie trafia do zdarzenia. Zostaje stronie, a podczas wyboru elementu kończy wybór (`browser-pick` z `cancelled`).

### 1.5 Typy (Rust ↔ TypeScript)

Wszystkie typy Rust poniżej mają `#[derive(specta::Type)]` i są publiczne pod `crate::browser::…` lub `crate::local_page::…`. Moduły wewnętrzne są reeksportowane przez `pub use`. Wyjątkiem jest `PickedBox`: dochodzi tylko przechodnio, przez `PickedElement`, bo jego reeksport był w kompilacji release nieużywany i dawał ostrzeżenie. Wątek główny prosił o reeksport pod `cfg(test)`, ale żaden test go nie używa, więc i tam byłby nieużywany (`clippy --all-targets -D warnings`); reeksport usunąłem, a `bindings.ts` i tak ma `PickedBox`. Wątek główny zarejestrował te typy w `bindings.ts` (`ipc.rs`, `bindings_match_the_rust_types`). Ich odpowiedniki TS zostają pisane ręcznie w `browser-ipc.ts`, bo są ściślejsze (niżej). `browser-ipc.test.ts` porównuje je z `bindings.ts` przy `bun run typecheck`. Wyjątki: `McpAppCsp` jest w `mcp-app.ts`, a `Address` w `browser-address.ts`.

```ts
// browser::BrowserAddress (serde tag "kind", lowercase); w TS: Address z browser-address.ts
type BrowserAddress = { kind: "web"; url: string } | { kind: "file"; path: string };
// browser::BrowserBounds (browser/policy.rs): piksele CSS strony okna
type BrowserBounds = { x: number; y: number; width: number; height: number };
// browser::BrowserAppearance (lowercase)
type BrowserAppearance = "system" | "light" | "dark";
// browser::BrowserAction (tag "kind", camelCase); zoom przycinany do 0.25–5
type BrowserAction =
  | { kind: "back" } | { kind: "forward" } | { kind: "reload" } | { kind: "hardReload" } | { kind: "stop" }
  | { kind: "close" } | { kind: "focus" } | { kind: "zoom"; scale: number }
  | { kind: "appearance"; appearance: BrowserAppearance }
  | { kind: "clearCookies" } | { kind: "clearCache" } | { kind: "devTools" };
// browser::BrowserProblem (tag "kind", camelCase)
type BrowserProblem =
  | { kind: "unreachable"; url: string } | { kind: "crashed"; url: string }
  | { kind: "blocked"; url: string } | { kind: "download"; url: string };
// browser::BrowserState (camelCase); url = adres strony (dla pliku: adres serwera), shown = tekst paska adresu (file://…)
type BrowserState = {
  tab: string; url: string; shown: string; title: string; loading: boolean; canGoBack: boolean; canGoForward: boolean;
  zoom: number; appearance: BrowserAppearance; picking: boolean; problem: BrowserProblem | null;
};
// browser::PickedBox, browser::PickedElement (browser/pick.rs, camelCase, pola przycięte)
type PickedBox = { x: number; y: number; width: number; height: number };
type PickedElement = {
  url: string; title: string; tag: string; selector: string; text: string; html: string;
  attributes: Record<string, string>; styles: Record<string, string>; rect: PickedBox;
};
// browser::BrowserPick (untagged); note = Markdown dla agenta, name = element-<tag>-<ms>.md
// Rust ma `cancelled: bool` (zawsze true) i `element: Box<PickedElement>`; TS zawęża do `true`
type BrowserPick =
  | { tab: string; element: PickedElement; note: string; name: string }
  | { tab: string; cancelled: true }
  | { tab: string; error: string };
// browser::BrowserKey (camelCase) i browser::BrowserKeyEvent
type BrowserKey = "find" | "address" | "toggle" | "back" | "forward" | "focusNext" | "focusPrevious"
  | "reload" | "hardReload" | "zoomIn" | "zoomOut" | "zoomReset";
type BrowserKeyEvent = { tab: string; key: BrowserKey };
// browser::FindResult; active liczone od 1, 0 bez dopasowań
type FindResult = { matches: number; active: number };
// browser::BrowserCapture (camelCase); data = PNG w base64, name = browser-<ms>.png, url = adres z paska
type BrowserCapture = { name: string; data: string; width: number; height: number; url: string };
// browser::LocalServer
type LocalServer = { port: number; command: string };
// browser::RecentPage (camelCase); visited = ms od epoki (u64), 0 dla wpisu z wcześniejszej wersji
type RecentPage = { url: string; title: string; visited: number };
// local_page::McpAppCsp (camelCase, serde default); serwer filtruje domeny ponownie
type McpAppCsp = { connectDomains?: string[]; resourceDomains?: string[]; frameDomains?: string[]; baseUriDomains?: string[] };
// local_page::McpAppDocument
type McpAppDocument = { url: string };
```

**Rejestracja w `bindings.ts` (zrobione w drzewie).** `ipc.rs::bindings_match_the_rust_types` ma w łańcuchu `specta::Types::default()`:

```rust
.register::<crate::browser::BrowserAddress>()
.register::<crate::browser::BrowserBounds>()
.register::<crate::browser::BrowserAction>()
.register::<crate::browser::BrowserState>()
.register::<crate::browser::BrowserPick>()
.register::<crate::browser::BrowserKeyEvent>()
.register::<crate::browser::FindResult>()
.register::<crate::browser::BrowserCapture>()
.register::<crate::browser::LocalServer>()
.register::<crate::browser::RecentPage>()
.register::<crate::local_page::McpAppCsp>()
.register::<crate::local_page::McpAppDocument>()
```

Po zmianie typów: `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked`.

- Typy `BrowserAppearance`, `BrowserProblem`, `BrowserKey`, `PickedElement` i `PickedBox` dochodzą przechodnio.
- Nazwy mają przedrostek `Browser`, żeby nie zderzyły się z typami `Action`, `Pick`, `Found` i `Tab`, które już są w `bindings.ts`, ani z `ade_core::store::Appearance`.
- Test `browser::tests::the_ipc_types_export_to_typescript` sprawdza, że cały ten zbiór eksportuje się przez `specta_typescript` z `specta_serde::PhasesFormat`.
- Różnice w wygenerowanym TS (odczyt `bindings.ts`):
  - `f64` jako `number | null`, bo serde_json zapisuje NaN jako `null`: `BrowserBounds`, `BrowserState.zoom`, `PickedBox`, `scale` w `BrowserAction`. Web wysyła i czyta liczby skończone;
  - typy z `#[serde(default)]` mają dwie fazy, `…_Serialize` (Rust → web) i `…_Deserialize` (web → Rust): `BrowserState`, `BrowserPick`, `PickedElement`, `PickedBox`, `RecentPage`, `McpAppCsp`;
  - `cancelled: boolean` zamiast `true`;
  - `visited: number` dzięki `dangerous_bigints_as_number`.
- Dlatego `browser-ipc.ts` nie reeksportuje z `bindings.ts`. `browser-ipc.test.ts` (`expectTypeOf`) wymaga:
  - równości z `BrowserAddress` (= `Address`), `BrowserAppearance`, `BrowserProblem`, `BrowserKey`, `BrowserKeyEvent`, `FindResult`, `BrowserCapture`, `LocalServer`, `RecentPage_Serialize`, `McpAppDocument` i `McpAppCsp_Deserialize`;
  - tych samych kluczy co `BrowserState_Serialize`, `PickedElement_Serialize` i `PickedBox_Serialize`;
  - przypisywalności `BrowserBounds`, `BrowserAction`, `BrowserState` i `BrowserPick` do typów Rust.
- Sprawdzone na Studio: plik z celowym rozjazdem (`BrowserKey | "extra"`, dodatkowy klucz `BrowserState`), tylko w lustrze, dał dokładnie 2 błędy `tsc` (TS2344).

### 1.6 `ade/tauri/tauri.conf.json` (zrobione w drzewie)

`frame-src http://127.0.0.1:*` w `csp` i `devCsp`. Port jest losowy. Niczego innego nie poszerzać; `connect-src` aplikacji zostaje bez zmian.

### 1.7 Komponenty i miejsca integracji (zrobione w drzewie przez wątek główny, stan §1.9)

**Układ:**
- `ade/core/src/layout.rs`: przywrócić rodzaj karty `Tab::Browser` (`{ kind: "browser" }`) i wygenerować `bindings.ts`. Karta nie wraca po restarcie, jak w `HEAD` (`Tab::Browser => false` w `restored`).
- `ade/web/src/tab-content.tsx`: dla `tab.kind === "browser"` renderować `<BrowserTab session={session?.id} covered={!visible} request={browserRequest} />`.
  - Komponent pochodzi z `browser-tab.tsx`. Typy: `BrowserTabProps = { session?: string; covered: boolean; request?: BrowserRequest }` oraz `BrowserRequest = { url: string; remember?: boolean; consumed: () => void }`.
  - `remember` (dodane przez wątek główny) domyślnie jest `false`: dla kliknięcia w `Page` i zdarzenia z CLI. Jawnie `true` ma serwer wybrany w stopce. Adres wpisany w pasek i wybrany na stronie startowej zawsze ma `true`.
  - Gdy `covered` jest prawdą, natywny widok się chowa. Sam chowa się też pod każdym `[role=dialog|alertdialog|menu|listbox]`, podczas rysowania i przy błędzie zastępującym stronę.
  - Komponent nie ma własnego landmarku. Region „Browser” to panel doku: `dock.tsx` daje grupie `aria-label` z tytułem aktywnej karty.
  - Pierwsze e2e na nav7 znalazło dwa regiony „Browser”: panel i dawną `<section aria-label="Browser">` karty. Był to błąd strict mode w Playwright; axe zgłosiłby go jako `landmark-unique`. Sekcja karty jest teraz `div`, czego pilnuje `browser-tab.test.tsx`.

**Przestrzeń robocza (`ade/web/src/workspace.tsx`):**
- Przycisk „Open browser” (ikona `globe`) otwiera lub przełącza kartę Browser.
- Stopka: `<ServersStatus session={id} open={(url) => openBrowser(url)} />` z `browser-servers.tsx` (`{ session?: string; open: (url: string) => void }`).
- Adres trafia do karty przez `setBrowserRequest({ url, consumed })`. Karta rozpoznaje wpis przez `resolveAddress`, więc ścieżka pliku też działa.

**Skróty (decyzja wątku głównego: wariant a, jak T3):**
- `preview.toggle` w T3 to `mod+shift+j`. W ADE ma go teraz `ade::OpenBrowser` (`secondary-shift-j`, `keys.ts`), a `ade::SearchSessions` dostał `secondary-alt-f`.
- `ade::OpenBrowser` zamyka dok boczny, gdy przeglądarka jest w nim aktywną kartą. W każdym innym razie pokazuje kartę.
- Karta odtwarza `toggle`, `back` (`mod+[`), `forward` (`mod+]`), `focusNext` (F6) i `focusPrevious` (shift+F6) jako `keydown` na `document` okna. Działa więc to, co `keys.ts` przypisze tym klawiszom.

**Wątek (`thread-view.tsx` lub `thread.ts`):**
- Dla każdego wywołania narzędzia renderować `mcpAppsOfCall(call)` jako `<McpAppFrame key={app.key} app={app} session={sessionId} />` (`mcp-app-frame.tsx`):
  - `McpAppFrame({ app: McpApp; session?: string; onOpenLink?: (url) => void; onSendMessage?: (text) => Promise<void> })`;
  - bez `onOpenLink` link otwiera się w przeglądarce użytkownika;
  - bez `onSendMessage` zaakceptowana wiadomość trafia do kompozytora jako `message-from-<serwer>.md`. Z nim działa jak w T3: zostaje wysłana jako wiadomość użytkownika.
- Dla zasobu `ui://` w wiadomości agenta użyć `mcpAppOfHtml(uri, html)`.
- Aplikacje są widoczne od razu, nie w zwiniętym wierszu: e2e szuka `iframe[title="<serwer> app"]` bez rozwijania.
- Pozostały `text/html` zostaje statyczny.
- Dla `pageOfCall(call) !== null` renderować `<PageCard page={page} onOpen={(address) => openBrowser(address)} />` (`page-view-card.tsx`).

**Linia `{"open": url}` z `agent serve`:**
- `ade/core/src/agents/attach.rs`: linia serwera `{"open": url}` (ADR 0003, `wire.rs`) daje `Event::OpenPage { url }`, a web na zdarzenie `open-page` aktywnej sesji woła `openBrowser(url)` (`remember` = `false`).
- Linię przyjmuje tylko lustro na żywo: nie przy odtwarzaniu, nie z `seq`, nie po zamknięciu, i tylko dla adresu `page_address`.

**Pozostałe:**
- Kompozytor: nic do montowania. Załączniki idą przez istniejące `attachToComposer(session, files)` (`composer-attachments.ts`), które czeka, aż kompozytor sesji się zamontuje.
- `index.css`: bez zmian (§1.0).

### 1.8 Etykiety, na których opierają się testy e2e

**Karta przeglądarki:**
- przycisk „Open browser”;
- kontener karty `data-testid="browser"` z `tab-content.tsx` (region „Browser” to panel doku, nie karta);
- pole „Address”;
- przyciski „Back”, „Forward”, „Reload” / „Stop loading” i „More browser actions”;
- „Pick an element for the message”, „Attach a screenshot”, „Draw on a screenshot”;
- menu stopki „Local servers in this worktree”.

**Wątek:**
- sekcja „Page: <tytuł>” z przyciskiem „Open in the browser tab”;
- ramka `<serwer> app`;
- dialogi „Send this message from <serwer>?” i „<serwer> · <narzędzie>” (pełny ekran);
- przyciski „Close app”, „Show app” i „Exit full screen”.

### 1.9 Stan integracji w drzewie (odczyt 2026-12-20, po nav7)

- **Zrobione przez wątek główny:**
  - cechy `unstable` w `Cargo.toml`;
  - `main.rs` (moduły, `manage`, `forget_window`);
  - `commands.rs` (11 komend);
  - `capabilities/default.json` (11 uprawnień);
  - `frame-src` w CSP;
  - `Tab::Browser` w `layout.rs` (nie wraca po restarcie);
  - `tab-content.tsx` (`<BrowserTab>` w `Suspense`, `data-testid="browser"`);
  - `workspace.tsx`: `openBrowser(url?, remember = false)`, przycisk, pozycja menu „Browser”, `ServersStatus` w stopce i zdarzenie `open-page`;
  - `keys.ts`: `ade::OpenBrowser`;
  - `thread-view.tsx` i `thread.ts`: `PageCard`, `McpAppFrame` (leniwie) z `onOpenLink={openBrowser}`, `mcpAppsOfCall` i `mcpAppOfHtml`;
  - linia `{"open": url}` (`attach.rs`);
  - rejestracja 12 typów w `bindings.ts`.
- **Brakuje:** nic z §1.7. Otwarte są tylko różnice z §5.
- Z tą integracją e2e z §4 przechodzą przez wszystkie kroki interfejsu; to, co zostało, opisuje §4.

## 2. Kryteria i przypadki brzegowe (zapisane przed zmianą)

Kolumna „Test” wskazuje faktyczne testy. Zmiany wobec pierwotnego zapisu opisują przypisy pod tabelą.

| ID | Kryterium | Przypadek brzegowy | Test |
|---|---|---|---|
| BRW-01 | Wpis w pasku adresu: URL, `host:port`, `localhost:5173`, ścieżka i `file://` otwierają stronę; inny tekst szuka w DuckDuckGo (domyślnie w T3) | `std::vector` i `re:invent` to tekst; `javascript:`, `data:`, `file:` z hostem i `chrome:` są odrzucane z komunikatem | `browser-address.test.ts` |
| BRW-02 | Ramka główna nawiguje tylko do `http`/`https` poza hostami aplikacji | `http://tauri.localhost`, `http://ipc.localhost`, `http://x.localhost`, `devUrl` w kompilacji debug, `data:`, `javascript:` i `file:` odrzucone; przekierowanie podlega tej samej polityce | `browser/policy.rs`, `browser.e2e.ts` (izolacja) |
| BRW-03 | Karta nie dostaje uprawnień użytkownika | kamera, mikrofon, geolokalizacja, powiadomienia, schowek i inne → `Deny` | `browser.e2e.ts` (izolacja)¹ |
| BRW-04 | Komendy przyjmują tylko UUID i webview-rodzica | etykieta dziecka, okno `pop-1` lub zły UUID → błąd² | `browser/policy.rs`, `local_page.rs` |
| BRW-05 | Wstecz, dalej, odśwież, twarde odświeżenie, stop, zoom 25–500%, DevTools, czyszczenie cookies i pamięci, motyw strony | zoom poza zakresem jest przycinany; akcja na zamkniętej karcie nic nie robi | `browser-keys.test.ts`, `browser.e2e.ts` |
| BRW-06 | Stan karty (URL, tytuł, ładowanie, wstecz/dalej, błąd) trafia tylko do rodzica | błąd starszej nawigacji nie nadpisuje nowej; adres lokalny pokazuje `file://`, nie adres serwera | `browser.e2e.ts`, `local-page.e2e.ts` |
| BRW-07 | Nieosiągalna strona pokazuje komunikat, host i „Try again”³ | ponowne wpisanie działającego adresu chowa błąd | `browser-views.test.tsx` |
| BRW-08 | W pustym stanie: ostatnie strony (12, bez duplikatów, najnowsza pierwsza) i serwery lokalne worktree | serwer innego folderu i proces aplikacji są pomijane; sesja zdalna nie listuje serwerów; „Forget …” usuwa wpis | `browser/history.rs`, `browser-views.test.tsx`, `browser.e2e.ts` |
| BRW-09 | Wyszukiwanie na stronie: licznik⁴, Enter i Shift+Enter, Esc zamyka i czyści podświetlenia | pusta fraza zatrzymuje wyszukiwanie; brak wyników → „No matches” | `browser.e2e.ts` |
| BRW-10 | Skróty T3 w karcie: `mod+l`, `mod+r`, `mod+shift+r`, `mod+f`, `mod+=`/`mod+-`/`mod+0`, `Esc` | gdy fokus ma strona, skróty przychodzą zdarzeniem `browser-key` tylko z zaufanych zdarzeń (`isTrusted`) | `browser-keys.test.ts`, `browser/scripts.rs`, `browser.e2e.ts` |
| PICK-01 | Tryb wyboru podświetla element pod kursorem, a kliknięcie dołącza do kompozytora sesji notatkę Markdown (selektor, wymiary, style, HTML ≤ 4000 znaków) | `Esc` anuluje bez kliknięcia na stronie; nawigacja kończy tryb; strona nie może wywołać wiązania (izolowany świat) | `browser/pick.rs`, `browser-capture.test.ts`, `browser.e2e.ts` |
| SHOT-01 | Zrzut widocznej strony trafia do kompozytora jako PNG | zamknięta karta → błąd bez załącznika | `browser/cdp.rs`, `browser-capture.test.ts`, `browser.e2e.ts` |
| SHOT-02 | Rysowanie na zrzucie → PNG z rysunkiem w kompozytorze⁵ | anulowanie nic nie dołącza | `browser.e2e.ts` |
| LOC-01 | Plik HTML ładuje względne CSS, obrazy i skrypty z własnego folderu (także nazwy z `%`, spacją, UTF-8) | `..`, ścieżka bezwzględna, dowiązanie poza folder lub do pliku ukrytego, inny token, zły `Host`, `POST`, `Service-Worker` → 403/404/405 | `local_page/server.rs`, `local_page.rs`, `local-page.e2e.ts` |
| LOC-02 | Trasa żyje tyle co karta i okno | zamknięcie karty lub okna unieważnia URL | `local_page.rs`, `local-page.e2e.ts` |
| LOC-03 | Strona lokalna jest pochodzeniem zdalnym (brak IPC) | adres serwera nigdy nie jest `*.localhost` | `local-page.e2e.ts`, `browser.e2e.ts` (sonda IPC) |
| PAGE-01 | `Page` z CLI: karta pokazuje tytuł, adres, otwarcie w karcie lub w przeglądarce użytkownika, oczekiwanie na odpowiedź i wynik | wywołanie bez URL (jeszcze trwa) pokazuje tylko tytuł; `file:` nie jest adresem strony | `page-view.test.ts`, `page-view-card.test.tsx`, `browser.e2e.ts` |
| MCP-01 | `ui/initialize` → odpowiedź z wersją protokołu i `hostContext` (motyw, zmienne, tryb, wymiary, platforma), potem `tool-input` i `tool-result` dokładnie raz | wiadomość przed inicjalizacją nie wysyła danych narzędzia; `null` w `_meta` wyniku jest usuwany | `mcp-app-host.test.ts`, `mcp-app.e2e.ts` |
| MCP-02 | `ui/message` wymaga potwierdzenia; `ui/open-link` tylko `http(s)` i tylko po geście w ramce; pełny ekran tylko po geście, zamyka go `Esc` | `tools/call`, `resources/read`, `ui/update-model-context`, `ui/download-file` → błąd JSON-RPC; więcej niż 16 żądań w locie → błąd; wiadomość > 256 KiB → błąd | `mcp-app-host.test.ts`, `mcp-app.e2e.ts` |
| MCP-03 | Most przyjmuje tylko dokument z dowodem; nawigacja ramki zatrzymuje aplikację | wiadomość z innej ramki, bez portu lub z innym dowodem → „missing”; drugi `load` → „navigated” | `mcp-app-link.test.ts`, `mcp-app-frame.test.tsx` |
| MCP-04 | CSP dokumentu MCP App | domeny `localhost`, IP, `.local`, z `*` w złym miejscu i ze ścieżką odrzucone; bez deklaracji `connect-src 'none'` | `local_page/app_document.rs`, `mcp-app.test.ts`, `mcp-app.e2e.ts` |
| MCP-05 | Wysokość ramki 80–2000 px z `size-changed`; `request-teardown` zamyka aplikację i pokazuje „Show app” | `NaN` → 320 | `mcp-app.test.ts`, `mcp-app-frame.test.tsx`, `mcp-app.e2e.ts` |

**Przypisy:**

1. Obsługa uprawnień to domknięcie w `WebviewBuilder`, którego nie da się wywołać bez CEF. Sprawdza ją tylko e2e: powiadomienia i geolokalizacja `denied`, kamera nie `granted`.
2. Komunikaty to „This is not a browser tab.” i „Only the window's own page can ask for this.” (pierwotnie „Unknown browser tab”).
3. Tytuły z `problemCopy`: „This page can't be reached”, „This page stopped working” (przycisk „Reload”), „Address not opened” i „Download not saved”. Kodu błędu sieci nie ma (§5).
4. Licznik jak w innych paskach wyszukiwania aplikacji: „n of m” / „No matches” (pierwotnie `n/m`, `0/0`).
5. Rysowanie używa istniejącego `AnnotateDialog` aplikacji („Draw on <plik>”, „Done”). Nie ma osobnych narzędzi prostokąt, strzałka i komentarz z pierwotnego zapisu (§5).

## 3. Projekt

### Karta przeglądarki

**Natywny widok:**
- Każda karta to dziecko-webview CEF (`WebviewBuilder`) nad pustym prostokątem komponentu, we własnym profilu `browser` (osobne cookies i pamięć). Strony okna nie widzi.
- Polityka (`browser/policy.rs`) sprawdza każdą nawigację ramki głównej, także przekierowania.
- Nowe okno nawiguje tę samą kartę, jeśli polityka pozwala.
- Uprawnienia są zawsze `Deny`.
- Pobieranie jest anulowane. Karta pokazuje wtedy pasek z „Open in your browser” dla adresu `http(s)`.
- DevTools są tylko w kompilacji debug; w release akcja zwraca błąd.

**Stan:**
- Wywołania zwrotne CEF przekazują zdarzenia do jednego zadania karty (`async_channel`).
- To zadanie trzyma `BrowserState` i wysyła go wyłącznie do okna.
- Błąd starszej nawigacji nie nadpisuje nowej (`pending`, `stopped`).
- Ostatnie strony zapisuje zatwierdzenie dokumentu, tylko dla adresów użytkownika: `browser.json` w katalogu magazynu, 12 wpisów. Adresy serwera `Page` są pomijane przy zapisie i odczycie (`browser/agent_page.rs`).

**Położenie:**
- `BrowserTab` mierzy prostokąt widoku (`ResizeObserver`, `MutationObserver` na `[data-tab-content]` i na `body`, zmiana rozmiaru okna).
- Chowa widok pod nakładkami, gdy karta jest zakryta, podczas rysowania i przy błędzie zastępującym stronę. Natywny widok zawsze rysuje się nad DOM-em okna.
- Wiersze nad widokiem (błąd, wybór, pobieranie, wyszukiwanie) zmniejszają widok zamiast go zasłaniać.

**Klawisze:**
- `KEYS_SCRIPT` działa w izolowanym świecie `ade` z wiązaniem `__adeBrowser`, którego strona nie widzi (§1.4).
- Wiązanie dostaje świat `ade` każdego dokumentu osobno (`bind_keys` w `browser.rs`). Wywołuje się je w `prepare` i po każdym `DocumentCommitted`, w kolejności `Page.createIsolatedWorld`, `Runtime.removeBinding`, `Runtime.addBinding` z `executionContextName: "ade"`.
  - **Powód (diagnostyka na Studio, nav7 i nav8):** sesja aplikacji nie włącza domeny Runtime, bo strona mogłaby to wykryć. Bez niej V8 kładzie wiązanie nazwane dla świata tylko w światach, które już istnieją w chwili `addBinding`; w późniejszych nie, wbrew opisowi CDP.
  - **Stary kod** dodawał wiązanie przed skryptem, a więc przed powstaniem świata. W obu dokumentach testu świat `ade` miał `__adeKeys = true`, ale `typeof __adeBrowser === "undefined"`, więc każdy klawisz strony był gubiony (BRW-07 i BRW-08 w e2e).
  - **Druga diagnostyka na nav8** (osobna sesja testu, bez Runtime, i jedna obserwująca z Runtime):
    - wiązanie nazwane dodane po powstaniu świata trafia tylko do `ade`, nigdy do świata strony;
    - `Runtime.bindingCalled` dochodzi bez domeny Runtime;
    - nowy dokument nie dziedziczy wiązania;
    - `removeBinding` z ponownym `addBinding` kładzie je w świecie nowego dokumentu.
  - Wariant z `executionContextId` też działa, ale jest w CDP przestarzały. Gdyby Chromium go usunął i pominął, wiązanie trafiłoby do wszystkich światów, także do świata strony, dlatego nie jest użyty.
- Dla klawiszy okna Rust oddaje fokus webview okna (`set_focus`), a komponent odtwarza je na `document`.

**Wyszukiwanie, wybór elementu i zrzuty:**
- Wyszukiwanie: `FIND_FUNCTION` w świecie `ade` zaznacza zakresy tekstu i przewija do bieżącego; pusta fraza czyści zaznaczenie.
- Wybór elementu:
  - `Overlay.setInspectMode` z podświetleniem w kolorach DevTools;
  - `DESCRIBE_FUNCTION` czyta wybrany węzeł w świecie strony;
  - Rust przycina pola (`browser/pick.rs`), ukrywa token serwera `Page` (`PickedElement::hiding`) i składa notatkę, w której tekst strony jest odgrodzony od słów aplikacji;
  - web dołącza ją przez `attachToComposer(session, [element-<tag>-<ms>.md])`.
- Zrzut:
  - `Page.captureScreenshot` (`fromSurface`) zwraca PNG `browser-<ms>.png`, dołączany tak samo;
  - „Draw on a screenshot” otwiera `AnnotateDialog`, a widok karty jest wtedy schowany.

### Lokalny podgląd (`local_page`)

- Jeden serwer na `127.0.0.1:<losowy port>`, uruchamiany przy pierwszej potrzebie.
- Trasa to 32 znaki hex (128 bitów z `/dev/urandom`) przypisane do okna i karty. Folder karty jest obsługiwany pod `/<id>/…`, więc działają linki względne.
- Odrzucane są:
  - `..` i każdy składnik ukryty, także po `canonicalize`;
  - zły `Host`;
  - metody inne niż `GET`/`HEAD`;
  - nagłówek `Service-Worker`.
- HTML i SVG dostają CSP `sandbox`. Każda odpowiedź ma `nosniff` i `no-store`.
- Pasek adresu pokazuje `file://` (`LocalPages::display`).
- Zamknięcie karty lub okna usuwa jego trasy.

### MCP Apps

**Dokument:**
- `mcp-app.ts` składa dokument w kolejności:
  1. CSP w `<meta>` po doctype;
  2. ochrona `document.cookie`;
  3. bootstrap łącza, który przekazuje stronie prywatny `MessageChannel` z dowodem;
  4. HTML aplikacji.
- `mcp_app_document` serwuje go z nagłówkiem CSP (§1.3).
- Ramka ma `sandbox="allow-scripts allow-forms"`, `referrerPolicy="no-referrer"` i `src` z parametrem `ade-color-scheme`.

**Host** (`mcp-app-host.ts`, protokół `2026-01-26`):
- `ui/initialize` z `hostContext`: motyw, zmienne stylu z motywu aplikacji, tryb `inline`/`fullscreen`, wymiary, `platform: "desktop"`, `locale`, `timeZone`.
- Powiadomienia:
  - `tool-input` i `tool-result` (raz po `initialized`);
  - `host-context-changed` przy zmianie motywu lub trybu;
  - `size-changed` (wysokość 80–2000);
  - `request-teardown`.
- Żądania:
  - `ui/message`: dialog potwierdzenia;
  - `ui/open-link`: tylko `http(s)`, tylko gdy ramka ma fokus i trwa aktywacja użytkownika;
  - `ui/request-display-mode`: pełny ekran tylko po kliknięciu i tylko jeden naraz;
  - `ping`.
- Nieoferowane metody dają `-32601`.
- Limity: 16 żądań w locie, wiadomość ≤ 256 KiB.

**Koniec dokumentu** (`mcp-app-frame.tsx`):
- Bootstrap zgłasza na `pagehide` `{closed: true}`, a łącze zatrzymuje wtedy aplikację z powodem `navigated` („The app left its page.”).
- Na nav7 i nav8 ten sam sygnał przychodził też wtedy, gdy ramkę usuwał sam host: po „Close app” zamiast „Show app” pojawiało się „The app left its page.”.
- Przy przeładowaniu ten wyścig mógł też zgasić most nowego dokumentu (`host.current = null`).
- Teraz sprzątanie mostu ustawia `leaving`. Zatrzymanie, które przychodzi potem, tylko zwalnia stary most; nie zmienia fazy ani `host.current`.
- Pochodzenie dokumentu sprawdza się przez `self.origin` (`"null"` w ramce bez `allow-same-origin`), a nie przez `location.origin`, który podaje pochodzenie adresu także w piaskownicy. Do tego e2e sprawdza, że `localStorage` jest niedostępny.

### Karta `Page`

- `page-view.ts` czyta wywołanie narzędzia `Page` z CLI: tytuł, adres strony na serwerze sesji, plik zapisu, nazwy makiet, oczekiwanie i odpowiedź użytkownika.
- `PageCard` otwiera adres (lub zapisany plik) w karcie przeglądarki albo w przeglądarce użytkownika.

## 4. Wyniki testów

### Uruchomione (2026-12-20, czas Studio)

- **Lokalnie:** po dyrektywie „tylko Mac Studio” nic, ani build, ani test, ani lint, ani formatowanie. Przed nią: `vitest` `browser-address` 18/18 i `mcp-app` 14/14.
- **Wątek główny zgłosił ze Studio trzy rzeczy, wszystkie poprawione w drzewie:**
  1. Kompilacja: niezamknięty raw string w `browser/scripts.rs`. Teraz `DESCRIBE_FUNCTION` ma postać `r##"…"##`.
  2. oxlint `prefer-string-starts-ends-with` w `browser-address.ts`.
  3. Ostrzeżenie release o nieużywanym `PickedBox` (§1.5).
- **Na Studio, z mojego lustra** `/tmp/ade-t3-6517-browser-mirror/web` (offload, kod z drzewa):
  - `bunx vitest run src/browser src/mcp-app src/page-view src/local-page`: **12 plików, 80/80** zielonych, po ostatniej zmianie web.
  - TDD `browser-tab.test.tsx`:
    - czerwony na dawnej `<section aria-label="Browser">`: `expected '<section aria-label="Browser"…' not to match /^<(section|main|nav|aside)\b/`;
    - zielony po zmianie na `div`.
  - `bunx oxlint` na 29 plikach tego wkładu: **0 ostrzeżeń, 0 błędów**.
  - `bunx oxfmt --check`: **czysto**, po zastosowaniu poprawek oxfmt w 8 plikach (tylko formatowanie).
  - `bunx tsc --noEmit` (cały projekt):
    - **zero błędów w plikach tego wkładu**;
    - błędy z cudzych plików w toku (testy `file-explorer`/`file-preview-*`, `workspace.tsx`) zmieniały się między uruchomieniami: 11, 6 i 15 wierszy;
    - plik z celowym rozjazdem typów (tylko w lustrze, usunięty) dał 2 × TS2344, więc test kontraktu działa.
  - `rustfmt 1.11.0` (toolchain 1.100.1, `--edition 2024`, `ade/rustfmt.toml`) na kopii plików Rust tego wkładu:
    - najpierw zgłosił różnice: warianty enumów pionowo, łańcuchy w jednym wierszu do 200 znaków, `if … && let` w kilku wierszach;
    - po ich zastosowaniu `--check` przechodzi, a pliki w drzewie są bajt w bajt równe wynikowi rustfmt.
  - **cargo** (build, clippy, test): nie uruchamiałem (centralnie).
- **E2E na Studio z mojego lustra.** Porty 29650–29720, sprawdzane przed startem; domy `/tmp/ade-t3-6517-browser-*`; `--fake-agent`; tylko fikstury na `127.0.0.1`.

| Kompilacja | Wynik | Co pokazało |
|---|---|---|
| nav7 `d4098750…`, 1. przebieg | 3/7 | dwa regiony „Browser” (panel doku i sekcja karty) w `openBrowser`, ×3; sonda MCP czytała `location.origin` zamiast `self.origin` |
| nav7, 2. przebieg (poprawiony pomocnik i sonda) | 3/7 | klawisz strony nie otwiera wyszukiwania (BRW-07); sondę uprawnień przerwał błąd ACL wtyczki powiadomień; `click` bez `mouseMoved` nie wybiera elementu; po „Close app” „The app left its page.” |
| nav8 `a71680ad…` | 4/7 | zielone: uprawnienia, popup, pobieranie, blokady adresów, ukrywanie pod menu, PICK-01, SHOT-01, lokalny podgląd, `Page` od agenta; SHOT-02: „Done” bez kreski anuluje (test poprawiony, nieuruchomiony ponownie); BRW-07 i „Show app” czekają na poprawki spoza nav8 |
| nav8, kolejny przebieg | nie wystartował | port 29664 zajęty przez `ade-tauri` z centralnego pełnego e2e; potem wątek główny wstrzymał zadania Playwright/CEF/cargo |

- **Diagnostyka klawiszy:** dwie specyfikacje tylko w lustrze, na nav7 i nav8, już usunięte (§3 „Klawisze”).
- **Czeka na nową kompilację i e2e:**
  - `browser.rs` `bind_keys` (BRW-07, BRW-08);
  - `mcp-app-frame.tsx` `leaving` („Show app” po „Close app”, przeładowanie);
  - `browser-tab.tsx` bez własnego landmarku, jeśli nav8 tego jeszcze nie ma;
  - zmieniony SHOT-02 w `browser.e2e.ts` (sam test).

### Do uruchomienia centralnie na Studio

```sh
cd ade && cargo fmt --check \
  && cargo clippy -p ade-tauri --all-targets --locked -- -D warnings \
  && cargo test -p ade-tauri --locked -- browser local_page
cd ade/web && bun run lint && bun run fmt && bun run typecheck && bun run test
cd ade/web && ADE_APP=<nowa kompilacja> ADE_E2E_PORT=<wolny port> \
  bunx playwright test e2e/browser.e2e.ts e2e/local-page.e2e.ts e2e/mcp-app.e2e.ts
```

- Oczekiwany wynik e2e po nowej kompilacji: 7/7. Ostatnie trzy czerwone przypadki z nav8 mają poprawki opisane wyżej.
- Uruchamiać, gdy pulpit nie jest zajęty innym zestawem z oknami: asercje `toBeFocused` zależą od fokusu okna.

### Spis testów

Liczba w nawiasie to liczba bloków `#[test]`, `it` lub `test`.

| Plik | Liczba | Kryteria |
|---|---|---|
| `tauri/src/browser.rs` | 2 | eksport typów IPC, ładunki zdarzeń |
| `tauri/src/browser/cdp.rs` | 2 | SHOT-01 (rozmiar PNG), odpowiedzi CDP |
| `tauri/src/browser/agent_page.rs` | 2 | adresy `Page` (§0) |
| `tauri/src/browser/history.rs` | 4 | BRW-08, adresy `Page` |
| `tauri/src/browser/pick.rs` | 5 | PICK-01, adresy `Page` |
| `tauri/src/browser/policy.rs` | 4 | BRW-02, BRW-04 |
| `tauri/src/browser/scripts.rs` | 3 | BRW-10 |
| `tauri/src/local_page.rs` | 4 | LOC-01, LOC-02, BRW-04 |
| `tauri/src/local_page/app_document.rs` | 4 | MCP-04 |
| `tauri/src/local_page/server.rs` | 7 | LOC-01, LOC-03, MCP-01 (trasa dokumentu) |
| `web/src/browser-address.test.ts` | 10 (18 przypadków) | BRW-01 |
| `web/src/browser-capture.test.ts` | 3 | PICK-01, SHOT-01 |
| `web/src/browser-keys.test.ts` | 4 | BRW-05, BRW-10 |
| `web/src/browser-tab.test.tsx` | 2 | BRW-03 (bez własnego landmarku), BRW-07 (licznik wyszukiwania) |
| `web/src/browser-ipc.test.ts` | 2 | kontrakt typów IPC z `bindings.ts` (przy `typecheck`) |
| `web/src/browser-views.test.tsx` | 6 | BRW-07, BRW-08 |
| `web/src/mcp-app.test.ts` | 15 | MCP-04, MCP-05 |
| `web/src/mcp-app-host.test.ts` | 13 | MCP-01, MCP-02 |
| `web/src/mcp-app-link.test.ts` | 6 | MCP-03 |
| `web/src/mcp-app-frame.test.tsx` | 4 | MCP-03, MCP-05 |
| `web/src/page-view.test.ts` | 4 | PAGE-01 |
| `web/src/page-view-card.test.tsx` | 3 | PAGE-01 |
| `web/e2e/browser.e2e.ts` | 4 | BRW-02, BRW-03, BRW-05, BRW-06, BRW-08, BRW-09, BRW-10, PICK-01, SHOT-01, SHOT-02, PAGE-01, LOC-03 |
| `web/e2e/local-page.e2e.ts` | 2 | LOC-01, LOC-02, LOC-03, BRW-06 |
| `web/e2e/mcp-app.e2e.ts` | 1 | MCP-01 … MCP-05 |

## 5. Pozostałe różnice wobec T3 Code `3f4e5a2`

### Izolacja i wierność

- **`__TAURI_INTERNALS__` w stronach karty.** `tauri-runtime-cef` wstrzykuje go także do dzieci, ale ACL odrzuca wywołania z pochodzeń zdalnych: e2e sprawdza, że `invoke` nie przechodzi. T3 (Electron) nie ma w karcie żadnego mostu.
- **Ramki podrzędne nie przechodzą przez politykę nawigacji;** CEF zgłasza tylko ramkę główną. Polityka przyjmuje i tak wyłącznie `http(s)` poza aplikacją, a ramki aplikacji są odrzucane przez `frame-ancestors` lub CSP.
- **`DESCRIBE_FUNCTION` działa w świecie strony,** więc strona może skłamać o sobie. Rust przycina i odgradza każde pole.
- **Wyszukiwanie w JavaScripcie** (świat `ade`) nie łączy tekstu podzielonego między węzły. T3 używa `findInPage` Chromium.
- **Błąd nawigacji bez kodu sieci** (`ERR_…`). CEF przez Tauri przekazuje tylko niepowodzenie.
- **Uprawnienia są odrzucane hurtem.** T3 pyta o niektóre.
- **Wtyczka powiadomień runtime'u wstrzykuje swój `Notification` do każdego webview, także do stron karty.** Na nav7 `Notification.requestPermission()` w stronie odrzucało się błędem ACL `plugin:notification|request_permission not allowed by ACL`, a nie dawało `"denied"` jak w T3. Uprawnienia nie ma; e2e sprawdza, że nic nie jest przyznane. Usunięcie skryptu wtyczki z webview karty wymagałoby zmiany w runtime lub w rejestracji wtyczki, czyli poza moimi plikami.

### Klawisze

- Do okna trafiają tylko klawisze z §1.4. T3 przekazuje wszystkie swoje skróty.
- Kolizja `mod+shift+j` z `ade::SearchSessions` czeka na decyzję (§1.7).

### Funkcje T3 nieobecne

- Ustawienie wyszukiwarki: jest tylko DuckDuckGo, choć `SEARCH_ENGINES` i `searchTemplate` są gotowe w `browser-address.ts`.
- Profile i import cookies, passkeys.
- Nagrywanie, pasek urządzeń, PiP i pływający podgląd.
- Narzędzia agenta `preview_*` i tunel / T3 Connect (świadomie: bez wystawiania danych).
- Rysowanie tylko odręczne przez `AnnotateDialog`, na zrzucie, a nie na żywej stronie; bez prostokąta, strzałki i komentarza.
- DevTools tylko w kompilacji debug.
- MCP Apps: `tools/call`, `resources/*`, `ui/update-model-context`, `ui/download-file` i tryb `pip` nie są oferowane, bo ADE nie jest klientem MCP. Wiadomość bez `onSendMessage` trafia do kompozytora jako plik, a nie od razu do wątku.

### Lokalny podgląd

- Adresy względem korzenia (`/style.css`) nie działają, bo korzeniem serwera jest `/<id>/`. Działają adresy względne.

### Integracja

Integracja w drzewie jest kompletna (§1.9). Zostało:
- **Nowa kompilacja i e2e** z poprawkami `bind_keys` i `leaving` (§4).
- **cargo** (`fmt --check`, `clippy --all-targets -D warnings`, `test`) na plikach Rust tego wkładu. Formatowanie sprawdził już `rustfmt --check` (§4); kompilacji i clippy nie uruchamiałem.
- **`main.rs`:** zbędne wywołanie `close_window` i spacja w `forget_window(app,&label)` (§1.2). Plik należy do wątku głównego.
- **`bindings.ts`** zostaje źródłem typów Rust. `browser-ipc.ts` ma typy ściślejsze, sprawdzane przez `browser-ipc.test.ts` (§1.5).
