# Klient mobilny i web niezależny od T3 Connect (MOB-01…MOB-08)

- **Wiersze tabeli głównej:** MOB-01…MOB-08 (`plans/ade-t3-parity.md`, wiersze 1295–1302).
- **Autor pasa:** podagent implementacyjny „mobile” wątku rodzica „Ade 1:1 z T3 Code”. Host (`ade/tauri/src/client_access/`,
  HOST-01, HOST-03, HOST-04) pisze agent Fable. Ten pas host tylko czytał.
- **Pliki pasa** (nowe, niezatwierdzone):
  - `ade/web/mobile.html`;
  - `ade/web/src/mobile*`: 35 plików, w tym 10 plików testów;
  - `ade/web/public/mobile*`: manifest, service worker, 2 ikony SVG, 4 PNG;
  - `ade/web/e2e/mobile*.ts`: `mobile.e2e.ts`, `mobile-host.ts`, `mobile-fixtures.ts`, `mobile.config.ts` i generator ikon
    `mobile-icons.ts`;
  - ten plik.
  
  Razem 11 218 linii tekstu (bez PNG). Pas nie zmienia żadnego wspólnego pliku. To, czego od nich potrzebuje, jest
  niżej w „Zmiany we wspólnych plikach”.
- **Pomiary:** wyłącznie na Studio, w `/tmp/ade-t3-6517-mobile-S7fUck/`, z logami w `/tmp/ade-t3-6517-mobile-S7fUck/logs/`.
  - Kopia `ade/web` bez `dist`, `node_modules` i `test-results`. `node_modules` to klon APFS z
    `/tmp/ade-t3-6517.S7fUck/src/ade/web/node_modules`; `package.json` i `bun.lock` są te same lokalnie, w kopii i w
    drzewie rodzica.
  - Bez cargo, bez CEF, bez usług dla użytkownika.
  - Narzędzia: Bun 1.5.0, Vite 8.4.2, Rolldown 1.4.0, React 19.3.1, `@rokartur/ui` 6.0.1, TypeScript 7.0.2, vitest
    5.1.2, oxlint 1.97.0, oxfmt 0.82.0.
  - Playwright 1.66.0 z Chromium headless shell 1260 z cache Playwright na Studio (`MOBILE_E2E_CHROMIUM`). Każdy test
    ma własny kontekst przeglądarki i fałszywy host na losowym porcie `127.0.0.1`.
  
  Godziny niżej to czas lokalny (UTC+1).
- **Rewizja:** HEAD `5361bbe1` plus niezatwierdzone drzewo `ade/web`, w dwóch kopiach na Studio:
  - **20:01:** logi o numerach do 13, `test-mobile-7`, `build-combined-1` i `-2`, `e2e-mobile-14` i `-15`;
  - **20:25:02:** bieżące drzewo wspólne, w tym `vite.config.ts` rodzica z `input: { main: "index.html", mobile:
    "mobile.html" }`. Z tej kopii są logi `*-14`, `*-15`, `test-mobile-8`, `vitest-list-1`, `build-real-1`,
    `e2e-mobile-16`, `e2e-mobile-17`, `e2e-drop-1`, `e2e-lastproject-1`, `e2e-lastproject-2` i `e2e-main-skip-1`, `-2`.
  
  Pliki pasa mają sumy z sekcji „Sumy kontrolne”. Są bajt w bajt te same lokalnie i na Studio.
- **Dane:** wyłącznie fałszywe. Sesje „Release notes” (`session-alpha`), „Fix the flaky test” (`session-beta`) i „Private
  session” (`session-secret`), projekty `/fake/projects/demo` i `/fake/projects/empty`, losowe kody i ciasteczka fałszywego
  hosta. Bez HOME użytkownika, prawdziwych tokenów i logów aplikacji.

## Zasada

Klient mobilny to drugie wejście tego samego bundla `ade/web` (React, TanStack, `@rokartur/ui` 6.0.1). Rozmowa to
**ten sam** komponent co w oknie: `TabContent` → `SessionThread` → `ThreadView` + `Composer` + `QuestionForm` z
`ade/web/src/tab-content.tsx`. Stan sesji tworzą te same funkcje `storedThread`, `foldLive` i `openRequest`. Nie ma drugiego
UI czatu. Ekrany `mobile-*.tsx` to tylko powłoka: nawigacja telefonu, parowanie, ustawienia, PR, terminal, widżety. Dowód:
e2e 2 „opens a session through the shared views and sends a message”.

Wspólne moduły wołają `invoke()` z `@tauri-apps/api/core`. W przeglądarce `mobile-main.tsx` przed pierwszym wywołaniem
instaluje `window.__TAURI_INTERNALS__` (`src/mobile-ipc.ts`). Ten obiekt odpowiada z jednej jawnej tabeli:
- wywołanie hosta pod zakresem (`REMOTE`);
- odpowiedź samego urządzenia (`LOCAL`);
- odmowa wszystkiego innego bez żadnego żądania („Nigdy przez sieć”).

`globalThis.isTauri` zostaje `false`. Kod okna i Tauri IPC się nie zmieniają. Transport jest osobny od gniazda sesji Agenta
(ADR 0001, 0002, 0006). To HTTP i SSE pod `/client/v1/` na adresie, który właściciel jawnie włączył. Host nie przekazuje
żądań do `invoke_handler` Tauri: ma własną, zamkniętą tabelę metod.

## Kontrakt z hostem (zgodny z `ade/tauri/src/client_access/`, stan 2026-12-20 ok. 20:30)

Kontrakt jest przepisany z kodu hosta (`api.rs`, `page.rs`, `scope.rs`, `uploads.rs`, `hub.rs`, `model.rs`, `http.rs`), nie
z propozycji klienta. Wcześniejszą propozycję z tego pliku zastępuje. Fałszywy host testów (`e2e/mobile-host.ts`) ma
tabelę `METHODS`, `FEATURES`, kody błędów, ciasteczko i CSP przepisane z tych plików. Nie korzysta z tabeli klienta,
więc rozjazd klienta z hostem daje czerwony test (patrz „Zgodność z hostem Fable” w tabeli przebiegów).

### Strony (`page.rs`)

| Trasa | Odpowiedź |
|---|---|
| `GET /`, `/pair`, `/mobile.html` | `mobile.html` z bundla, z `Cache-Control: no-cache` i CSP `MOBILE_CSP`: `default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; worker-src 'self'; manifest-src 'self'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. Bez `mobile.html` w bundlu host podaje własną stronę parowania (`pair.html` i `/client-access/pair.{css,js}`, CSP `PAIR_CSP`). |
| `GET /assets/*`, `/licenses/*` | pliki bundla; `assets/` z `public, max-age=31536000, immutable`, reszta `no-cache` |
| `GET /mobile*` (jeden segment, zwykła nazwa pliku) | manifest, service worker, ikony; `no-cache` |
| reszta, w tym `/index.html` (strona okna nigdy), `/pdf/*` i `POST /mobile-share` | 404; share target obsługuje service worker |

`mobile.html` nie ma skryptów inline, a kod klienta nie używa `eval` ani `new Function`. Wszystkie 23 testy e2e
przechodzą pod tą samą CSP.

### Parowanie, `me`, ciasteczko

- **Link** to `<adres>/pair#token=<kod>` (`model.rs`, `Pairing::link`). Kod jest we fragmencie, więc nie trafia do logów
  serwera ani do `Referer`.
  - `takePairingCode` czyta `#token=` lub `?token=` i od razu usuwa go z adresu przez `history.replaceState`, bez nowego
    wpisu historii.
  - Klient nie zapisuje kodu. Wysyła go raz, dopiero po potwierdzeniu na ekranie „Pair this device?”.
- **`POST /client/v1/pair`** z `{"code","label"}`, a klient spoza przeglądarki dodaje `bearer` i dostaje token w odpowiedzi.
  - `label` to rodzaj urządzenia i przeglądarka, np. „Android phone · Chrome” (`deviceLabel`), bez danych osobowych.
  - Odpowiedź to `Me` + `Set-Cookie: agent_client_<8 znaków id środowiska>=…; Max-Age=2592000; Path=/client/; HttpOnly;
    SameSite=Strict`, plus `; Secure`, gdy połączenie jest szyfrowane.
  - Błędy:
    - `403 invalid_code`: „A code pairs one device, once, within five minutes.”;
    - `429 rate_limited` z `Retry-After`;
    - `409 conflict`: host trzyma do 64 urządzeń;
    - `400 invalid`, `500 failed`.
- **`Me`** = `{client: {id, label, scopes, created, last_seen, expires}, host: {id, name, version, features}, methods,
  limits: {json_bytes, upload_bytes, chunk_bytes, idle_ms}, now}`. `methods` to tabela hosta przefiltrowana zakresami tej
  pary.
  - `GET me` z ciasteczkiem przesuwa jego termin, a otwarty strumień też liczy się jako użycie.
  - Po 30 dniach bez użycia parowanie wygasa (`401 expired`).
- **`POST unpair`** → 204 i `Set-Cookie … Max-Age=0`. **`GET ping`** → 204 bez treści dla każdego, kogo dopuszcza adres.
- **Dopuszczenie:**
  - `Host` spoza listy adresów właściciela daje `421 misdirected`.
  - Obcy `Origin` albo `Sec-Fetch-Site` inny niż `same-origin` lub `none` daje `403 origin`.
  - Każde żądanie poza `GET` i `HEAD` wymaga `X-Agent-Client: 1`, inaczej `403 origin`.
  - Przepełniony serwer odpowiada `503 unavailable` z `Retry-After: 2`.

### Wywołania i pliki

- `POST /client/v1/call/<metoda>` z argumentami w kształcie komendy Tauri o tej nazwie. Odpowiedź to
  `{"result": …}` albo bajty (`application/octet-stream`). Błąd: `{"error": {"code", "message", "scope"?}}`:
  - `401 unpaired`, `revoked` lub `expired`;
  - `403 scope` z polem `scope`;
  - `404 unknown_method` albo `not_found` (też dla sesji prywatnej, która z zewnątrz nie istnieje);
  - `400 invalid`;
  - `409 busy` lub `conflict`;
  - `429 rate_limited`, także przy zbyt wielu promptach naraz (`Retry-After: 30`) albo strumieniach (`Retry-After: 5`);
  - `500 failed`.
- `send_prompt` ma pola `{id, text, attachments, key?}`, a inne host odrzuca (`deny_unknown_fields`). `key` ma 8–64 znaki
  `[A-Za-z0-9_-]`, a ten sam `key` wysłany dwa razy uruchamia jeden prompt. Odpowiedź przychodzi, gdy aplikacja przyjęła
  prompt, nie po końcu tury. `start_session` przyjmuje w tym samym celu `requestId`.
- `POST /client/v1/attachments`: cały plik, `X-Name-Base64`, **wymagany** `X-Agent-Session` (bez niego 400).
- `resumable-uploads`:
  - `POST uploads` `{name, size, session}` zwraca `{id, session, name, size, offset, complete, path}`;
  - `PATCH uploads/<id>` z `Upload-Offset` i kawałkiem do 4 MiB; zły offset daje `409 offset` z polem `offset`;
  - `GET` i `DELETE uploads/<id>`.
  
  Limity: plik do 100 MiB, nie pusty, 32 pliki i 512 MiB na klienta. Upload nietknięty przez dobę host usuwa.

### Zdarzenia (`GET /client/v1/events`, SSE)

| `event:` | `data:` |
|---|---|
| `hello` (pierwsze) | `Me` + `epoch`, `sessions` (`"all"` albo lista z `?sessions=`), `milestones` (czy strumień o nie prosił) |
| `updates` | `Update[]`: to samo, co kanał `subscribe` okna, partiami co 25 ms |
| `sessions` | `{}`: zmieniło się to, co pokazuje lista (tura, tytuł, pytanie) |
| `prompt` | `{key, session, state, stop_reason?, message?}` dla promptu wysłanego z kluczem przez to urządzenie |
| `ping` | `{}` po 15 s ciszy; host przy tym sprawdza, czy klient nadal jest sparowany, i liczy to jako użycie |
| `revoked` | `{}`, przed `bye` odwołanego klienta |
| `bye` | `{"reason": "revoked" \| "expired" \| "stopped" \| "lagged"}`, ostatnie zdarzenie strumienia |

### Zakresy (`scope.rs`, `api.rs`; nazwy jak w T3 Code)

| Zakres | Tytuł w dialogu i w kliencie | Metody hosta |
|---|---|---|
| `orchestration:read` (zawsze) | View environment | 18: `sessions`, `sidebar`, `projects`, `agents_on_path`, `activity`, `search_sessions`, `session_records`, `mark_seen`, `attachment_preview`, `draft_attachment`, `session_limits`, `prompt_status`, `forge_list`, `forge_query`, `forge_item`, `forge_repo`, `forge_links`, `forge_ci`; strumień |
| `orchestration:operate` | Operate tasks | 20: `start_session`, `send_prompt`, `cancel_turn`, `answer`, `save_draft`, `session_action`, `set_option`, `switch_agent`, `warm_session`, `rewind_session`, `continue_after_setup`, `rename_session`, `file_sessions`, `restore_sessions`, `set_unread`, `link_session`, `unlink_session`, `forge_guide`, `session_failover`, `session_switch_account`; `attachments`, `uploads` |
| `diagnostics:read` | View diagnostics and usage | 2: `usage_summary`, `usage_limits` |
| `filesystem:read` | Read files | 1: `session_files` |

`FEATURES = ["resumable-uploads", "prompt-keys", "followed-sessions"]`. Sesja prywatna (`agent --no-session`) dla
klienta nie istnieje:
- jej id odpowiada jak nieznane;
- jej rekordy nie wchodzą do strumienia;
- listy jej nie zawierają;
- upload ani szkic dla niej nie zostaje.

### Jak klient używa kontraktu

- **Metody.** `need(command, scope)` w `mobile-ipc.ts` odmawia lokalnie, bez żądania, w dwóch przypadkach:
  - para nie ma zakresu: komunikat w słowach hosta, np. `This device was paired without the permission "View diagnostics
    and usage"…`;
  - `me.methods` nie zawiera metody: `unknown_method` z tekstem „<komputer> does not offer this to a paired device…”.
  
  Host bez `methods` jest pytany i sam odpowiada `unknown_method`. Ekrany mówią o tym przed użyciem:
  - „Not offered by this computer” na ekranie po parowaniu i w Settings → Connection;
  - terminal: „…does not offer terminals to a paired device”;
  - widżety: „…does not offer an agent's widgets…”;
  - karta Subscription usage pokazuje odmowę zakresu zamiast czekać.
- **Strumień:**
  - `hello` zapamiętuje `methods` i `limits` oraz od nowa czyta listy, rekordy, widżety i aktywność;
  - `sessions` i `updates` odświeżają listę najwyżej co 2 s, a `sessions` także listę sesji;
  - `bye` `revoked` lub `expired` kończy parowanie;
  - `bye` `stopped` przechodzi w offline z napisem „Client access was turned off on <nazwa>.” i próbuje dalej z backoffem;
  - `bye` `lagged` od razu otwiera nowy strumień;
  - 45 s bez żadnego zdarzenia, także bez `ping`, to zerwane połączenie.
  
  `prompt` jest odbierane, ale kolejka go nie potrzebuje: wynik tury widać w rozmowie.
- **Klucze promptów:** każdy `send_prompt` ma `key` (24 znaki hex z `crypto.getRandomValues`, bo `randomUUID` wymaga
  bezpiecznego kontekstu, a adres LAN przez HTTP nim nie jest). Wiadomość z kolejki offline idzie z kluczem, z którym ją
  zapisano, więc ponowienie po zgubionej odpowiedzi daje jedną wiadomość.
- **Pliki.** Przy `resumable-uploads`:
  - klient wysyła kawałki po 1 MiB, albo mniejsze, jeśli tak mówi `limits.chunk_bytes`;
  - po zerwaniu pyta `GET uploads/<id>` i kontynuuje od offsetu hosta; na `409 offset` też pyta o offset;
  - upload, którego host już nie ma, zaczyna od nowa;
  - id uploadu pliku czekającego na urządzeniu leży w IndexedDB (`uploading/<host>/<ścieżka>`), więc wznowienie przeżywa
    restart. Dotyczy to tylko sesji, o których wiadomo, że nie są prywatne.
  
  Bez tej funkcji klient wysyła plik w całości przez `attachments`. `X-Agent-Session` idzie zawsze, a plik bez sesji
  klient odrzuca lokalnie („A file is sent for a session…”).
- **Prywatność** ma dwie warstwy. Host ukrywa sesje prywatne. Klient niezależnie rozpoznaje je po `Event::Started.private`
  i po poleceniu z `--no-session` (tak jak `attach::private_command`). Dla takiej sesji:
  - nie zapisuje nic w IndexedDB, kolejce, szkicu ani cache;
  - nie wysyła jej plików bez funkcji `private-attachments`;
  - mówi, czego nie może zrobić.
  
  Dowód: e2e 5 „keeps nothing of a private session on the device and says what it cannot do” i 9 testów jednostkowych
  „private sessions on the paired device”.

### Czego klient potrzebuje, a host dziś nie oferuje (do decyzji rodzica i Fable)

| Brak w hoście | Skutek w kliencie | Wiersz |
|---|---|---|
| `term_open`, `term_write`, `term_resize`, `term_close`, zakres `terminal:operate`, zdarzenia `term` i `term_exit`. Host celowo go nie ma (`scope.rs`: „a scope this module does not enforce is not offered”). | Ekran terminala mówi, że komputer nie oferuje terminali, i nie wysyła żądań. Klawisze, długie naciśnięcie (Paste, Select Text) i `Cmd+Shift+T` działają tylko z hostem, który je oferuje. Sprawdzają je e2e z `host.more = true`. | MOB-05 |
| `widgets_list`, `widget_apply_edits`, `widget_delete`, zdarzenie `widgets`, a w CLI narzędzie modelu `widget_set`/`list`/`delete` (odpowiednik `t3_widget_*`) | Widżetów agenta nie ma. Ekran widżetów to mówi. Subscription usage działa z `usage_limits`. Logikę sprawdzają e2e z `host.more = true`. | MOB-07, MOB-08 |
| `providers_view`, `worktree_jobs`, `session_save_memory` | Lista agentów w kompozytorze, postęp worktree i edycja pamięci są niedostępne. Lista „Not offered” to pokazuje. | — |
| `/pdf/*` (wasm, cmaps i fonty pdf.js z `pdf-assets.ts`) w `page.rs` | Podgląd PDF na telefonie nie załaduje pdf.js. Proponuję serwować `pdf/` jak `licenses/`. | — |
| `private-attachments` | Spójne z klientem: załącznik sesji prywatnej nie jest wysyłany, a klient mówi dlaczego. | prywatność |

## Nigdy przez sieć

Klient odmawia domyślnie. Wywołanie spoza `REMOTE` (host) i `LOCAL` (urządzenie) kończy się błędem `local_only` „This
works only on the computer (…). Open Agent there to do it.”, bez żadnego żądania. Host tych metod też nie ma.

Lista `NEVER` w `mobile-ipc.ts` nazywa 39 takich wywołań, żeby test „refuses desktop-only commands without a request”
sprawdzał każde:

| Grupa | Wywołania |
|---|---|
| okno i sesje CLI | `open_cli_session`, `close_session`, `pop_out`, `quit`, `working`, `layout`, `save_layout` |
| system | `set_keybinding`, `set_badge`, `notify`, `take_opened`, `snapshot_window`, `snapshot_windows`, `media_capture`, `media_permissions`, `dictation_start`, `voice_status`, `browser_open`, `mcp_app_document`, `launch` |
| projekty i dostawcy | `add_project`, `project_pick_folder`, `provider_auth_command`, `provider_change` |
| ustawienia i MCP | `settings_view`, `set_setting`, `add_mcp_server` |
| aktualizacje i środowiska | `update_install`, `environment_run` |
| worktree i review | `worktree_remove`, `review_commit` |
| pliki komputera | `read_text_file`, `write_text_file`, `save_editor_draft` |
| forge | `forge_act`, `forge_settings`, `forge_settings_save`, `forge_watch`, `start_triage` |

Dwa wyjątki od tej reguły:
- **Linki.** `open_link` i `open_terminal_link` obsługuje urządzenie. `http(s):` i `mailto:` otwiera przeglądarka telefonu,
  a ścieżkę pliku klient odmawia („Files open on the computer. Open this link in Agent there.”). Dowód: test „opens only
  web and mail links on the device”.
- **CI.** `forge_ci` idzie do hosta tylko z akcją `logs`. Ponowne uruchomienie CI klient odmawia lokalnie, a host
  niezależnie też (`backend.rs`: `rerun` → odmowa).

## Zmiany we wspólnych plikach (do integracji przez rodzica)

1. **`ade/web/vite.config.ts`: zrobione przez rodzica (nav16) i sprawdzone.** Plik ma `build.rolldownOptions.input = {
   main: "index.html", mobile: "mobile.html" }` i `codeSplitting.groups: chunkGroups`. Sprawdzone na Studio z prawdziwym
   plikiem o 20:25 (`logs/build-real-1.log`, `logs/bundle-real-1.json`):
   - **build:** exit 0, `errors: []`;
   - **`mobile.html`:** ładuje na starcie tylko 4 pliki JS (`mobile-gM0Mc2uM.js`, `rolldown-runtime`, `vite`, `react`),
     razem 261 938 B, gzip 83 585 B, i 0 CSS. Reszta (`mobile-app`, wspólne widoki) ładuje się dynamicznie;
   - **`index.html`:** 11 plików JS, 1 970 324 B, i 2 CSS, 271 275 B. Wejście to `main-Dh12ubVz.js`;
   - **e2e na tym buildzie:** `e2e-mobile-16` 22/22 i `e2e-mobile-17` 46/46 (23 testy × 2).
   
   Wcześniejsza prośba o osobny `vite.mobile.config.ts` jest **wycofana**. O 19:14 (`e2e-diag-4.log`) grupa `app` z tagiem
   `$initial` w `bundling.ts` sklejała pierwsze klatki obu stron: `mobile.html` ładował 13 skryptów okna i uruchamiał jego
   `main.tsx`. Dziś `bundling.ts` (B17) nazywa pliki po zestawie stron (`pagesOf`, `appFile`).
2. **`ade/web/playwright.config.ts`** (opcjonalnie): `testIgnore: ["**/mobile*.e2e.ts"]`. Bez tego główny suite pokazuje
   23 testy mobile jako pominięte (`e2e-main-skip-2.log`: „23 skipped”). Pomija je opcja workera `mobileDevice`
   (domyślnie `false`), zanim przeglądarka wystartuje.
3. **`ade/web/package.json`** (opcjonalnie): `"e2e:mobile": "playwright test -c e2e/mobile.config.ts"`. Uruchamiać po
   `bun run build`, bo fałszywy host serwuje `dist/`. Ewentualny krok CI wygląda tak samo.
4. **`ade/web/src/window-snapshot.tsx`** (opcjonalnie, UX). Linia 56: `const mac = navigator.userAgent.includes("Mac")`,
   więc „Attach a window snapshot” pokazuje się też na iPadzie (UA „Macintosh”) i w przeglądarce na Macu. Tam kończy się
   odmową `local_only`. Propozycja: `mac && isTauri()`.
5. **Bez nowych zależności** npm i Rust. `tsconfig.json` i konfiguracja vitest bez zmian. `vitest list`
   (`vitest-list-1.log`) widzi 1819 testów, z czego 0 z `e2e/`.

## Dowody wierszy

Wspólne dla sekcji: **Data:** 2026-12-20. **Rewizja:** jak w nagłówku, z sumami z „Sumy kontrolne”.
- **Testy jednostkowe** (`bunx vitest run src/mobile`): 10 plików, 55/55 (`test-mobile-7.log` i `test-mobile-8.log`).
- **E2E** (`bunx playwright test -c e2e/mobile.config.ts` na buildzie z obiema stronami):
  - `e2e-mobile-14.log`: 21/21 w 43,8 s, na `build-combined-1`;
  - `e2e-mobile-15.log`: 42/42 z `--repeat-each=2`, na `build-combined-2`;
  - `e2e-mobile-16.log`: 22/22 w 31,7 s, na `build-real-1`;
  - `e2e-mobile-17.log`: 46/46 z `--repeat-each=2` w 1,4 min, na `build-real-1`.

Numery e2e niżej to kolejność w `e2e/mobile.e2e.ts`.

### MOB-01: parowanie LAN, Tailscale i HTTPS, ekrany ustawień

- **Wiersz:** MOB-01 (T3: `ConnectionsNewRouteScreen.tsx`, `SettingsKeyboardRouteScreen.tsx`,
  `SettingsAppearanceRouteScreen.tsx`, `SettingsClientStorageRouteScreen.tsx`, `PullRequestsScreen.tsx`,
  `SettingsDiagnosticsRouteScreen.tsx`, `settingsSearch.ts`).
- **Wynik:** spełniony po stronie klienta.
  - **Parowanie** działa z linku, z QR (link w aparacie) albo z wklejonego kodu lub linku. Klient rozróżnia kod, link do
    tego komputera i link do innego (`parsePairingInput`). Pokazuje, co komputer pozwolił, czego nie pozwolił i czego nie
    oferuje.
  - **Adres** klient ocenia jako HTTPS, loopback, Tailscale, LAN albo publiczny (`securityOf`). Przy HTTP w LAN lub w
    sieci publicznej ostrzega, że połączenie nie jest szyfrowane, i odsyła do adresu HTTPS albo Tailscale.
  - **Niezaufany certyfikat** (własne CA na Androidzie, `tailscale serve`) daje instrukcję, nie cichy błąd. „Secure
    connection” sprawdza adres `https://…/client/v1/ping` bez poświadczeń (`probeHttps`). Przy „unreachable” pokazuje
    kroki instalacji CA dla platformy (`certificateSteps`):
    - Android: Encryption and credentials → Install a certificate → CA certificate, plus uwaga o Firefoksie;
    - iOS: profil z Agenta, instalacja w VPN and device management i pełne zaufanie w Certificate trust settings.
  - **Ustawienia** mają ekrany Connection, Keyboard, Appearance (wspólny `AppearancePage`), Storage and offline, Widgets,
    Diagnostics i About oraz pole „Search settings” szukające po słowach kluczowych ekranów. Storage and offline ma sekcję
    „Saved on this device”: liczbę zapisanych elementów, rozmiar, przydział przeglądarki i czyszczenie. „Forget this
    device” wysyła `unpair`.
- **Test:**
  - e2e 1 „pairs from the link, takes the code out of the address, and shows what the computer allowed”: kod znika z
    adresu, działa raz (ponowny daje 403) i nie trafia do danych urządzenia; są regiony „Allowed” i „Not offered by this
    computer”;
  - e2e 3 „refuses what the pairing or the computer leaves out, without asking the computer”;
  - e2e 4 „ends the pairing when the computer removes the device”;
  - testy jednostkowe w `mobile-pairing.test.ts` (6), m.in. „says how safe the address is” i „probes HTTPS without
    credentials and reads an untrusted certificate from the service worker”;
  - `mobile-transport.test.ts`: „pairs once, keeps only the computer's answer, and sends the code nowhere else”, „ends the
    pairing on a 401 with the computer's reason”, „starts a new stream, waits, or ends the pairing as the computer's bye
    says”.
- **Kroki:** `bun run build`, potem `bunx playwright test -c e2e/mobile.config.ts -g "pairs from"`.
- **Luki:** prawdziwego TLS z własnym CA nie da się sprawdzić w headless z fałszywym hostem: ścieżkę „unreachable” sprawdzają
  testy jednostkowe z atrapą `fetch`. Aparat jest systemowy (QR otwiera link), więc w aplikacji nie ma skanera.

### MOB-02: kolejka offline szkiców i załączników

- **Wiersz:** MOB-02.
- **Wynik:** spełniony.
  - Szkice, wiadomości i pliki zapisane offline są w IndexedDB (`agent-mobile`, klucze `queue/`, `draft/`, `cache/`,
    `uploading/`, `uploaded/` z id hosta) i przeżywają przeładowanie.
  - Kolejka idzie po powrocie w kolejności zapisu, każda wiadomość z własnym kluczem (`prompt-keys`), więc trafia dokładnie
    raz. Sesja zajęta (`409 busy`) czeka na `turn_end`, a z nagłówkiem `Retry-After` (wątek przenosi się do worktree) pyta
    ponownie po tym czasie.
  - Szkic zmieniony na komputerze w międzyczasie niczego nie nadpisuje po cichu. Pokazuje baner „The draft changed on
    the computer while this device was offline.” z wersją offline i wyborem „Keep mine” albo „Use the computer's”.
  - **Upload wznawia się:** po zerwaniu idzie od offsetu, który host ma, także po restarcie.
  - Kolejka wraca tylko do komputera, dla którego ją zapisano (`host.id` w kluczu `queue/<host>/…`).
  - Sesja prywatna nie trafia do kolejki ani szkicu, a klient mówi dlaczego.
- **Test:**
  - e2e 6 „reads offline from what it kept, labelled stale, and sends the queued message once back”: przeładowanie
    offline, potem host wraca na tym samym porcie, a `send_prompt` przychodzi dokładnie raz;
  - e2e 19 „resumes a shared file where the computer has it after the connection drops”:
    - plik 2,5 MiB, a drugi kawałek zrywa połączenie;
    - kawałki `0`, `1 MiB` (zerwany), `1 MiB`, `2 MiB`;
    - jeden plik o pełnym rozmiarze;
    - `send_prompt` ma tylko pola `attachments, id, key, text`;
  - `mobile-ipc.test.ts`: „sends offline messages in order with their own keys once the computer is back”, „sends a
    queued message only to the computer it was written for”, „resumes an attachment whose upload broke off, from where the
    computer has it”, „asks for a file only with the session it is for”, „serves a saved list offline, marked stale” oraz 9
    testów prywatności;
  - `mobile-transport.test.ts`: „sends a file in pieces and resumes it where the computer says it ends”, „starts a file
    again when the computer lost it, and goes on from where another piece left it”;
  - `mobile-offline.test.ts` (5), m.in. „keeps the first confirmed draft and a conflict across later offline drafts”.
- **Luki:** wznowienie działa w obrębie pliku, a kolejny plik idzie od nowa. Wznowienie zachodzi przy zapisie szkicu albo
  wysłaniu przy otwartej aplikacji, nie w tle: przeglądarka nie daje tła poza Background Sync, którego Safari nie ma.

### MOB-03: share sheet, przeciąganie, Material You, Return na klawiaturze ekranowej

- **Wiersz:** MOB-03.
- **Wynik:** częściowo.
  - **Share sheet** działa przez `share_target` w manifeście: POST `multipart/form-data` na `/mobile-share`.
    - Service worker trzyma udostępnione dane w osobnym cache (`agent-mobile-share`) do pierwszego odczytu i przekierowuje
      303 na `/mobile.html#/`.
    - Arkusz „Add to a session” wstawia tytuł, tekst i adres do szkicu wybranej sesji, a pliki do jej załączników
      (`attachToComposer`).
    - Gdy udostępniono pliki, a host nie ma `private-attachments`, arkusz nie proponuje sesji prywatnych.
  - **Przeciąganie z aplikacji obok** (split-screen) zależy od ekranu:
    - na ekranie sesji plik przyjmuje wspólny `Composer` (`globalDrop` w `PromptInput`, `composer.tsx:472`) i wysyła go
      jak każdy załącznik;
    - na każdym innym ekranie `mobile-share.tsx` otwiera ten sam arkusz „Add to a session”.
    
    W obu przypadkach `dragover` i `drop` są zatrzymane, więc przeglądarka nie otwiera pliku zamiast aplikacji.
  - **Return** na klawiaturze ekranowej wstawia nową linię, a na sprzętowej działa jak w Settings → Keyboard. Klawiaturę
    ekranową klient rozpoznaje po zmniejszeniu `visualViewport` (`mobile-keys.ts`).
  - **Material You:** luka. Web nie ma dostępu do dynamicznych kolorów Androida. Motyw idzie za jasnym i ciemnym trybem
    systemu i ustawieniami wyglądu, a `theme-color` w `mobile.html` za trybem (`#17171a` lub `#fafafa`).
- **Test:**
  - e2e 18 „takes what another app shares into a session's draft and attachments”: POST do service workera, arkusz,
    szkic „Crash report\nThe app froze on save”, plik `crash.log` dla `session-alpha`;
  - e2e 19 (jak wyżej);
  - e2e 22 „takes a file dropped from an app beside it, into the open session or the one picked”: na Home arkusz i
    upload `trace.txt`, na ekranie sesji upload `notes.txt` bez arkusza, oba z `defaultPrevented`. Zdarzenia są
    syntetyczne (`DragEvent` z `DataTransfer`), bo Playwright nie przeciąga z innej aplikacji. **Test regresji, zielony od
    pierwszego przebiegu** (`e2e-drop-1.log` 20:23:43, 1 ✓ na buildzie z 20:05), więc to nie jest para czerwony/zielony.
    Przed jego napisaniem błędnie uznałem, że ekran sesji tego nie obsługuje: szukałem tylko w `ade/web/src`, a
    `globalDrop` nie przyszedł mi na myśl;
  - e2e 14 „serves an installable manifest, every icon of it, and a share target”;
  - e2e 8 „sends with Return as set, and starts a new line when set so”;
  - testy jednostkowe w `mobile-keys.test.ts`: „follows the Return setting on a hardware keyboard and starts a line on the
    on-screen one”, „tells an on-screen keyboard from the full viewport”.
- **Luki:**
  - Share Target działa tylko w zainstalowanej PWA (Chrome na Androidzie). iOS Safari nie ma Web Share Target.
  - Service worker działa tylko na HTTPS lub loopback, więc przy HTTP w LAN nie ma share sheet ani pracy offline.
  - Prawdziwe przeciąganie między aplikacjami nie jest sprawdzone: e2e 22 używa zdarzeń syntetycznych.
  - Material You i Material You Layout jak wyżej.

### MOB-04: PR offline i „Work on PR”

- **Wiersz:** MOB-04.
- **Wynik:** spełniony w kliencie.
  - Listy PR (`forge_query`, `forge_list`), szczegóły z diffem (`forge_item`: pole `patch`, wspólny widok `Detail` z
    `forge-detail.tsx`) i przewodniki (`forge_guide`) są zapamiętywane.
  - Offline odpowiedź pochodzi z ostatniej zapamiętanej. Ekran ma etykietę (`StaleNote`) „Offline copy of these pull
    requests, saved … It may be out of date.”; listy sesji, rozmowy i usage mają podobne.
  - „Work on it” dla PR projektu bez sesji:
    - tworzy sesję w tym projekcie (`start_session` z `cwd` projektu);
    - wiąże ją z PR (`link_session`);
    - wpisuje do kompozytora „Work on pull request #N: tytuł” z adresem.
  - Logi CI można czytać, a ponowne uruchomienie zostaje na komputerze.
- **Test:** e2e 11 „labels pull requests read offline as a saved copy” (etykieta zawiera „Offline copy”), e2e 20 „starts
  a session to work on a pull request of a project without one”, test jednostkowy „serves a saved list offline, marked
  stale”.
- **Luki:** fałszywy host nie ma `forge_item`, więc brak e2e ekranu szczegółów. Wspólny widok `Detail` sprawdzają testy
  okna. „Work on PR” nie przełącza worktree na gałąź PR: tego host nie oferuje przez sieć.

### MOB-05: długie naciśnięcie w terminalu, skróty klawiatury sprzętowej

- **Wiersz:** MOB-05.
- **Wynik:** klient spełnia wiersz, prawdziwy host nie oferuje terminali.
  - **Terminal** na urządzeniu to wspólny `TerminalView` nad PTY komputera. Ma pasek klawiszy, których brak klawiaturze
    ekranowej: Esc, Tab, Ctrl+C i strzałki.
  - **Długie naciśnięcie** (550 ms, dotyk) otwiera menu Paste i Select Text.
    - Paste czyta schowek. Gdy przeglądarka go nie daje (HTTP, odmowa, brak odpowiedzi w 1,5 s), otwiera pole do wklejenia.
    - Select Text pokazuje ostatnie wyjście jako zwykły tekst do zaznaczenia, bo xterm rysuje przez WebGL.
    - Kliknięcie przy podniesieniu palca jest połykane (400 ms, 16 px), żeby nie zamknęło menu.
  - **Skróty** wzorem T3 (`mobile-keys.ts`), Cmd na urządzeniach Apple i Ctrl gdzie indziej:

    | Skrót | Działanie |
    |---|---|
    | `Cmd+1`–`9` | sesja o numerze na liście |
    | `Cmd+K` | paleta; `>` filtruje do akcji |
    | `Cmd+N` | nowa sesja |
    | `Cmd+F` | szukanie na Home |
    | `Cmd+[` | wstecz |
    | `Cmd+\` | lista obok sesji na szerokim ekranie |
    | `Cmd+Shift+T` | terminal sesji |
    | `Cmd+Shift+R` | pull requests |
    | `Cmd+Shift+C` | kopiuje `ade://session/<id>` |
    | `Cmd+Shift+H` | komunikat „One computer per address” i Settings → Connection, bo to urządzenie ma jeden komputer na adres |
    | Return, Shift+Return, Cmd+Return | według Settings → Keyboard |

  Prawdziwy host nie ma `term_*` ani `terminal:operate` (patrz tabela braków). Z takim hostem ekran mówi, że terminale
  nie są oferowane, i nie wysyła żądań.
- **Test:**
  - e2e 12 „types the keys a touch keyboard lacks, and shows the output as text”: `term_write` dokładnie `[pty, "\u0003"]`
    i `[pty, "\u001b[A"]`;
  - e2e 15 „opens Paste and Select Text with a long press in the terminal” (CDP `Input.dispatchTouchEvent`);
  - e2e 16 „follows the hardware keyboard's shortcuts”;
  - e2e 8 (Return);
  - e2e 3 (prawdziwy host: komunikat i 0 wywołań `term_open`);
  - testy jednostkowe: `mobile-keys.test.ts` („maps T3's shortcuts with Cmd on Apple devices and Ctrl elsewhere”) i
    `mobile-terminal-text.test.ts` (2).
- **Luki:**
  - Terminal wymaga decyzji o hoście.
  - Przeglądarki mogą zajmować `Cmd+1`–`9` dla kart. W zainstalowanej PWA lub iPadOS Stage Manager skróty trafiają do
    aplikacji.
  - Chromium headless na Macu ma `navigator.platform = MacIntel` także przy UA Pixel 7, więc e2e używa `ControlOrMeta`.

### MOB-06: „Use last project”, Read aloud w tle, 7-dniowy log awarii startu

- **Wiersz:** MOB-06.
- **Wynik:** spełniony.
  - **„Use last project”:** arkusz „New session” ma wybrany ostatnio użyty projekt danego komputera
    (`prefs.lastProject[host]`, opcja „… (last used)”). Po wybraniu innego przycisk „Use last project: <nazwa>” wraca do
    niego. Ekran PR też otwiera ostatni projekt.
  - **Read aloud** (wspólny czytnik) gra dalej po zgaszeniu ekranu lub zmianie aplikacji przy włączonym „Keep reading
    aloud in the background” i o ile pozwala przeglądarka. Sterowanie z ekranu blokady działa przez Media Session (play,
    pause, stop).
  - **Log awarii** trzyma starty z ostatnich 7 dni (`CRASH_DAYS = 7`), które nie doszły do pierwszego ekranu, oraz błędy
    z czasu startu.
    - Treść jest oczyszczona: bez słów wiadomości, linków, adresów, ścieżek domowych, tokenów i liczb.
    - Z ramek zostaje funkcja i plik.
    - Raport do udostępnienia nazywa build po pliku bundla.
- **Test:**
  - e2e 13 „records a start that stopped before its first screen, without what was written”: log zawiera „Stopped before
    its first screen”, nie zawiera nic z `/Release notes|fake/`, jest przycisk Clear;
  - e2e 23 „starts a new session in the project used last on this computer”: `start_session` dwa razy z `cwd =
    /fake/projects/empty`, opcja „empty (last used)” i przycisk „Use last project: empty”. Test regresji. Pierwszy
    przebieg (`e2e-lastproject-1.log` 20:27:53) padł na lokatorze testu, nie na aplikacji: wiersz świeżej sesji bez
    tytułu też nazywa się „New session”. Po zmianie na `exact: true` test przechodzi (`e2e-lastproject-2.log` 20:28:25,
    1 ✓);
  - testy jednostkowe w `mobile-crash.test.ts` (4) i `mobile-prefs.test.ts` (2).
- **Luki:** Read aloud w tle zależy od przeglądarki. iOS Safari zatrzymuje syntezę mowy po zablokowaniu ekranu, czego web
  nie obejdzie.

### MOB-07: widżety agenta i karta widżetu w rozmowie

- **Wiersz:** MOB-07.
- **Wynik:** klient gotowy, host i CLI nie.
  - Klient czyta widżety w kształcie T3 (`homeWidget.ts`). Elementy to `text`, `gauge`, `button` (akcje `url`, `prompt`,
    `runTask`), `list` z odhaczaniem, `row` i `counter`.
  - Element, którego nie umie odczytać, zachowuje swoją pozycję, więc tapnięcia trafiają we właściwe elementy.
  - Kartę widżetu pokazuje nad rozmową sesji (`SessionWidgets`).
  - Tapnięcia offline czekają na urządzeniu („1 change waiting for the computer”) i przeżywają przeładowanie.
  - Po powrocie idą raz (`widget_apply_edits`) i stosują się tylko do elementów, które zachowały tekst, etykietę i
    pozycję. To jest brzegowy przypadek wiersza: nadpisanie przed dotarciem tapnięć.
  
  Prawdziwy host nie ma metod widżetów, a CLI nie ma narzędzia modelu `widget_set`/`list`/`delete`. Z takim hostem
  klient nie pyta i mówi, że widżety nie są oferowane.
- **Test:**
  - e2e 10 „keeps a widget's taps while offline and sends them once back”: z `host.more = true`, edycja
    `[{element:1,item:0,text:"Changelog",done:true}]` wysłana raz;
  - `mobile-widgets.test.ts`: „keeps the place of an element it cannot read, so taps still reach the right ones”,
    „applies a tap only to an item or counter that kept its text, label and place”, „keeps the last tap per item and drops
    only what was sent”;
  - e2e 7 (axe) z prawdziwą tabelą: `host.refused` jest puste, więc żaden ekran nie pyta o metodę spoza tabeli.
- **Luki:** metody hosta i narzędzie CLI; brak widżetów systemowych iOS i Androida (web ich nie ma).

### MOB-08: umieszczanie widżetów na Home, Subscription usage

- **Wiersz:** MOB-08.
- **Wynik:** spełniony w kliencie dla Subscription usage, a dla widżetów agenta po dodaniu metod hosta.
  - „Add to Home” i „Remove … from Home”, z przesuwaniem kolejności.
  - Widżet usunięty na komputerze jest pomijany, a gdy aktualna lista z komputera to potwierdzi, także zdejmowany z Home.
    Kopia zapisana offline go nie zdejmuje.
  - Subscription usage powstaje z `usage_limits` (`diagnostics:read`). Bez tego zakresu karta mówi, czego brakuje.
- **Test:** e2e 17 „places a session's widget on Home, and skips it once the computer deletes it”, test jednostkowy
  „builds Subscription usage from the computer's limits”, e2e 3 (usage bez zakresu: komunikat i 0 wywołań).
- **Luki:**
  - Umieszczenie jest zapisane na urządzeniu, osobno dla każdego komputera (`placed[host]`). Wiersz wymaga synchronizacji,
    ale nie ma jej między urządzeniami, bo host nie ma na to metody.
  - Widżety agenta jak w MOB-07.

### Dostępność, dotyk i klawiatura (wszystkie wiersze)

- **Axe:** e2e 7 „passes axe on the main screens” sprawdza WCAG 2 A i AA na `#/`, sesji, usage, ustawieniach,
  klawiaturze i PR. Wynik: 0 naruszeń „serious” i „critical” oraz dokładnie jeden `main` na ekran (ekrany wewnątrz powłoki
  to `section` z etykietą).
- **Kontrast:** diagnostyka axe o 19:20:56 znalazła elementy SegmentedControl (`#71717b` na `#f4f4f5`) z kontrastem
  4,39:1 przy wymaganych 4,5:1. Poprawka w `mobile.css`: `--text-muted: var(--text-secondary)`.
- **Dotyk:** przesunięcie wiersza w lewo archiwizuje z Undo (e2e 9 „archives a session with a swipe and brings it back
  with Undo”, `file_sessions` i `restore_sessions`). Ta sama akcja, Archive lub Restore, jest w menu wiersza „Session
  actions” (`SheetAction`) obok Open, Terminal, Rename i Mark unread, dla klawiatury i czytnika ekranu.
- **Granica błędu ekranu:** ekran, którego nie da się narysować, pokazuje „This screen stopped” z Back i Reload, a reszta
  aplikacji działa. Dowód: e2e 21 „keeps the app usable when a screen cannot draw what the computer sent”, bez
  `pageerror`.

## Czerwone i zielone przebiegi (Studio, `logs/`)

| Zmiana | Czerwony | Poprawka | Zielony |
|---|---|---|---|
| Prywatność sesji `--no-session` | `test-privacy-red.log` 18:58:34 (`mobile-ipc.test.ts`): 9 ×, 5 ✓ (14) | `mobile-ipc.ts`: `learnPrivate`, `scrub`, `mayKeep`, odmowy z powodem | `test-privacy-green.log` 18:58:41: 14/14 |
| Pusta strona `mobile.html` | `e2e-diag-4.log` 19:14:45: wszystkie żądania 200, puste `body`, a na starcie 13 skryptów okna i jego `main.tsx` | top-level `await` w `mobile-main.tsx` zastąpiony przez `boot()`; wtedy też osobny build strony (dziś zbędny, patrz „Zmiany we wspólnych plikach” pkt 1) | `e2e-mobile-5.log` 19:22:07: 7/7 |
| Granica błędu ekranu (TDD) i test skrótów | `e2e-mobile-8.log` 19:32:11: 3 × (granica, skróty, długie naciśnięcie), 17 ✓. Build strony mobile skończył się wtedy błędem, więc e2e szły na poprzednim `dist` bez `ScreenBoundary` | `ScreenBoundary` w `mobile-app.tsx`, naprawiony build; w teście skrótów oczekiwany adres Home to `/mobile.html` bez hasha | `e2e-mobile-10.log` 19:38:22: 19 ✓, został 1 × (długie naciśnięcie) |
| Długie naciśnięcie w terminalu | `e2e-mobile-10.log` i `e2e-mobile-12.log` (19:44:03): 1 ×; `e2e-diag-10.log` 19:39:20: `DURING 1`, `AFTER 0`, klik w tło menu po 687 ms | nasłuch w fazie capture (xterm zatrzymuje zdarzenia), połknięcie kliknięcia przy podniesieniu palca (400 ms, 16 px), pole wklejania przy pustym schowku | `e2e-mobile-13.log` 19:44:58: 1/1 |
| Zgodność z hostem Fable | stary klient na fałszywym hoście z tabelą z `api.rs`: `test-red-hostcontract.log` 19:59:44: 7 × w 2 plikach, 20 ✓ (27); `e2e-red-hostcontract.log` 20:00:33: 3 × (testy 1, 3 i 19), 18 ✓ | `offers`, `need`, `DIAGNOSTICS`, `bye`, `sessions`, `uploadInPieces`, `uploading/…`, lista „Not offered” | `test-mobile-7.log` 55/55; `e2e-mobile-14.log` 21/21; `e2e-mobile-15.log` 42/42 |

Bez czerwonego przebiegu, jako regresje zachowania, które już działało: e2e 22 (przeciąganie, `e2e-drop-1.log`) i e2e 23
(„Use last project”, `e2e-lastproject-2.log`).

## Bramka i regresje

| Krok | Kopia 20:01 | Kopia 20:25 (z `vite.config.ts` rodzica) |
|---|---|---|
| `bunx oxfmt --check src/mobile* e2e/mobile*` | `fmt-13.log`: OK | `fmt-15.log` 20:28:37: OK, 40 plików |
| `bunx tsc --noEmit -p tsconfig.json` (całe `ade/web`) | `typecheck-13.log`: pusty wynik, bez błędów | `typecheck-15.log` 20:28:43: exit 1, 8 błędów, **0 w plikach mobile**. Wszystkie w cudzych, niedokończonych plikach `src/environment-handoff-model.test.ts` (4) i `src/environment-handoff.test.tsx` (4): brak modułu `./environment-handoff-model` i eksportów `HandoffNotice`, `HandoffPanel`, `HandoffActions`. Nie poprawiam ich, bo są poza zakresem pasa. |
| `bunx oxlint src/mobile* e2e/mobile*` | `lint-13.log`: 0/0, 39 plików | `lint-15.log` 20:28:38: 0/0, 39 plików |
| `bunx vitest run src/mobile` | `test-mobile-7.log`: 10 plików, 55/55 | `test-mobile-8.log` 20:25:07: 10 plików, 55/55 |
| `bunx vitest list` | — | `vitest-list-1.log`: 1819 testów, 0 z `e2e/` |
| `vite build` z `input: {main, mobile}` | `build-combined-2.log`: scratch config z tymi kluczami, `errors: []` | `build-real-1.log` 20:25:10 z prawdziwym `vite.config.ts`: exit 0, `errors: []` |
| `playwright test -c e2e/mobile.config.ts` | `e2e-mobile-14.log` 21/21; `e2e-mobile-15.log` 42/42 | `e2e-mobile-16.log` 20:25:42: 22/22; `e2e-mobile-17.log` 20:30:08: 46/46 z `--repeat-each=2` |
| główny `playwright.config.ts` na `e2e/mobile.e2e.ts` | — | `e2e-main-skip-2.log` 20:30:11: 23 skipped, bez przeglądarki |

Izolacja:
- `e2e/mobile.config.ts` ustawia `testMatch: "mobile*.e2e.ts"`, `workers: 1` i projekt `mobile` z `mobileDevice: true`
  (Pixel 7, headless, `serviceWorkers: "allow"`, `outputDir: ../test-results/mobile`).
- Plik testów i fikstura `host` mają `test.skip(!mobileDevice)`, więc główny config ich nie uruchamia.
- Domyślny wzorzec vitest (`*.{test,spec}.*`) nie obejmuje `*.e2e.ts`.

## Sumy kontrolne (sha256, pierwsze 16 znaków)

Źródła, identyczne lokalnie i na Studio (porównanie `shasum -a 256` 49 plików; `e2e/mobile.e2e.ts` porównany ponownie po
dodaniu testów 22 i 23):

```
bf7c992fbe21e2a9 mobile.html
88dd6cbb337b07e2 public/mobile-icon-180.png
95bdd19ef7e94d6b public/mobile-icon-192.png
8b15ad715df2fc83 public/mobile-icon-512.png
bfe7ee839c2c6fed public/mobile-icon-maskable-512.png
5e0791c9f5b27774 public/mobile-icon-maskable.svg
0e3601c8606b7658 public/mobile-icon.svg
d192db81f84e89a9 public/mobile-sw.js
19297c44898acf4e public/mobile.webmanifest
fb26223800e16ba2 src/mobile-app.tsx
6550d230796137ed src/mobile-crash.ts
a9907bea10b79be3 src/mobile-home.tsx
e714da80c2e40978 src/mobile-ipc.ts
32b09c68fa291a9b src/mobile-keys.ts
c031dddd04af942c src/mobile-main.tsx
949474aed6650ef3 src/mobile-offline.ts
805b8fa660fc0630 src/mobile-pair.tsx
c652472afb45fbb9 src/mobile-pairing.ts
3759d75b7d802e8a src/mobile-prefs.ts
1173cdafc17a1a86 src/mobile-prs.tsx
bb0d4308767211d9 src/mobile-routes.ts
8e5376ef667d27e5 src/mobile-runtime.ts
98d937cc56f9c258 src/mobile-session.tsx
c479e6fc04e1fc64 src/mobile-settings.tsx
0892bd9556b6035d src/mobile-share.tsx
044f2eb703111a55 src/mobile-store.ts
90527ccdcb7aa824 src/mobile-terminal-text.ts
72f4738ca34088ca src/mobile-terminal.tsx
fd75a4f5919e7308 src/mobile-transport.ts
d85d5f1781d41aa2 src/mobile-ui.tsx
4c62cc1c5d6daa66 src/mobile-usage.tsx
c446d201e3450fb8 src/mobile-widget-view.tsx
b520d42c409064be src/mobile-widgets.ts
c43ae63467db955c src/mobile.css
e8b8045f606f1eaf src/mobile-crash.test.ts
b8ef30245b41fee6 src/mobile-ipc.test.ts
71337d0c2efc2a18 src/mobile-keys.test.ts
16e881543c1c95d0 src/mobile-offline.test.ts
2727ffe113ea3a75 src/mobile-pairing.test.ts
5ef8db81183891d5 src/mobile-prefs.test.ts
a6c0f5901cbf1f6b src/mobile-routes.test.ts
ae057f4a938d851a src/mobile-terminal-text.test.ts
8c1b534e2f4e4ca7 src/mobile-transport.test.ts
197e6bcac93b7c11 src/mobile-widgets.test.ts
905e7fe9655fa253 e2e/mobile-fixtures.ts
d716c4a6be420e13 e2e/mobile-host.ts
e68b2cece9dcce41 e2e/mobile-icons.ts
67e687596aadc6d8 e2e/mobile.config.ts
e878656c90282ac9 e2e/mobile.e2e.ts
```

Build sprawdzony przez `e2e-mobile-16` i `-17` (`dist/` z `build-real-1.log`, 781 plików w `assets/`):

```
3b5b179942f5e6df mobile.html
8a1f931a7edab365 assets/mobile-gM0Mc2uM.js
f24dd4bc3d580559 assets/mobile-app-BVfKfjG-.js
6443669769fffbd6 assets/mobile-prs-XuAjZ3XV.js
33b55f6d4101b17e assets/mobile-settings-CX9UQZvX.js
89a2917c8b0e510b assets/mobile-terminal-EwPCBPCd.js
7519ec9744bfe8df assets/mobile-ui-ghDKVsvG.js
720b8d50fb05314e assets/mobile-usage-BDd1rUrI.js
```

Ikony PNG wygenerował `bun e2e/mobile-icons.ts` z `mobile-icon.svg` i `mobile-icon-maskable.svg` przez Chromium headless
(`logs/icons-1.log`, 19:26:22). Ikon Iconly Pro nie ma w kopii na Studio ani w plikach pasa.

## Uczciwe luki (zbiorczo)

1. Host nie oferuje terminali (`terminal:operate`, `term_*`). MOB-05 w części terminala wymaga decyzji rodzica i Fable.
2. Host nie oferuje widżetów (`widgets_*`, zdarzenie `widgets`), a CLI nie ma narzędzia modelu `widget_set`/`list`/
   `delete`. MOB-07 i część MOB-08 czekają na host i CLI.
3. Host nie oferuje `providers_view`, `worktree_jobs` ani `session_save_memory`; klient pokazuje je jako niedostępne.
4. `page.rs` nie serwuje `/pdf/*`, więc podgląd PDF na telefonie nie zadziała.
5. Brak widżetów systemowych iOS i Androida oraz Material You i Material You Layout: web nie ma do nich dostępu.
6. Share Target tylko w zainstalowanej PWA na Androidzie. Service worker, praca offline i schowek tylko na HTTPS lub
   loopback.
7. Read aloud w tle zależy od przeglądarki (iOS go zatrzymuje).
8. Jeden komputer na adres (origin): `Cmd+Shift+H` tylko to wyjaśnia. Przeglądarka może zajmować `Cmd+1`–`9`.
9. Upload wznawia się w obrębie pliku, bez wysyłania w tle przy zamkniętej aplikacji.
10. „Work on PR” nie przełącza worktree na gałąź PR. Ponowne uruchomienie CI zostaje na komputerze. Brak e2e ekranu
    szczegółów PR, bo fałszywy host nie ma `forge_item`.
11. Placement widżetów na Home jest per urządzenie i komputer, bez synchronizacji między urządzeniami.
12. Załączniki sesji prywatnej tylko z funkcją hosta `private-attachments`, której host dziś nie ma; zgodnie z tym klient
    ich nie wysyła.
13. Kolejka offline tylko dla sesji, o których urządzenie wie, że nie są prywatne. Nowa sesja zaczęta offline nie
    powstaje: `start_session` wymaga połączenia.
14. Prawdziwy TLS i własne CA nie są sprawdzone end-to-end, tylko jednostkowo z atrapą `fetch`. Przeciąganie z innej
    aplikacji sprawdza e2e 22 zdarzeniami syntetycznymi, nie prawdziwym przeciąganiem między aplikacjami.
15. `tsc` całego `ade/web` w bieżącym drzewie wspólnym kończy się dziś 8 błędami w cudzych plikach `environment-handoff*`
    (0 w plikach mobile). Bramka CI całego `ade/web` przejdzie dopiero po ich dokończeniu.

## Klient mobilny i terminal po integracji

- Wiersze: MOB-05, MOB-07, MOB-08
- Data: 2026-12-20, Mac Studio, Chromium headless 1260, emulacja Pixel 7.
- Rewizja: źródła nav19 z poprawkami klienta terminala przed nav20, HEAD `0f671972cccd99a23e75447e19194781da4b5e05`.
- Test: [Scenariusze mobilne](../../ade/web/e2e/mobile.e2e.ts), [symulowany host](../../ade/web/e2e/mobile-host.ts) i [regresja rozdzielenia metod](../../ade/web/src/mobile-terminal-host.test.ts).
- Wynik: `nav19-mob-d.log` 162/162 prób jednostkowych. W pierwszej pełnej próbie przeglądarkowej 19/23. Po rozwinięciu kompozytora przed wpisywaniem i rozdzieleniu odmowy dostępu od braku obsługi terminala 24/24 w 33,2 s (`nav19-mob-e.log`). Testy obejmują długie naciśnięcie, wklejanie, kopiowanie tekstu, klawisze, zapis offline, wznowienie załącznika, prywatność sesji i widżety.

Klient używa sześciu metod `terminal_*` i osobnego strumienia wyjścia. Wywołania okna `term_*` nie przechodzą przez mobilny most. Próba wykazała zgodność z symulowanym hostem, nie potwierdza jeszcze całej ścieżki z natywnym terminalem na hoście ani zachowania fizycznych urządzeń.
