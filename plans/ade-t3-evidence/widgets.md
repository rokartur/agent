# Widżety Home: narzędzia agenta, synchronizacja i karta w rozmowie (MOB-07, MOB-08)

- **Wiersze tabeli głównej:** MOB-07 i MOB-08 (`plans/ade-t3-parity.md`).
- **Autor pasa:** podagent implementacyjny „widżety” (MOB-07/08) wątku rodzica „Ade 1:1 z T3 Code”.
  - Host dostępu klientów (`ade/tauri/src/client_access/`) i serwer MCP dla aplikacji (`ade/tauri/src/external_mcp/`)
    mają własnych właścicieli. Ten pas dołącza do nich przez uzgodnione szwy i nie zmienia ich plików.
  - Ekrany urządzenia (`ade/web/src/mobile*`) są pasa „mobile”. Ten pas zmienia w nich tylko części o widżetach.
- **Wzorzec:** T3 Code v0.1.18-nightly 6517 (`/tmp/ade-t3-6517.S7fUck/t3`):
  - kontrakt: `packages/contracts/src/homeWidget.ts`;
  - reguły serwera: `apps/server/src/homeWidgets.ts`;
  - narzędzia agenta: `apps/server/src/mcp/toolkits/homeWidgets/{tools,handlers}.ts`;
  - flaga: `packages/shared/src/FeatureFlags.ts` (`home_widgets`);
  - wiersz rozmowy: `apps/web/src/session-logic.ts` (`homeWidgetIdFromToolItem`) oraz
    `apps/web/src/components/chat/{TimelineAssistantRows,MessagesTimeline}.tsx`;
  - dokumentacja: `docs/user/home-screen-widgets.md`.
  
  Aplikacja mobilna 6517 mówi tylko „Home Screen widgets aren't supported in this app.”
  (`apps/mobile/src/features/threads/ThreadFeed.tsx`). Zachowanie urządzenia pochodzi więc z nowszej aplikacji
  `apps/mobile-nitro` w tym samym checkoucie:
  - `src/features/thread/HomeWidgetCard.tsx`;
  - `src/features/settings/HomeWidgetsScreen.tsx`;
  - `src/widgets/homeWidgets.ts`;
  - `src/widgets/homeWidgetsRuntime.ts`.
- **Data:** 2026-12-20.
- **Rewizja:** HEAD `5361bbe1` plus niezatwierdzone drzewo robocze, wspólne z równoległymi sesjami. Pliki pasa mają sumy
  z sekcji „Sumy kontrolne”. Są bajt w bajt te same lokalnie i w kopii na Studio (porównanie o 21:55).
- **Pomiary:** wyłącznie na Studio, w `/tmp/ade-t3-6517-widgets-S7fUck/`, z logami w `/tmp/ade-t3-6517-widgets-S7fUck/logs/`.
  Godziny to czas lokalny.
  - Rust 1.100.1 (`RUSTUP_TOOLCHAIN=1.100.1`, `CARGO_BUILD_JOBS=2`), clippy 0.1.100.
  - Bun 1.5.0, Vite 8.4.2, React 19.3.1, TypeScript 7.0.2, vitest 5.1.2, oxlint 1.97.0, oxfmt 0.82.0.
  - Playwright 1.66.0 z Chromium headless shell 1260 z cache Playwright na Studio (`MOBILE_E2E_CHROMIUM`). Rewizji 1259,
    której chce Playwright, Studio nie ma, a pas nie instaluje nic do wspólnego cache.
- **Bez całego `ade-tauri`:** pas nie buduje aplikacji ani CEF. Moduł `ade/tauri/src/widgets*` kompiluje i testuje osobna
  skrzynka testowa (harness) na Studio, `/tmp/ade-t3-6517-widgets-S7fUck/harness`.
  - Dowiązania symboliczne wskazują w niej na te same pliki źródłowe.
  - Atrapy szwów `client_access`, `tauri::{AppHandle, Manager}` i `ade_core::store` mają kształt uzgodniony z ich
    właścicielami.
  
  Pełną kompilację, bindings i CEF robi rodzic.
- **Dane:** wyłącznie fałszywe: sklepy w katalogach tymczasowych testów, sesje „Release notes” (`session-alpha`) i inne
  sesje fałszywego hosta e2e. Bez HOME użytkownika i bez prawdziwych tokenów.

## Zasada

Jeden plik, `~/.agents/widgets.json` (wersja 1, prawa 0600, zapis pod blokadą `widgets.json.lock`), i trzy wejścia:

| Wejście | T3 Code 6517 | Agent | Kod |
|---|---|---|---|
| Model w sesji CLI | `t3_widget_set`, `t3_widget_list`, `t3_widget_delete` | `WidgetSet`, `WidgetList`, `WidgetDelete`: tylko sesja główna (`root_only`), tylko z flagą, nigdy w sesji prywatnej | `cli/src/tools/widgets.rs` |
| Aplikacja spoza Agenta (MCP) | ten sam toolkit | `agent_widget_set`, `agent_widget_list`, `agent_widget_delete` z `external_mcp`, tylko z flagą; tylko przyciski z linkiem, tylko własne widżety | `ade/tauri/src/widgets/mcp.rs`, `methods.rs` |
| Sparowane urządzenie | `rpc.ts` `homeWidgets`, aplikacja nitro | metody dostępu klientów: `widgets_list` (read), `widget_apply_edits` (operate), `widget_delete` (operate), zdarzenie `widgets` (read) | `ade/tauri/src/widgets/{device,methods,store}.rs` |

- **Architektura** zgodna z ADR 0008 i ADR 0009:
  - rdzeń w Rust, strona w Chromium;
  - urządzenie mówi tylko przez dostęp klientów;
  - metody dochodzą przez `client_access::extend(app, Arc<dyn Methods>)`, a nie przez `invoke_handler` Tauri. Pas nie
    dodaje komend Tauri, więc bindings się nie zmieniają.
- **Bez T3 Connect** i bez uprawnień z samej treści wiadomości.
- **Dwie implementacje sklepu:** CLI i aplikacja to osobne skrzynki, więc format i reguły zapisu są w dwóch miejscach:
  `cli/src/tools/widgets.rs` i `ade/tauri/src/widgets/store.rs`. Obie trzymają reguły T3 i tę samą blokadę. Testy obu
  sprawdzają m.in.:
  - wersję 1; sklepu nowszego ani zepsutego nie nadpisują;
  - limit 50 widżetów i 1–12 elementów;
  - długości liczone w jednostkach UTF-16 i przycinanie białych znaków jak w JavaScripcie;
  - `updatedAt`, który przy każdej zmianie rośnie co najmniej o 1 ms.
- **Zmiany na urządzeniach:**
  - zapis przez metodę urządzenia albo aplikacji wysyła `client_access::emit(app, "widgets", {})`;
  - zapis CLI (inny proces) zauważa wątek `widgets`, który co sekundę sprawdza czas i rozmiar pliku;
  - `emit` (szew właściciela) scala zdarzenia o tej samej nazwie i wysyła je tylko strumieniom urządzeń z zakresem
    `read`;
  - urządzenie na `widgets` odświeża listę.

### Prywatność i autoryzacja (wszystko po stronie Rust)

- **Sesja prywatna** (`--no-session`):
  - `system_and_tools()` nie podaje modelowi schematów trzech narzędzi;
  - `run_tool` ich nie wykonuje („A private session (--no-session) has no Home Screen widgets.”);
  - przycisk „Add to Home” na urządzeniu znika dla widżetu sesji prywatnej, a jego tapnięcia zostają w pamięci strony.
- **Flaga** `AGENT_FEATURE_FLAGS=home_widgets`, czytana jak `FeatureFlags.ts`: lista po przecinku, wygrywa ostatni
  wpis, wartości `true|yes|on|y|1`. Bez niej:
  - CLI nie oferuje narzędzi, a wywołane mówią, jak je włączyć;
  - aplikacje spoza Agenta nie mają metod `widget_set`, `widgets_list` ani `widget_delete`.
  
  Urządzenia zawsze mają swoje trzy metody: bez flagi lista jest po prostu pusta albo ma widżety sprzed wyłączenia.
- **Urządzenie** (`Caller::kind() == ""`):
  - widzi widżet bez sesji albo widżet sesji, którą dostęp klientów mu udostępnia (`Caller::shared`). Nie istnieje
    osobne nadanie per aplikacja: widoczność równa się widoczności sesji w dostępie klientów, co potwierdził właściciel;
  - identyfikator sesji CLI nigdy nie wychodzi: zastępuje go id sesji okna albo nic;
  - `clientId` (kto ustawił widżet) nie wychodzi nigdy;
  - tapnąć i usunąć może tylko widżet, który widzi;
  - tapnięcia działają tylko na listach z `toggleable` i na licznikach, jak `applyPhoneEdits` w T3.
- **Aplikacja** (`Caller::kind() == "agent"`):
  - tworzy tylko widżety bez sesji, z przyciskami otwierającymi stronę `https`;
  - zastępuje i usuwa tylko własne widżety, po `clientId` z bramki, nigdy z parametrów;
  - schematy nie mówią o sesjach ani wątkach. Test: `nothing_offered_to_an_app_speaks_of_a_session_of_its_own`;
  - błędy: 400 → `invalid_request`, 403 → `capability_denied`, 409 → `conflict` (mapowanie po stronie `external_mcp`).
- **Przycisk z poleceniem** (`prompt`), jak w T3, wymaga sesji. Agent dokłada regułę bezpieczeństwa: tekst nie może
  - zaczynać się od `!` (powłoka),
  - zaczynać się od `/` z następującym nie-białym znakiem (komenda),
  - ani zawierać znaków sterujących poza `\n` i `\t`.
  
  Przycisk widżetu nie uruchomi więc niczego poza zwykłą wiadomością w sesji, a na urządzeniu wysyła ją dopiero po
  potwierdzeniu („Send to the session?”).

## Dowody wierszy

### MOB-07: widżety agenta i karta widżetu w rozmowie

- **Wiersz:** MOB-07.
- **Wynik:** spełniony w kodzie pasa. W aplikacji działa po scaleniu diffu integracyjnego (niżej). Do tego czasu stan
  wiersza zostaje „do sprawdzenia”. Zmianę stanu zostawiam rodzicowi.
  - **Narzędzia:**
    - CLI: `WidgetSet`, `WidgetList` i `WidgetDelete` z elementami T3 (`text`, `gauge`, `list`, `row`, `button`,
      `counter`) i limitami T3;
    - aplikacje: `agent_widget_set`, `agent_widget_list` i `agent_widget_delete`. Odpowiedź na wyszukiwanie narzędzia
      `agent_widget_set` ma 4870 B przy granicy testu 6000 B (`SEARCH_BYTES` w `external_mcp`: 8000).
    
    `WidgetSet` bez `id` tworzy widżet, z `id` zastępuje tytuł i elementy. Widżet wskazuje sesję, która zapisała go
    ostatnio. Odpowiedź mówi modelowi, gdzie użytkownik go znajdzie.
  - **Karta w rozmowie** (jak `homeWidgetIdFromToolItem` w T3) powstaje z wywołania `WidgetSet` albo
    `agent_widget_set` ukończonego bez błędu, którego odpowiedź ma `widget.id` (przycięty, 1–200 znaków).
    - Na komputerze karta mówi „Home Screen widget: {tytuł}” i gdzie go dodać (`widgets-card.tsx`).
    - Na urządzeniu jest kartą `HomeWidgetCard` z nitro (`ThreadWidgetCard`): pierwsze 5 elementów, listy do 4 pozycji,
      „Add to Home” / „On Home · Remove”, stany „Loading widget…”, „This widget was deleted.” i „This widget couldn't
      load…”.
    - Karta jest wynikiem, nie pracą (`isResult`), więc zostaje w zwiniętej turze i w każdym trybie wywołań.
  - **Edge case wiersza** (nadpisanie przed dotarciem tapnięć): tapnięcie stosuje się tylko do elementu, który zachował
    tekst, etykietę i pozycję. Element, którego urządzenie nie umie odczytać, zachowuje miejsce, więc pozycje się nie
    przesuwają.
- **Test** (logi w `/tmp/ade-t3-6517-widgets-S7fUck/logs/`):
  - **CLI, `cli/src/tools/widgets.rs`:** 14 testów, m.in.:
    - `set_creates_a_widget_that_list_returns_and_set_replaces`;
    - `content_follows_t3_codes_limits`;
    - `lengths_and_trimming_match_javascript`;
    - `fifty_widgets_is_the_limit`;
    - `a_prompt_button_needs_a_session_to_send_to`;
    - `what_a_newer_agent_wrote_survives_and_list_skips_what_it_cannot_draw`;
    - `the_store_is_private_to_the_user`;
    - `the_flag_list_reads_like_t3_codes`;
    - `widgets_are_off_without_the_flag_and_in_a_private_session`.
    
    Do tego `tools::tests::widgets_are_offered_only_behind_their_flag` i
    `agent::tests::a_private_session_neither_offers_nor_runs_the_widget_tools`. Logi:
    - `cli-red.log`: 3 passed, 14 failed;
    - `cli-green.log`: 18 passed, z `every_built_in_tool_states_its_facts` i `asks_matches_request_for`;
    - pełny przebieg `cli-test-all.log`: wszystkie 16 testów widżetów ok.
  - **Moduł aplikacji (harness):** 30 testów, w tym:
    - reguły sklepu;
    - kto co widzi, w `methods.rs`: `an_app_lists_what_it_may_see_and_what_it_can_draw`,
      `a_device_taps_only_widgets_it_may_see`;
    - schematy MCP: `every_schema_is_closed_and_names_what_it_requires`,
      `an_app_is_offered_only_buttons_that_open_a_page`, `the_set_tool_fits_one_tool_search_answer`;
    - szew, w `glue.rs`: `register_reads_the_flag_and_tells_devices_of_an_agents_change`, `external_mcp_gets_three_tools`.
    
    Czerwone, potem zielone:
    - sklep: `harness-red` 0/12 → `harness-store-green` 12;
    - `methods`: `harness-methods-red` 0/8 → `harness-methods-green` 20;
    - MCP: `harness-mcp-red` 1/3 → `harness-mcp-green` 24;
    - `changed`: `harness-changed-red` 0/1 → `harness-changed-green` 24;
    - szew: `harness-glue-red` 1/4 → `harness-glue-green` 29.
    
    Końcowy `final-harness.log` (21:59): 30 passed, `cargo clippy --all-targets --locked -- -D warnings` exit 0,
    `cargo fmt --check` exit 0, `rustfmt --check` źródeł z `ade/rustfmt.toml` exit 0.
  - **Web:**
    - `widgets-call.test.ts`: „comes from a finished WidgetSet or agent_widget_set call…”, „comes from nothing else”;
    - `widgets-card.test.tsx`: „on the computer says where the widget goes”, „on a paired device is the device's own
      card”. Czerwone `web-card-red` 3/4 → `web-card-green` 4/4. Przeniesienie parsera do `widgets-call.ts` bez zmiany
      zachowania: `integ-split-vitest` 4/4;
    - po diffie: `transcript-model.test.ts` „a folded turn and every mode keep the card of a Home Screen widget the agent
      set (MOB-07)”. Czerwone `integ-red-vitest`: 1 failed, 24 passed → zielone `integ-green-vitest`: 94/94.
  - **E2E po diffie,** z fałszywym hostem, w którym `session-alpha` ma ukończone `WidgetSet`:
    - „keeps a widget's taps while offline and sends them once back”: karta w rozmowie jest podglądem bez pól wyboru, a
      tapnięcia offline idą na Home;
    - „places a session's widget on Home, and skips it once the computer deletes it”: po usunięciu karta mówi „This
      widget was deleted.”;
    - axe na ekranie sesji z kartą.
    
    Czerwone `integ-red-e2e`: 2 failed → zielone `integ-green-e2e-widget`: 3 passed, `final-integ-e2e`: 23 passed.
- **Kroki:**
  - CLI: `cargo test --locked -- widget`;
  - harness: `cargo test --locked` w `harness/`;
  - web: `bunx vitest run src/widgets-call src/widgets-card src/transcript-model`;
  - e2e: `bunx vite build`, potem `MOBILE_E2E_CHROMIUM=… bunx playwright test --config e2e/mobile.config.ts -g "widget|axe"`.
- **Luki:** w sekcji „Odstępstwa od T3 i luki”.

### MOB-08: umieszczanie, usuwanie i synchronizacja widżetów, Subscription usage

- **Wiersz:** MOB-08.
- **Wynik:** spełniony w kodzie pasa. W aplikacji działa po scaleniu diffu, jak MOB-07.
  - **Settings → Widgets** jak `HomeWidgetsScreen` z nitro:
    - podpowiedź „Ask an agent for a widget, such as “a widget with my open PRs”…”;
    - wiersz z tytułem i streszczeniem (`widgetSummary`): elementy przez „ · ”, pozycje listy przez „, ”, licznik jako
      „etykieta wartość”;
    - akcje: otwarcie sesji, „Add to Home”;
    - „Delete”: nieaktywne bez zakresu `operate`, z potwierdzeniem „Delete widget?” i błędem „Could not delete widget”.
  - **Home:** karty z tapnięciami, przesuwaniem i „Remove … from Home”. Subscription usage z `usage_limits` bez zmian
    pasa „mobile”.
  - **Synchronizacja** jak przebieg `homeWidgetsRuntime.ts`:
    - tapnięcie pokazuje się od razu i czeka na urządzeniu, także po przeładowaniu i offline;
    - wysyłka (`widget_apply_edits`) zapamiętuje wersję z odpowiedzi;
    - tapnięcie znika dopiero, gdy świeża lista z komputera (o tej lub nowszej wersji) je pokazuje albo gdy jego elementu
      już nie ma;
    - po nieudanej wysyłce przebieg wysyła je ponownie. Wartości są bezwzględne, więc powtórka nic nie psuje;
    - usunięcie widżetu z aktualnej listy zrzuca jego tapnięcia;
    - widżet usunięty na komputerze znika z Home, gdy aktualna lista to potwierdzi.
  - **Usuwanie i zmiany** dochodzą do każdego urządzenia zdarzeniem `widgets`. Test szwu:
    `a_device_sees_what_the_gate_shares_and_its_changes_reach_every_device`.
- **Test:**
  - `mobile-widgets.test.ts`, 7 testów, czerwone `web-model-red` 5/7 → zielone `web-model-green` 7/7:
    - „counts a tap as waiting until the widget shows it…”;
    - „settles a widget's taps as T3's sync pass does”;
    - „keeps the last tap per item and counter, by its place”;
    - „says what a widget holds in one line”;
    - przypadek listy bez `toggleable` w teście stosowania tapnięć;
  - e2e „keeps a widget's taps while offline and sends them once back”: każda wysyłka ma
    `[{element:1,item:0,text:"Changelog",done:true}]`, a host kończy z „Changelog” odhaczonym;
  - e2e „places a session's widget on Home…”;
  - pełny zestaw mobile bez diffu `final-e2e` i z diffem `final-integ-e2e`: po 23/23;
  - harness: `an_app_sets_widgets_under_its_own_pairing`.
- **Luki:** w sekcji „Odstępstwa od T3 i luki”.

## Integracja (diff do scalenia)

- **Plik:** `/tmp/ade-t3-6517.S7fUck/widgets-integration.diff` (lokalnie, poza repo), sha256 `983beb0cf7f4453a…`,
  10 plików, 417 linii.
  - `/tmp/ade-t3-6517.S7fUck/widgets-integration.py` (sha256 `d406073a502bda2e…`) tworzy go od nowa z żywego drzewa:
    `python3 widgets-integration.py <repo> <katalog roboczy> <wyjście>`.
  - Każda kotwica musi wystąpić dokładnie raz. Inne sesje zmieniają te same pliki, więc gdy hunk przestanie pasować,
    wystarczy uruchomić go ponownie.
  - O 22:03 `git apply --check` przechodzi na lokalnym drzewie, a pliki pasa mają wtedy nadal sumy z „Sumy kontrolne”.
- **Treść:**
  - `ade/tauri/src/main.rs`: `mod widgets;` oraz w `setup`, w `if bench.is_none()` przed `client_access::start(&handle)`:
    `if let Err(error) = widgets::register(&handle) { eprintln!("ade: {}", ade_core::log::redact(&error)); }`;
  - `ade/web/src/transcript-model.ts`: `isResult` uznaje też `widgetOfCall(call) !== null`. Test w
    `transcript-model.test.ts`;
  - `ade/web/src/thread-view.tsx`, przypadek `tools`: po `PageCard` karta `WidgetCallCard`;
  - `ade/web/src/mobile-app.tsx`: `<WidgetCardOnDevice value={ThreadWidgetCard}>` wokół `<App />`;
  - `ade/web/src/mobile-session.tsx`, `mobile-widget-view.tsx`, `mobile.css`: zniknięcie `SessionWidgets` (karty nad
    rozmową) razem z jego CSS. `WidgetCard` zostaje tylko kartą Home;
  - `ade/web/e2e/mobile-host.ts`, `mobile.e2e.ts`: rekord `WidgetSet` w `session-alpha` i testy karty w rozmowie.
- **Kolejność scalenia:**
  1. Szew `client_access` właściciela: `extend`, `emit`, `Methods::{rows, events, call}`, `Caller::{client, kind,
     shared}`, `Kinds`, `Failure`.
  2. `mod widgets;` w tym samym scaleniu co `mod external_mcp;`. `external_mcp/tools.rs` używa
     `crate::widgets::mcp`, a samo `widgets::mcp` bez `external_mcp` to martwy kod, którego `-D warnings` nie przepuści.
  3. Hunki web razem. Montaż karty w rozmowie bez usunięcia `SessionWidgets` pokazałby widżet dwa razy.
- **Celowo poza diffem:**
  - `external_mcp/tools.rs` (właściciel już dodał trzy narzędzia, w kolejności list, set, delete);
  - bindings (nowych komend Tauri nie ma);
  - test `a_method_outside_the_table_does_not_exist` w `client_access/api_tests.rs`. Jego `Lab` nie rejestruje
    rozszerzeń, więc `widgets_list` i `widget_apply_edits` zostają tam metodami nieistniejącymi, co potwierdził właściciel.
- **Sprawdzone na kopii Studio z nałożonym diffem** (`final-integ-*`, 21:57–21:58; potem diff zdjęty `git apply -R`):
  - oxfmt i oxlint czyste (0 ostrzeżeń, 0 błędów);
  - `vite build` ok;
  - e2e mobile 23/23 (40,2 s);
  - vitest całości: 2407 passed, 5 failed, 2 skipped. Wszystkie 5 porażek występuje identycznie bez diffu (niżej);
  - tsc: 1 błąd w cudzym `src/diff-request.test.ts`.
  
  `main.rs` sprawdza tylko `git apply` i harness funkcji `register`. Kompilację aplikacji robi rodzic.

## Przebieg sprawdzeń końcowych

| Log | Co | Wynik |
|---|---|---|
| `cli-fmt.log` | `cargo fmt --check` | exit 0 |
| `cli-clippy.log` | `cargo clippy --all-targets --locked -- -D warnings` | exit 0 |
| `cli-test-all.log` | `cargo test --locked --no-fail-fast` | bin: 986 passed, 2 failed (`tailnet`, cudze, niżej), 4 ignored; `tests/acp.rs` 124/124; `tests/service.rs` 6/6 |
| `final-harness.log` | harness: test, clippy, fmt, rustfmt | 30/30, exit 0 ×3 |
| `final-oxfmt.log`, `final-oxlint.log` | 11 plików web pasa | czyste |
| `final-vitest.log` | `src/mobile- src/widgets-call src/widgets-card src/transcript-model src/page-view` | 15 plików, 93/93 |
| `final-build.log`, `final-e2e.log` | build i e2e mobile bez diffu | ok, 23/23 (54,1 s) |
| `final-integ-*.log` | to samo z diffem | jak w „Integracja” |
| `parity-check.log` | `python3 ade/scripts/parity.py` | 928 wierszy, 1877 kluczy, 1 błąd: nieaktualne podsumowanie stanów (blok rodzica) |
| `parity-widgets.log` | klucze widżetów | 9 kluczy, żaden nieprzypisany |
| `parity-check-2.log` | `parity.py` z tym plikiem dowodów i nowszym `plans/` (22:03) | 16 błędów, żaden o MOB-07, MOB-08 ani kluczach widżetów: PLG-09, CHAT-52, DIFF-05, FILE-14 wskazują pliki nowsze niż kopia kodu z 21:52, plus nieaktualne liczności i podsumowanie (bloki rodzica) |

Wcześniejsze kroki z czerwonymi testami są w sekcjach wierszy. Kolejne naprawy:
- `harness-clippy-fmt.log`: różnice rustfmt w `methods.rs` i innych, clippy `type_complexity` w atrapie harnessu;
- `harness-fmt-clippy-2.log`: rustfmt zastosowany, clippy exit 0, fmt exit 0 po skopiowaniu `ade/rustfmt.toml` do
  harnessu;
- `web-oxfmt.log`: 4 pliki do formatowania → `web-oxfmt-write.log` → `web-oxfmt-2.log` czyste.

`harness-mcp-stale-build.log` to fałszywa porażka: rsync zachował stare czasy plików i cargo użył zbudowanej atrapy. Od
tej pory `harness-test.sh` dotyka źródeł przed budową.

### Klucze parity

Wiersz MOB-07 ma wszystkie klucze, które `parity.py` czyta z kodu dla narzędzi widżetów, i `--unassigned` nie zwraca
żadnego:
- `tool:WidgetSet`, `tool:WidgetList`, `tool:WidgetDelete`;
- `toolparam:WidgetSet.id`, `toolparam:WidgetSet.title`, `toolparam:WidgetSet.elements`, `toolparam:WidgetDelete.id`;
- `env:AGENT_FEATURE_FLAGS`;
- `doc:cli/docs/tools.md#home-screen-widgets`.

Pola elementów (`elements[]` w `anyOf`) nie dają kluczy: `schema_paths` bierze z alternatyw tylko wartości `enum`/`const`
samego elementu.

## Porażki spoza pasa (bez związku z widżetami)

- **`tailnet::tests`:** `attach_by_prefix_and_reattach_by_pid_relay_the_same_running_session` i
  `interrupted_handoffs_do_not_publish_and_receipts_belong_only_to_the_sending_device`.
  - Druga sesja zmieniła `cli/src/tailnet.rs` o 21:50:58. Jego linia 1796 ma `"plugin_status"` dwa razy w
    `capabilities`, a test oczekuje listy bez niego.
  - Powtórka samego modułu (`cli-tailnet-rerun-2.log`): 18 passed, te same 2 failed.
  - Przed tą zmianą tylko druga z nich zawodziła pod obciążeniem i przechodziła sama (`cli-tailnet-rerun.log`).
- **Web, bez diffu i z diffem:**
  - `appearance-themes.test.ts`, `bundling.test.ts`, `diff-request.test.ts` (kompilacja), `internationalization.test.ts`
    (2), `sidebar.test.tsx`: sekcje porażek w `final-base-five.failures` i `final-integ-five.failures` są identyczne
    i nie wspominają widżetów;
  - wcześniej `thread.test.ts` (kompakcja): także bez diffu (`integ-base-thread-test.log`).
- **tsc tylko w cudzych plikach,** zmiennych wraz z ich pracą: `src/tab-content.tsx` (`web-tsc.log`),
  `e2e/desktop-frontend.e2e.ts` (`integ-tsc.log`, ten sam bez diffu: `integ-base-tsc.log`), `src/diff-request.test.ts`
  (`final-integ-tsc.log`).
- **parity:** nieaktualne podsumowanie stanów w `plans/ade-t3-parity.md` (blok rodzica, `--summary`).

## Odstępstwa od T3 i luki

1. **Brak widżetów systemowych iOS i Androida.** Aplikacja webowa ich nie ma. „Home” to ekran główny klienta
   mobilnego, a podpowiedź w Settings to mówi.
2. **Umieszczenie na Home jest zapisane na urządzeniu,** osobno dla każdego komputera, jak wybór widżetu w galerii
   systemu w T3. Synchronizują się treść i tapnięcia, nie układ Home.
3. **Karta w rozmowie na urządzeniu to podgląd,** jak `HomeWidgetCard` z nitro. Tapnięcia są na Home, a przyciski w
   podglądzie są tekstem.
4. **Przyciski `runTask`** są na urządzeniu nieaktywne, bo Agent nie ma zadań T3.
5. **Reguła tekstu przycisku `prompt`** (bez `!`, bez `/komenda`, bez znaków sterujących) jest dodatkiem Agenta. T3 jej
   nie ma.
6. **Widżety aplikacji spoza Agenta** mają tylko przyciski z linkiem, nie łączą się z sesją, a aplikacja zmienia
   tylko własne. W T3 narzędzia ma tylko agent w wątku.
7. **Powiązanie z sesją idzie przez id sesji agenta.** Po `cd` w CLI (nowe `agent_session`) albo w sesji, której okno
   nie zna, widżet traci link: zostaje widoczny, bez „Open the session”.
8. **Tapnięcie może pójść więcej niż raz,** dopóki lista z komputera go nie potwierdzi. To semantyka T3, a wartości są
   bezwzględne.
9. **Brak nadań per aplikacja:** widoczność widżetu równa się widoczności sesji w dostępie klientów. Sesja nieprywatna
   jest widoczna dla każdego sparowanego klienta z zakresem.
10. **Dwie implementacje formatu sklepu** (CLI i aplikacja). Zmiana formatu wymaga obu, a testy obu stron pilnują wersji
    i reguł.
11. **Plik `plans/ade-t3-evidence/mobile.md`** (pas „mobile”) opisuje w sekcjach MOB-07 i MOB-08 stan sprzed tego pasa
    („host i CLI nie”, `SessionWidgets` nad rozmową). Po scaleniu diffu aktualny jest ten plik. Pas nie zmienia
    cudzego pliku.
12. **Stan wierszy** zostaje „do sprawdzenia” do scalenia diffu i kompilacji aplikacji u rodzica.

## Sumy kontrolne

sha256 (pierwsze 16 znaków), linie, plik. Lokalnie i na Studio identyczne (21:55).

```
5b80a1a96fa90fc9 707 cli/src/tools/widgets.rs
0f251bc659849529 1086 cli/src/tools/mod.rs
f9e83c94176763cd 861 cli/src/tools/tools.json
c025cd4857597cde 400 cli/src/agent/tool_run.rs
2d72387a6d856b72 1460 cli/src/agent/mod.rs
3e808e778b8728a1 1888 cli/src/agent/tests.rs
a2f13588e5965b90 87 cli/docs/tools.md
0bb35731ad62c6e4 48 ade/tauri/src/widgets.rs
df9f00d5b30c3410 70 ade/tauri/src/widgets/device.rs
83e66c1cb838ab14 203 ade/tauri/src/widgets/mcp.rs
cc90ba53cb01d21a 327 ade/tauri/src/widgets/methods.rs
1320efa08f1a4908 774 ade/tauri/src/widgets/store.rs
baa7da24b774f57e 48 ade/web/src/widgets-call.ts
0b82749e5352e68e 43 ade/web/src/widgets-call.test.ts
a0a3bdcddd215d52 32 ade/web/src/widgets-card.tsx
758980e6d3a879aa 28 ade/web/src/widgets-card.test.tsx
9c6e3d1a4ec9d899 319 ade/web/src/mobile-widgets.ts
6100862e4423d5ca 229 ade/web/src/mobile-widgets.test.ts
b95eb06667436d8d 668 ade/web/src/mobile-widget-view.tsx
93f72ebe4c37b0be 707 ade/web/src/mobile-settings.tsx
0225c2de62e1cffb 1080 ade/web/src/mobile.css
c0810e512ba5be9b 893 ade/web/e2e/mobile-host.ts
512f80c29a378780 509 ade/web/e2e/mobile.e2e.ts
983beb0cf7f4453a /tmp/ade-t3-6517.S7fUck/widgets-integration.diff
d406073a502bda2e /tmp/ade-t3-6517.S7fUck/widgets-integration.py
```

Pliki CLI poza `widgets.rs` oraz pliki `mobile*` i `e2e/mobile*` są wspólne. Ich sumy obejmują też zmiany innych sesji
z chwili pomiaru.
