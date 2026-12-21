# Pierwsze uruchomienie, ekran powitalny i import rozmów (WIN-26…WIN-40)

Zakres: wiersze WIN-26…WIN-40 z `plans/ade-t3-parity.md`. Wzorzec: T3 Code 0.1.18-nightly.20261220.6517,
commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (kopia źródeł: `/tmp/ade-t3-6517.S7fUck/t3`), pliki
`apps/web/src/routes/welcome.tsx`, `apps/web/src/components/onboarding/{FirstRunGate,WelcomePage,WelcomeAgentSetup}.tsx`,
`apps/web/src/onboarding/*.logic.ts`, `apps/server/src/project/AgentSessionScanner.ts`,
`apps/server/src/provider/{ClaudeAuth,CodexCliAuth}.ts`, `apps/web/src/components/GitHubStarPrompt.tsx`,
`packages/client-runtime/src/githubStarPrompt.ts`, `apps/web/src/components/CommandPalette{,.logic}.ts(x)`
(„New thread in…”), `apps/web/src/components/settings/{SettingsPanels,ProjectsSettings}.tsx`. Bez T3 Connect (CON-13).

Pliki tego obszaru (jedyne, które ten obszar zmienia):

| Plik | Co robi |
|---|---|
| `ade/tauri/src/onboarding.rs` | Komendy okna (14) i stan `onboarding.json`. |
| `ade/tauri/src/onboarding/{state,clock}.rs` | Decyzja pierwszego uruchomienia, zapis ukończenia, odrzucenie gwiazdki, wybór projektów. |
| `ade/tauri/src/onboarding/{install,process}.rs` | Instalacja z katalogu dostawców w grupie procesów, anulowanie, zatrzymanie przy wyjściu. |
| `ade/tauri/src/onboarding/auth.rs` | Logowanie Claude Code (`claude auth login`) i Codex (`codex app-server`, `account/login/*`). |
| `ade/tauri/src/onboarding/{scan,history,import,view}.rs` | Skan historii Claude Code, Codex i Pi, import rozmów jako sesji Agent. |
| `ade/tauri/src/onboarding/star.rs` | Sprawdzenie i gwiazdka przez `gh`, wyłącznie `rokartur/agent`. |
| `ade/tauri/src/onboarding/types.rs` | Typy IPC i test wiązań `onboarding-bindings.ts`. |
| `ade/web/src/onboarding-{bindings,ipc}.ts` | Wygenerowane typy i wywołania komend. |
| `ade/web/src/onboarding-model.ts` | Czyste reguły strony: kolejność agentów, kroki, wybór projektów, gwiazdka, menu sesji. |
| `ade/web/src/onboarding-route.tsx` | `FirstRunGate`, `validateWelcomeSearch`, notatka wyjścia `takeWelcomeExit`. |
| `ade/web/src/onboarding-page.tsx` | Strona `/welcome`: agenci, projekty, Start. |
| `ade/web/src/onboarding-agents.tsx` | Sekcja agentów i kroki Set up (instalacja, logowanie, kod, klucz). |
| `ade/web/src/onboarding-settings.tsx` | Wiersze Ustawień: About → Welcome page, Projects → Import projects. |
| `ade/web/src/onboarding-new-session.tsx` | Menu „New session” z projektami i „No project” (WIN-27). |
| `ade/web/src/onboarding-star.tsx` | Prośba o gwiazdkę (WIN-40). |
| `ade/web/src/onboarding-{model,views}.test.ts(x)`, `ade/web/e2e/onboarding.e2e.ts` | Testy. |

Rejestracja komend, montaż w obszarze roboczym, Ustawieniach, kompozytorze i pasku bocznym oraz harness e2e należą do
integratora (sekcja „Kontrakt integracyjny”).

## Oczekiwania zapisane przed zmianami

| Wiersz | Oczekiwany wynik | Przypadek brzegowy, który test odtwarza |
|---|---|---|
| WIN-26 | Pusty magazyn (0 projektów, 0 sesji, brak `onboarding_completed_at`) otwiera ekran powitalny zamiast obszaru roboczego; „Start”/„Start without an agent” wchodzi do aplikacji, a wybór folderu w pustym stanie paska bocznego zaczyna tam sesję. | Wyjście z ekranu bez projektu nie zostawia pustego rekordu sesji (`index.log` bez rekordu `session`). |
| WIN-27 | „Nowa sesja” bez kontekstu przy istniejących projektach otwiera menu projektów (`NewSessionProjectMenu`); wybór zaczyna sesję w tym projekcie. | Esc zamyka menu bez wywołania `start_session`. |
| WIN-28 | Okno nie ma kreatora uprawnień macOS w T3 Welcome: uprawnienia (Screen Recording, Accessibility, Microphone, Full Disk Access) sprawdza obszar mediów (`media_permissions`, `media_open_privacy`). Ekran powitalny nie wywołuje monitów systemowych. | Brak monitu przy otwarciu ekranu powitalnego. |
| WIN-29 | Restart usługi audio należy do obszaru mediów/głosu; ekran powitalny go nie wywołuje. | j.w. |
| WIN-30 | Strona powitalna startuje przy czystej instalacji; ukończenie zapisuje `onboarding_completed_at` (ISO-8601) w `~/.agents/app/onboarding.json`; Ustawienia → O aplikacji → Welcome page → Open otwiera ją ponownie. | Po restarcie z zapisanym `onboarding_completed_at` aplikacja otwiera obszar roboczy, nie stronę powitalną. Magazyn z >1 projektem albo >1 sesją (lub 1 sesją z historią) nie widzi strony i zapisuje ukończenie (T3 `resolveFirstRunDecision`). |
| WIN-31 | Lista: Claude Code, Codex, Antigravity zawsze na górze w tej kolejności; potem inni wykryci (gotowi, do logowania, wymagający uwagi; alfabetycznie), potem „Add more agents” (siatka pozostałych). | Agent bez CLI ma „Set up”/„Install”, a nie „Ready”; „Ready” tylko przy `health=ready`. |
| WIN-32 | Krok Install: „Show command” pokazuje linię instalacji z katalogu dostawców (ta sama co w Ustawienia → Dostawcy), zanim cokolwiek się uruchomi; „Install” uruchamia ją w Rust, pokazuje postęp i wyjście. | Instalator kończy się kodem ≠0: wiersz pokazuje kod wyjścia i ostatnie linie wyjścia, „Retry” uruchamia ponownie. |
| WIN-33 | Krok Sign in (Claude Code: `claude auth login --<metoda>`; Codex: `codex app-server` `account/login/start`): „Open <host>” otwiera przeglądarkę tylko po kliknięciu; „Paste the code” wysyła kod do CLI; „Other ways to sign in” zmienia metodę albo przenosi do terminala z poleceniem. | Proces logowania nie otwiera przeglądarki sam (`BROWSER` wskazuje pomocnika, który tylko zapisuje link); kod nie trafia do logu ani wyjścia diagnostycznego. |
| WIN-34 | Cancel zatrzymuje trwającą instalację (grupa procesów) albo logowanie (proces CLI, `account/login/cancel`) i zamyka wiersz. | Po Cancel `settings.json` i konfiguracja agenta są bajt w bajt takie jak przed krokiem (Set up nie włącza agenta, który był wyłączony, dopóki nie przejdzie kroku „turn on”). |
| WIN-35 | „Set up all” kolejkuje wszystkich nieskonfigurowanych z pierwszej klasy, instaluje ich naraz i otwiera po kolei; „Start without an agent” wchodzi bez agenta (zapisuje ukończenie). | Błąd instalacji jednego agenta zostawia go z błędem, a pozostałe instalacje biegną i kolejka idzie dalej. |
| WIN-36 | „Find my projects” skanuje `~/.claude/projects`, `~/.codex/sessions` (+`archived_sessions`) i `~/.pi/agent/sessions`; zaznacza repozytoria Git aktywne w 30 dniach z ≥3 rozmowami; „Review all N” pokazuje pełną listę z grupami repozytoriów i „Other folders”. | Pomija (nie zaznacza) projekty już dodane, katalogi scratch (Codex, Agent) i `~/Downloads`. |
| WIN-37 | Import tworzy brakujący projekt i importuje rozmowy z 30 dni: pierwszy prompt i najnowsze widoczne wiadomości (≤200), bez narzędzi i załączników. | Pomija uszkodzone i puste pliki, pliki >4 GiB, >32 MiB tekstu, >100 000 rekordów; partia ≤100 rozmów i ≤4 GiB na projekt; ponowny import pomija już zaimportowane (`agent_session` + agent). |
| WIN-38 | Zaimportowana sesja Claude Code ma `command=["claude-agent-acp"]`, Codex `["codex","app-server"]`, Pi `["terminal","pi"]`, a `agent_session` = oryginalny id, więc agent wznawia własną sesję. | Kontekst wstrzyknięty przez Codex (`<environment_context>`, `# AGENTS.md instructions`, `<user_instructions>`…) jest odfiltrowany; prompty w kolejności. |
| WIN-39 | Agent nie ma aplikacji na telefon ani parowania kodem (ADR 0002: tylko tailnet, bez kodów parowania). Zgodnie z `welcomeOffersPhone` T3 (bez Connect → brak sekcji) sekcja Phone nie jest pokazywana; żadna martwa akcja. | Ekran przechodzi do Start bez konfiguracji zdalnej. |
| WIN-40 | Prośba o gwiazdkę wskazuje wyłącznie `https://github.com/rokartur/agent`; po >5 wysłanych promptach i 30 s bezczynności w aktywnym oknie, raz na sesję; „Dismiss” zapisuje `github_star_prompt_dismissed` w `onboarding.json` (strona Rust, wspólna dla okien) i `localStorage`; zdarzenie `onboarding` zamyka prośbę w innych oknach. | Odrzucenie w jednym oknie nie wraca w drugim; prośba nie zabiera fokusu z kompozytora (toast bez autofokusa). Przed kliknięciem nie ma żadnego ruchu sieciowego. |

### Korekty oczekiwań po porównaniu ze źródłem T3

Tabela powyżej to zapis sprzed zmian. Przy porcie wyszły różnice; obowiązuje stan poniżej i ten stan sprawdzają testy.

| Wiersz | Korekta | Powód |
|---|---|---|
| WIN-26 | Pusty stan paska bocznego nie należy do tego obszaru. Ekran powitalny zastępuje T3 `NoProjectsHero` przy pierwszym uruchomieniu, a „Start without an agent” wchodzi do aplikacji bez tworzenia sesji. Test sprawdza, że `sessions` zwraca `[]` po wyjściu. | T3 `FirstRunGate` przekierowuje tylko z `/`; folder wybiera się potem w obszarze roboczym. |
| WIN-27 | Menu to paleta „New session in…” z polem „Search projects”. „No project” stoi po pierwszym projekcie, jak w T3 `newThreadNoProjectIndex` bez przypiętych projektów. `onPick("")` znaczy No project (scratch). | T3 „New thread in…” w `CommandPalette`. |
| WIN-30 | Strona otwarta z Ustawienia → About nie ma „Back”; wychodzi się przez Start. „Back” i Esc ma tylko przegląd z Ustawienia → Projects (`/welcome?review=1`), który wraca na stronę projektów. | T3 `onCancel` tylko przy `reviewProjects`. |
| WIN-32 | Set up od razu uruchamia instalację, jak w T3. Linia jest widoczna wcześniej w `title` przycisku („Runs …”) i w kroku przez „Show command”. | T3 `WelcomeAgentSetup` instaluje po Set up. |
| WIN-33 | Codex loguje się przez przeglądarkę z linkiem zwrotnym na tę maszynę (bez kodu), a gdy ChatGPT odmawia kodów urządzenia, proponuje klucz API. | T3 `CodexCliAuth`. |
| WIN-36 | Downloads, katalogi scratch Codex i Agent oraz dane Agent nie są w ogóle kandydatami (nie tylko niezaznaczone). Codex: skan czyta `~/.codex/sessions`, bez `archived_sessions`. | T3 `AgentSessionScanner` pomija je przy skanie. |
| WIN-40 | Po >5 promptach, przed pokazaniem prośby, Rust pyta `gh api /user/starred/rokartur/agent` (T3 `alreadyStarred`). Gwiazdka już dana zapisuje odrzucenie i prośba się nie pokazuje. Brak odpowiedzi `gh` oznacza brak prośby. To jedyny ruch sieciowy przed kliknięciem. Każde zamknięcie (Dismiss, X, Esc, przesunięcie) zapisuje odrzucenie, jak `onClose` w T3. | Zgodność z T3 `recordPromptSent`. |

## Kontrakt integracyjny (wersja 2)

Stan we wspólnym checkoucie przy zapisie tego dokumentu: `router.tsx` (kroki A i B) i `e2e/app.ts` (`ADE_ONBOARDING: "off"`)
są już wpięte przez integratora; pozostałe punkty czekają.

### Rust

`ade/tauri/src/main.rs`:

```rust
mod onboarding;
// w łańcuchu Builder, obok pozostałych .manage(...):
.manage(onboarding::Onboarding::default())
// w app.run(|app, event| match event { ... }):
tauri::RunEvent::Exit => {
    onboarding::stop_all(app);
    ade_core::store::settle()
}
```

`stop_all` zatrzymuje instalacje i logowania oraz grupy ich procesów. Moduł czyta `app.try_state::<crate::Launch>()`
(pole `bench`) i `Mutex<Store>`.

`ade/tauri/src/commands.rs`, makro `all!`:

```rust
onboarding::onboarding_state,
onboarding::onboarding_complete,
onboarding::onboarding_selection_save,
onboarding::onboarding_scan,
onboarding::onboarding_import,
onboarding::onboarding_install_start,
onboarding::onboarding_install_state,
onboarding::onboarding_install_cancel,
onboarding::onboarding_auth_start,
onboarding::onboarding_auth_state,
onboarding::onboarding_auth_open,
onboarding::onboarding_auth_submit,
onboarding::onboarding_auth_cancel,
onboarding::onboarding_star,
```

`ade/tauri/capabilities/default.json`, `permissions` (pilnuje tego test w `permissions.rs`):

```json
"allow-onboarding-state", "allow-onboarding-complete", "allow-onboarding-selection-save", "allow-onboarding-scan",
"allow-onboarding-import", "allow-onboarding-install-start", "allow-onboarding-install-state",
"allow-onboarding-install-cancel", "allow-onboarding-auth-start", "allow-onboarding-auth-state",
"allow-onboarding-auth-open", "allow-onboarding-auth-submit", "allow-onboarding-auth-cancel", "allow-onboarding-star"
```

Typy: nic do rejestrowania w `ipc.rs`. Test `onboarding::types::tests::onboarding_bindings_match_the_rust_types`
porównuje `ade/web/src/onboarding-bindings.ts`; po zmianie typów `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked`
w `ade/`, potem `oxfmt` na tym pliku. Zależności: tylko już obecne (`open`, `serde_json`, `specta`, `tauri`, `ade-core`;
w testach `specta-util`, `specta-serde`, `specta-typescript`). Zdarzenie `onboarding` (ładunek `OnboardingState`) idzie
do wszystkich okien; wystarczą istniejące uprawnienia `listen`/`unlisten`.

Zmienne tylko dla harnessu, czytane wyłącznie przy `--remote-debugging-port=<port>`: `ADE_ONBOARDING=off` (decyzja
„app” bez zapisu ukończenia) i `ADE_FAKE_BROWSER=<plik>` (linki trafiają do pliku zamiast do przeglądarki).

### Web

`ade/web/src/router.tsx` (wpięte):

```tsx
import { FirstRunGate, validateWelcomeSearch } from "./onboarding-route";
const workspaceRoute = createRoute({ getParentRoute: () => rootRoute, path: "/",
  component: () => <FirstRunGate><WorkspacePage /></FirstRunGate> });
const welcomeRoute = createRoute({ getParentRoute: () => rootRoute, path: "/welcome",
  validateSearch: validateWelcomeSearch,
  component: lazyRouteComponent(() => import("./onboarding-page"), "WelcomePage") });
// welcomeRoute w rootRoute.addChildren([...])
```

`ade/web/src/workspace.tsx`, raz po zamontowaniu:

```tsx
import { takeWelcomeExit } from "./onboarding-route";
const exit = takeWelcomeExit(); // { project: string } | { page: "projects" } | null
if (exit && "project" in exit) void openProject(exit.project);
else if (exit && "page" in exit) setPage("projects");
```

Raz w drzewie okna głównego: `<GitHubStarPrompt />` z `./onboarding-star` (własny stos tostów, bez skrótu Alt+T i bez
fokusu).

Kompozytor, po udanym `send_prompt`: `void recordPromptSent()` z `./onboarding-star`.

| Miejsce | Wpięcie |
|---|---|
| `settings-page.tsx`, strona „About” | `<WelcomePageSetting />` z `./onboarding-settings`: „Welcome page” → Open (`aria-label="Open: Welcome page"`) → `flushDrafts()` → `/welcome`. |
| `projects-page.tsx` | `<ImportProjectsSetting />`: „Import projects and their threads”, „This computer” → `flushDrafts()` → `/welcome?review=1`. |
| baner agenta bez CLI lub logowania (opcjonalnie) | `navigate({ to: "/welcome", search: { setup: providerId } })` otwiera stronę z rozpoczętym Set up. |
| pasek boczny, „New session” bez projektu w widoku, gdy są projekty | `<NewSessionProjectMenu open={open} onPick={(path) => { setOpen(false); create(path \|\| undefined); }} onClose={() => setOpen(false)} />` z `./onboarding-new-session`. Menu samo się nie zamyka; Esc i klik obok wołają tylko `onClose`. |

`ade/web/e2e/app.ts` (wpięte): `ADE_ONBOARDING: "off"` w `sandboxEnv` przed `...env`. `onboarding.e2e.ts` przekazuje
`"on"` albo `"off"` w testach, które otwierają stronę z Ustawień.

## Ograniczenia i świadome różnice

- Brak sekcji Phone (WIN-39, ADR 0002) i informacji o telemetrii (Agent jej nie zbiera); brak „Add to PATH” dla `t3`
  (Agent CLI ma własny `install.sh`).
- Brak rejestru ACP: „Browse ACP Registry” z T3 zastępuje wiersz „Any agent that speaks the Agent Client Protocol” → Add
  (dodanie lokalnego polecenia, jak w Ustawienia → Dostawcy).
- „Details” otwiera Ustawienia → Dostawcy w oknie dialogowym nad stroną zamiast przejścia na stronę ustawień, więc
  bramka nie wraca na `/welcome`. Okno nie zaznacza od razu danego dostawcy.
- Skan nie czyta `state_5.sqlite` Codex, archiwów zstd ani `archived_sessions`. Pi wznawia się w terminalu, nie po
  identyfikatorze sesji.
- Codex: logowanie kodem urządzenia nie jest używane (przeglądarka z linkiem zwrotnym albo klucz API).
- Prośba o gwiazdkę nie ma konfetti (T3 ładuje `canvas-confetti`; Agent nie dodaje zależności); podziękowanie jest w
  tym samym toście. Stos tostów prośby jest osobny od stosu „Add project”; przy jednoczesnym toście klonowania oba stoją
  w prawym dolnym rogu.
- Gwiazdka idzie przez konto `gh` tej maszyny, jak w T3 przez konto serwera. Bez `gh` albo bez zalogowania prośba nie
  pyta wcale, bo sprawdzenie nie daje odpowiedzi.
- Testy e2e tego obszaru nie były jeszcze uruchomione: wymagają paczki z wpiętym kontraktem Rust, którą buduje
  integrator.

## Testy i dowody

- Wiersze: WIN-30, WIN-33, WIN-34, WIN-36, WIN-37, WIN-38, WIN-40 (strona Rust)
- Data: 2026-12-20, Mac Studio, macOS 27.3 arm64, Rust 1.100.1.
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` i zmiany robocze tego obszaru; SHA-256 listy sum 24 plików
  (`shasum -a 256`, posortowane po ścieżce) `a1f98b0c4023554ad42fd7a1ba2729bca6129ea6c5d19d73e125f0648e20abb5`. Źródła
  Rust w scratchu równe lokalnym (sumy 12 plików).
- Test: [moduły `onboarding/*`](../../ade/tauri/src/onboarding/) w crate scratch `/tmp/ade-t3-6517-onboarding-S7fUck/glue`
  (te same pliki, zaślepki `providers.rs` i `main.rs`): `cargo fmt --check`, `cargo clippy --all-targets --locked --
  -D warnings`, `cargo test --locked`; logi `/tmp/ade-t3-6517-onboarding-S7fUck/logs/rust-{fmt,clippy,test}.log`.
- Wynik: fmt i clippy bez uwag; 52/52 testów w 1,04 s. Kluczowe:
  `state::…::an_empty_store_shows_the_welcome_page_and_any_history_opens_the_workspace`,
  `state::…::the_file_keeps_the_first_finish_and_keys_it_does_not_know` (WIN-30);
  `install::…::an_install_keeps_its_output_and_a_failure_its_exit_code`,
  `install::…::a_second_start_joins_the_running_install_and_cancel_stops_it`,
  `process::…::a_quit_stops_every_group_still_running` (WIN-32, WIN-34);
  `auth::…::claude_signs_in_with_the_code_its_page_shows`, `auth::…::a_wrong_code_fails_and_says_how_to_go_on`,
  `auth::…::cancelling_a_codex_sign_in_cancels_its_login`, `auth::…::codex_signs_in_through_its_app_server` (WIN-33,
  WIN-34); `scan::…::scratch_downloads_and_agents_own_folders_are_never_projects`,
  `scan::…::a_scan_counts_threads_per_project_and_keeps_the_newest_activity` (WIN-36);
  `import::…::a_project_imports_its_recent_conversations_and_its_worktrees_and_skips_the_rest`,
  `import::…::a_batch_stops_at_its_budget_and_counts_what_it_left`,
  `history::…::oversized_and_unreadable_files_are_refused` (WIN-37);
  `history::…::a_codex_rollout_resumes_by_its_meta_id_and_drops_injected_context` (WIN-38);
  `star::…::the_star_goes_to_agents_repository_only`, `star::…::the_check_tells_starred_from_not_starred_from_unknown`
  (WIN-40). Rejestracji w prawdziwym `ade-tauri` (komendy, uprawnienia) ten przebieg nie obejmuje.

- Wiersze: WIN-27, WIN-31, WIN-32, WIN-33, WIN-35, WIN-36, WIN-37, WIN-40 (strona web)
- Data: 2026-12-20, Mac Studio, macOS 27.3 arm64, Node 26.15.1, vitest 5.1.2.
- Rewizja: jak wyżej. Lustro `ade/web` w `/tmp/ade-t3-6517-onboarding-S7fUck/mirror` (rsync lokalnego drzewa; w lustrze
  `router.tsx` z kontraktem v2). Sumy 12 plików `onboarding*` w lustrze równe lokalnym.
- Test: [reguły strony](../../ade/web/src/onboarding-model.test.ts),
  [render listy projektów i nagłówka](../../ade/web/src/onboarding-views.test.tsx); `tsc --noEmit -p .`, `oxlint` i
  `oxfmt --check` na plikach `onboarding*`; logi `/tmp/ade-t3-6517-onboarding-S7fUck/logs/{vitest-web-2,tsc-web-3}.log`.
- Wynik: vitest 30/30 (26 reguł, 4 renderu). tsc: 0 błędów w plikach tego obszaru; 22 błędy są w cudzych plikach w
  toku (`cli-sessions.tsx`, `file-html.tsx`, `file-mermaid*`, `project-settings*`, `settings-page.test.tsx`,
  `sidebar.test.tsx`). oxlint 0 ostrzeżeń i 0 błędów; oxfmt czysto dla 12 plików.

- Wiersze: WIN-26, WIN-30, WIN-31, WIN-32, WIN-33, WIN-34, WIN-36, WIN-37, WIN-38, WIN-40 (e2e)
- Data: 2026-12-20.
- Rewizja: jak wyżej.
- Test: [onboarding.e2e.ts](../../ade/web/e2e/onboarding.e2e.ts). Sprawdza: pierwsze uruchomienie, Start bez agenta
  bez sesji, restart i powrót z Ustawień; nieudaną instalację z wyjściem, Retry i Cancel bez zmiany `settings.json`;
  Cancel zatrzymujący trwającą instalację (proces znika); logowanie Claude Code, które otwiera link dopiero po
  kliknięciu i kończy się kodem; import z Ustawień, który zaznacza repozytorium, pomija Downloads, zachowuje
  `agent_session` i nie importuje drugi raz; check, Star i Dismiss gwiazdki tylko dla `rokartur/agent`. Atrapy `npm`,
  `claude`, `claude-agent-acp` i `gh` stoją na PATH złożonym tylko z nich i folderów systemowych; linki idą do
  `ADE_FAKE_BROWSER`.
- Wynik: nie uruchomiono. Spec przechodzi `tsc`, `oxlint` i `oxfmt`; wymaga paczki z wpiętym kontraktem Rust.

## Kontrola wyjścia z okna po instalacji

WIN-32 i WIN-34. Na paczce nav14 na Studio obie próby z atrapą npm zatrzymały się na 60 sekund. Po anulowaniu, błędzie i udanej instalacji zamknięcie okna ma niezwłocznie powrócić. Ponowne zamknięcie jest bezpieczne, zachowujemy stan zakończonej operacji. Kontrolą negatywną jest test stop_all z już zakończonym procesem oraz z przerwanym procesem, który został w kolekcji instalacji.
