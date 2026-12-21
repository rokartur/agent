# OPS-01…OPS-05: usługa w tle, ochrona przed OOM, profile aktywności, keep awake, wznawianie po restarcie — kontrakt, kryteria, dowody

Wzorzec: T3 Code Nightly 0.1.18-nightly.20261220.6517, rewizja `3f4e5a218213c8885d9fe10f2c4478829385e5fc`
(`/tmp/ade-t3-6517.S7fUck/t3`): `docs/user/background-service.md`, `docs/user/updating.md`,
`apps/server/src/cli/service.ts` i `service.test.ts`, `apps/server/src/cloud/bootService.ts`,
`apps/server/src/cloud/serviceProtection.ts`, `apps/server/src/serviceLauncher.ts` (`readServiceEnvironment`),
`packages/shared/src/backgroundActivitySettings.ts`, `packages/shared/src/AgentScope.ts`,
`apps/web/src/components/settings/BackgroundActivitySettings.tsx`, `SettingsPanels.tsx` (sekcja „Background
activity”), `apps/server/src/background/KeepAwake.ts`, `apps/server/src/orchestration-v2/RestartContinuation.ts`.
Po stronie Agenta: `cli/src/service.rs` (`agent service`), `cli/src/tailnet.rs` (`serve_command`), ADR 0002,
`ade/core/src/awake.rs`, `ade/core/src/store.rs` (`Settings.{keep_awake,resume_on_start}`, `set_running`),
`ade/core/src/turn.rs`, `ade/tauri/src/ipc.rs` (`send_prompt`, `live`), okno GPUI `ade/src/main.rs` (`resume`,
segment `keep-awake`).

Moje pliki (innych nie zmieniam): `cli/src/service.rs`, `cli/src/service/*`, `cli/tests/service.rs`,
`ade/tauri/src/background.rs`, `ade/tauri/src/background/*`, `ade/web/src/background-*`,
`ade/web/e2e/background.e2e.ts`, ten dokument. Bez nowych zależności, bez commitów. Testy pracują wyłącznie na
syntetycznym `HOME` i katalogach tymczasowych; `launchctl`, `systemctl`, `loginctl`, `sudo`, `pmset` i `ioreg` to w
testach atrapy w katalogu scratch, a `PATH` testów integracyjnych zawiera tylko ten katalog, więc brak atrapy kończy
się błędem „nie znaleziono”, a nie wywołaniem prawdziwego narzędzia.

## Decyzje dla Agenta i różnice wobec T3

| T3 Code | Agent | Dlaczego |
|---|---|---|
| `t3 service install/status/restart/uninstall` na launchd, systemd i Task Scheduler | `agent service` zostaje na launchd i systemd; ścieżki, etykieta `com.rokartur.agent.tailnet`, jednostka `agent-tailnet.service`, `ProgramArguments`/`ExecStart` (`serve --tailnet`), dziennik i komunikaty istniejących poleceń bez zmian. Windows: dotychczasowa odmowa z instrukcją `agent serve --tailnet` | Kontrakt CLI-06 i zakaz zmiany istniejącej usługi. Brak hosta Windows i zakaz prawdziwego Task Scheduler: kod, którego nie da się tu uruchomić, zmieniałby przypięte zachowanie. Do decyzji orkiestratora (patrz „Otwarte problemy”). |
| `service.env` w katalogu domowym T3, wartości dosłowne, blokada `PATH`, `T3CODE_HOME`, `T3_BOOT_SERVICE_UNIT` | `~/.agents/service.env`, te same reguły (`KEY=VALUE`, opcjonalne `export`, cudzysłowy, bez rozwijania `$`, BOM usuwany, ostatnia linia wygrywa). Zablokowane bez względu na wielkość liter: `PATH`, `HOME`, `AGENT_SERVICE_UNIT` oraz każda nazwa `AGENT_TEST_*` | `HOME` wyznacza `~/.agents` (odpowiednik `T3CODE_HOME`). Haki testowe nie mogą trafić do nasłuchu z pliku (ADR 0002). |
| Zmienne stosuje launcher usługi | Stosuje je nasłuch w pierwszym kroku `serve --tailnet`, tylko gdy uruchomił go launchd lub systemd (`AGENT_SERVICE_UNIT` w pliku startowym). `agent serve --tailnet` z terminala nie czyta pliku | Bez zmiany `ProgramArguments`. Sesje dziedziczą środowisko nasłuchu. |
| `status` wypisuje wartości tylko przez nazwy problemów | `status` podaje wyłącznie nazwy zmiennych i numery pominiętych linii, nigdy wartości; ostrzega, gdy plik czytają inni użytkownicy | Plik może trzymać klucze API. |
| Problemy: `user-manager-unavailable`, `linger-unavailable`, `linger-disabled`, `service-disabled`, `service-stopped`, `restart-pending` | Te same nazwy, wypisane pod istniejącymi liniami jako `[nazwa] co się stało, co zostało, jak kontynuować`. `status` niczego nie zmienia: nie włącza lingeringu, nie wywołuje `sudo`, nie pisze plików | „Stan bez nadawania dodatkowych uprawnień”. |
| `restart-pending`: znacznik `.restart-pending` | `~/.agents/service-restart-pending`: zapisuje go `restart_if_installed` przed restartem po aktualizacji, usuwa udany restart, `install` i start nasłuchu | Nieudany restart po `agent update` zostawia starą wersję w pamięci. |
| Root pod `sudo` nie włącza lingeringu; „Never run T3 Code as root” | `install`, `restart`, `uninstall` i `protect` z efektywnym uid 0 kończą się odmową przed jakimkolwiek zapisem; `status` działa i dopisuje `[root]` | Usługa roota dałaby każdej sesji roota. |
| `t3 service protect [--undo] [--yes]`, drop-in `90-t3code-protect.conf` | `agent service protect [--undo] [--yes]`, drop-in `90-agent-protect.conf`, tylko Linux z systemd; na macOS i Windows odmowa bez zmian | Ten sam model. |
| Usługa `OOMScoreAdjust=-900`, agenci podnoszeni do +300 przy starcie (`AgentScope`) | Drop-in jednostki nasłuchu ustawia tylko `OOMPolicy=continue`, bez ujemnego wyniku | Procesy potomne dziedziczą `oom_score_adj`. Agent nie podnosi wyniku narzędzi przy starcie (`cli/src/process` jest poza moim zakresem), więc `-900` na jednostce chroniłoby także proces, który zjada pamięć. Menedżer użytkownika (`-900`, `MemoryLow`) przeżywa i wznawia nasłuch (`Restart=always`), a sesje przeżywają restart nasłuchu (`KillMode=process`). |
| Podgląd: lista drop-inów, potem potwierdzenie | Plan jest zawsze wypisany przed pierwszą zmianą; bez terminala i bez `--yes` polecenie kończy się błędem po wypisaniu planu | Podgląd bez ryzyka zmiany. |
| `--undo` usuwa drop-iny, współdzielone tylko gdy nie chroni się inny użytkownik | To samo; usuwa wyłącznie pliki `90-agent-protect.conf` i puste katalogi `.d`, cudze drop-iny zostają | „`--undo` przywraca stan sprzed zmiany”. |
| Profile `balanced`/`performance`/`battery-saver` + `custom` z `baseProfile` i `overrides`; cztery pauzy | Klucz `background_activity` w `~/.agents/app/settings.json`: `{profile, custom}`; trzy pauzy (blokada, tryb oszczędzania, bateria), bez „client low power” | Okno i host to ten sam komputer. `custom` zostaje w pliku po wyborze profilu, więc powrót go przywraca. |
| `keepAwakeWhileAgentsWork` domyślnie włączone | Istniejące `Settings.keep_awake` (domyślnie włączone w `ade-core`, bez zmiany); nowe: przełącznik w stopce i w Ustawieniach, stan blokady z `policy.json` | Mechanizm (`caffeinate -i -w <pid>`) już jest w `ade-core`. |
| `continueThreadsAfterServerUpdate` domyślnie włączone, okno pętli 5 min | Istniejące `Settings.resume_on_start`, domyślnie wyłączone; bezpiecznik liczy kolejne przerwane automatyczne wznowienia w dzienniku sesji, bez okna czasu | „Domyślne wyłączone”. Bezpiecznik bez okna czasu jest ostrzejszy: po trzech przerwanych wznowieniach sesja czeka na wiadomość użytkownika. |
| Wznowienie pomija `archived`, `settled`, `runtime-request`, `secret-request` | Pomija: wyłączone, zarchiwizowane, zakończone, czekające na zgodę, pytanie albo sekret, sesje serwera sesji (`agent attach`), sesje bez `agent_session`, bezpiecznik. Sesje prywatne nie istnieją na dysku, więc nie są kandydatami; raport startu zostaje w pamięci | ADR 0002 i prywatność: tytuły i identyfikatory nie trafiają do żadnego nowego pliku. |
| Ustawienia usługi w oknie: brak | Okno nie instaluje, nie restartuje i nie chroni usługi; OPS-01/02 są wyłącznie w CLI | „Service i OOM tylko jawnie zlecane, nigdy automatyczne”. |

## API do integracji

### CLI (`cli/`)

Nic nie jest wymagane do działania: `tailnet::serve_command` woła już `service::trim_log(&home)` jako pierwszy krok
i ta funkcja wykonuje teraz cały start nasłuchu (`service::listener_start`). Zalecane w plikach centralnych:

- `cli/src/tailnet.rs`: `crate::service::trim_log(&home);` → `crate::service::listener_start(&home);` (ta sama
  funkcja pod właściwą nazwą; wywołanie musi zostać pierwszą instrukcją, przed jakimkolwiek wątkiem, bo ustawia
  zmienne środowiska procesu).
- `cli/src/main.rs` (`USAGE`): dopisać `service protect [--undo] [--yes]` oraz plik `~/.agents/service.env`.
- Tabela parzystości: nowe klucze `cli:service protect`, flagi `--undo`, `--yes`; `env:AGENT_SERVICE_UNIT`
  (ustawiana w pliku startowym, czytana przez nasłuch). CLI-06 cytuje stary tekst użycia: nowy to
  `Usage: agent service install [--on <host>]|status|restart|uninstall|protect [--undo] [--yes].`
- Dokumentacja: `docs/remote-sessions.md`, `cli/docs/run-modes.md` (service.env, problemy `status`, `protect`).

Publiczne funkcje modułu (`pub`): `command`, `installed`, `restart_if_installed`, `trim_log` (bez zmiany sygnatur),
nowa `listener_start(home: &Path)`.

### Okno (`ade/tauri`)

Zarejestrowane przez orkiestratora według kontraktu v2 (`main.rs:15`, `:218`, `:260`; `commands.rs:17–23`;
`capabilities/default.json:20–26`):

```rust
mod background;
// przy pozostałych .manage(...):
.manage(background::Background::default())
// w setup, w bloku `if bench.is_none() { … }`, po automations::start, przed pierwszym ipc::live():
background::start(&handle);
```

| Polecenie | Argumenty JS | Wynik | Uprawnienie |
|---|---|---|---|
| `background::background_state` | — | `BackgroundState` | `allow-background-state` |
| `background::background_set_profile` | `{ profile }` | `BackgroundState` | `allow-background-set-profile` |
| `background::background_set_custom` | `{ values }` | `BackgroundState` | `allow-background-set-custom` |
| `background::background_reset_activity` | — | `BackgroundState` | `allow-background-reset-activity` |
| `background::background_set_keep_awake` | `{ enabled }` | `BackgroundState` | `allow-background-set-keep-awake` |
| `background::background_set_resume` | `{ enabled }` | `BackgroundState` | `allow-background-set-resume` |
| `background::background_schedule` (async) | — | `Schedule` | `allow-background-schedule` |

Zdarzenie `background-state` (ładunek `BackgroundState`) po każdej zmianie. Żadnego DTO w `ipc.rs`: typy żyją w
`background/` i trafiają do `ade/web/src/background-bindings.ts`; test
`background::state::tests::background_bindings_match_the_rust_types` porównuje plik z typami Rust
(`UPDATE_BINDINGS=1 cargo test -p ade-tauri background_bindings` zapisuje go na nowo). Klucze ustawień: nowy
`background_activity` (obiekt, warstwa urządzenia; `policy.json` z tym kluczem blokuje edycję), istniejące
`keep_awake` i `resume_on_start`. Każda odmowa zapisu wraca jako tekst zakończony „The setting is unchanged.”.

`BackgroundState` nie zawiera stanu zasilania: `background_state` i pięć poleceń zapisu nie uruchamiają żadnego
narzędzia systemowego. Blokadę ekranu, baterię i tryb oszczędzania czyta wyłącznie `background_schedule`
(`ioreg` i `pmset` na macOS, sysfs na Linuksie; tylko odczyt), najwyżej raz na `power_check_seconds` profilu i tylko
gdy profil ma włączoną którąś pauzę. Bez otwartych Ustawień i bez odbiorcy harmonogramu nic nie jest uruchamiane.

Dla odbiorców w Rust (do podpięcia tam, gdzie dziś są stałe interwały):

```rust
let schedule = background::schedule(&app);   // Schedule { git_fetch_seconds, health_check_seconds, power_check_seconds, power, paused }
if schedule.git_fetch_seconds > 0 { /* sonda co tyle sekund; 0 = wyłączona albo wstrzymana */ }
```

### Strona (`ade/web`)

- `background-settings.tsx`: `backgroundSection: SettingsSectionDefinition` (`id: "background"`, tytuł „Background
  activity”, grupa `more`, `after: "diagnostics"`, `scope: "device"`, ikona `activity`, cztery wiersze wyszukiwania)
  do `sections` strony ustawień (`settings-page.tsx`, tablica `own` albo właściwość `added`). Wiersze mają
  identyfikatory T3: `background-activity`, `keep-awake-while-agents-work`,
  `continue-threads-after-server-update`.
- `background-awake.tsx`: `<KeepAwakeToggle running={…} />` do stopki paska bocznego (`sidebar.tsx`, w
  `div.session-actions`, przed `<UpdatePill …/>`). `running` jest opcjonalne i może być dowolną wartością, która
  zmienia się, gdy tura zaczyna się albo kończy (np. liczba pracujących wątków): przycisk czyta wtedy stan blokady
  uśpienia na nowo; czyta go też przy najechaniu i fokusie. Ikona i słowa jak w stopce okna GPUI
  (`render_sidebar_footer`): `sun`, wciśnięty gdy `keep_awake`, ciepły gdy blokada jest wzięta.
- `background-ipc.ts`: `backgroundState`, `setBackgroundProfile`, `setBackgroundCustom`, `resetBackgroundActivity`,
  `setKeepAwake`, `setResumeOnStart`, `backgroundSchedule`, `useBackgroundState()` (`{state, error, apply,
  refresh}`), `useBackgroundSchedule()`.
- `background-model.ts`: `probeEvery(schedule, "git_fetch" | "health_check", fallbackMs)` zwraca interwał sondy
  strony w milisekundach albo `false`, gdy profil ją wyłącza lub trwa pauza: jednowierszowe podpięcie w miejscach
  odpytywania (`refetchInterval`).
- Teksty przechodzą przez `useTranslation()`; test katalogów (`internationalization.test.ts`) czyta tylko pliki
  `settings-*`, więc nowe komunikaty nie wymagają wpisów w `locale-*.json` i do czasu ich dodania są po angielsku.
- Wygenerowane pola `keep_awake` i `resume_on_start` strony ogólnej warto dopisać do `REPLACED_FIELDS`
  (`settings-sections.ts`): sekcja ma własne przełączniki tych kluczy, a ogólne `set_setting` nie woła
  `store.keep_awake()`, więc zmiana tamtędy bierze albo zwalnia blokadę dopiero przy następnej turze.

## Kryteria (zapisane przed implementacją)

| ID | Oczekiwany rezultat | Przypadek brzegowy | Test |
|---|---|---|---|
| OPS-01a | `service.env` daje nasłuchowi zmienne dosłownie (cudzysłowy, `export`, komentarze, BOM) | `PATH`, `HOME`, `AGENT_SERVICE_UNIT`, `AGENT_TEST_*` w dowolnej wielkości liter są pomijane; linia bez poprawnej nazwy jest zgłaszana numerem, nigdy wartością | `service::env::tests::*` |
| OPS-01b | `status` na systemd rozróżnia `linger-disabled`, `linger-unavailable`, `user-manager-unavailable`, `service-disabled`, `service-stopped`, `restart-pending` | Zdrowa usługa nie wypisuje żadnego problemu; `status` nie wywołuje `sudo`, `enable-linger` ani niczego, co zmienia stan | `service::health::tests::systemd_status_tells_each_problem_apart`, `…::a_healthy_service_reports_no_problem_and_status_changes_nothing` |
| OPS-01c | `status` na launchd zgłasza wyłączoną usługę i oczekujący restart | Etykieta innej usługi ze słowem `disabled` nie daje fałszywego alarmu | `service::health::tests::launchd_status_reports_a_disabled_service_and_a_pending_restart` |
| OPS-01d | Start jako root jest odrzucany | Odmowa pada przed zapisem pliku startowego i przed pierwszym narzędziem; `status` roota działa | `service::tests::root_is_refused_before_anything_is_written` |
| OPS-01e | Pliki startowe oznaczają nasłuch jako usługę (`AGENT_SERVICE_UNIT`), reszta bez zmian | Nieudany restart po aktualizacji zostawia znacznik, udany go usuwa | `service::tests::the_startup_files_mark_the_listener_as_the_service`, `…::a_failed_restart_after_an_update_stays_pending_until_one_succeeds` |
| OPS-01f | Prawdziwy plik wykonywalny: `install` → `status` → `restart` → `uninstall` tylko przez atrapę `launchctl`, w syntetycznym `HOME` | `status` wypisuje nazwy zmiennych `service.env`, nigdy wartości; nasłuch uruchomiony jako usługa bierze plik, z terminala nie | `cli/tests/service.rs` |
| OPS-02a | `protect` wypisuje pełny plan (pliki roota przez `sudo`, pliki użytkownika) przed pierwszą zmianą | Bez terminala i bez `--yes`: plan, błąd, zero zmian; poza Linuksem: odmowa, zero zmian | `service::protect::tests::the_plan_is_shown_before_anything_is_written`, `cli/tests/service.rs` |
| OPS-02b | `protect --yes` zapisuje drop-iny, przeładowuje systemd i ustawia wyniki OOM działającym jednostkom | `--undo` przywraca drzewo plików bajt w bajt; cudzy drop-in i jego katalog zostają | `service::protect::tests::undo_restores_the_tree_as_it_was_and_spares_what_is_not_its_own` |
| OPS-02c | Odmowa albo błąd `sudo` niczego nie zostawia | Plik `user.conf.d`, zapisany przed `sudo`, jest wycofywany, o ile nie istniał wcześniej | `service::protect::tests::a_refused_sudo_changes_nothing` |
| OPS-02d | SSH i Tailscale wchodzą do planu tylko na życzenie i tylko gdy są załadowane | Współdzielone `user.slice`/`system.slice` zostają przy `--undo`, dopóki chroni się inny użytkownik | `service::protect::tests::remote_access_joins_only_when_asked_and_loaded`, `…::the_shared_slices_stay_while_another_user_is_protected` |
| OPS-03a | Każdy profil daje swoje wartości; `custom` własne | `custom` zachowuje wartości po przełączeniu na profil i z powrotem; reset je usuwa | `background::activity::tests::each_profile_resolves_to_its_preset_and_custom_to_its_own_values`, `…::custom_keeps_its_values_across_a_switch_to_a_profile_and_back`, `background::tests::the_profile_is_one_key_of_settings_json_and_custom_comes_back_after_a_profile`, `e2e/background.e2e.ts` (OPS-03) |
| OPS-03b | Zapis w `settings.json` jest minimalny i odporny | Zepsuta albo obca wartość czyta się jako `balanced`; liczby poza zakresem są przycinane; `custom` równe profilowi zostaje `custom` (nigdy nie zwija się do profilu) | `background::activity::tests::a_broken_value_reads_as_balanced_and_numbers_are_clamped` |
| OPS-03c | Pauza przy blokadzie, baterii i trybie oszczędzania wynika ze stanu hosta; harmonogram zeruje interwały na czas pauzy | Nieznany stan (brak narzędzia, błąd) nigdy nie wstrzymuje; profil bez pauz nie uruchamia narzędzi | `background::power::tests::the_pauses_follow_the_lock_the_battery_and_low_power_of_a_mac`, `…::a_pause_holds_every_probe_off_and_the_schedule_says_when_to_ask_again`, `…::an_unknown_state_never_pauses_and_a_profile_without_pauses_runs_no_tool`, `…::linux_reads_the_battery_and_the_platform_profile_from_sysfs` |
| OPS-04a | Przełącznik w stopce i w Ustawieniach zapisuje `keep_awake` i od razu bierze albo zwalnia blokadę uśpienia | `policy.json` blokuje przełącznik z komunikatem „The setting is unchanged.” | `background::tests::keep_awake_follows_the_switch_at_once`, `background-views.test.tsx` |
| OPS-04b | Po końcu tur, po wyłączeniu i po zamknięciu okna nie zostaje proces `caffeinate` | Zamknięcie w trakcie tury | Istniejące `ade_core`: `store::tests::caffeinate_runs_while_any_turn_runs`, `awake::tests::caffeinate_runs_until_the_hold_drops` (`caffeinate -i -w <pid>` kończy się z procesem okna); `e2e/background.e2e.ts` (OPS-04, `pgrep`) |
| OPS-05a | Start wznawia sesje przerwane w trakcie tury, gdy `resume_on_start` jest włączone | Czekające na zgodę, pytanie albo sekret, zarchiwizowane, zakończone, serwera sesji i bez `agent_session` nie są wznawiane; ich `working` jest czyszczone (poza sesjami serwera) | `background::resume::tests::only_a_cut_off_turn_resumes_and_never_one_that_waits_on_a_person`, `background::tests::a_start_resumes_only_the_cut_off_turn_and_at_most_once`, `…::a_start_resumes_nothing_unless_asked_and_settles_what_a_quit_cut_off` |
| OPS-05b | Po 3 przerwanych wznowieniach z rzędu sesja czeka na wiadomość | Wiadomość użytkownika albo ukończona tura zeruje licznik; cofnięte (`rewind`) rekordy nie liczą się | `background::resume::tests::three_cut_off_recoveries_in_a_row_trip_the_breaker_until_the_user_writes`, `…::a_rewound_log_is_judged_by_what_it_still_holds`, `background::tests::three_recoveries_cut_off_in_the_store_stop_the_fourth` |
| OPS-05c | Jeden start wznawia każdą sesję najwyżej raz | Drugie wywołanie `start` (przeładowanie strony) niczego nie wysyła | `background::tests::a_start_resumes_only_the_cut_off_turn_and_at_most_once` (`Background::begin`) |
| OPS-03…05 UI | Sekcja „Background activity” i przełącznik stopki pokazują stan, blokadę polityki, odmowę zapisu i raport startu | Wartość spoza zakresu nie jest zapisywana i jest nazwana; tytuł wątku jest tekstem, nigdy znacznikami | `background-model.test.ts` (12), `background-views.test.tsx` (14), `e2e/background.e2e.ts` (5, nieuruchomione przeze mnie) |

## Stan sprzed zmiany

Rewizja `5361bbe1` z niezatwierdzonymi zmianami innych wątków. `agent service` zna `install`, `status`, `restart`,
`uninstall`; `status` wypisuje jedną z czterech linii i `Log:`; nie ma `service.env`, `protect`, kontroli roota ani
znacznika restartu. Okno Tauri nie ma sekcji „Background activity”, przełącznika keep awake w stopce ani wznawiania
po starcie (ma je tylko okno GPUI); `Settings.keep_awake` i `resume_on_start` są widoczne wyłącznie jako
wygenerowane pola strony ogólnej, a `working` sesji przerwanej zamknięciem zostaje ustawione do jej otwarcia.

## Wynik

2026-12-20, rewizja `5361bbe1` z niezatwierdzoną pracą (moją i innych wątków we wspólnym checkoucie). Wszystkie
polecenia biegły na Studio w mojej kopii `/tmp/ade-t3-6517-background-S7fUck` przez `background-run.sh` (prywatny
`HOME`, dwa joby, wspólny slot cargo); lokalnie tylko edycja i czytanie.

| Zakres | Polecenie | Wynik |
|---|---|---|
| CLI, red | `cargo test --locked --test service` na oryginalnym `service.rs` | 1 zaliczony, 5 nie (oczekiwane) |
| CLI, jednostkowe | `cargo test --locked --bin agent service::` | 21 zaliczonych |
| CLI, prawdziwy plik wykonywalny | `cargo test --locked --test service` | 6 zaliczonych |
| CLI, sąsiedzi | `cargo test --locked --test acp help_validation_and_runtime_failures`; `cargo test --locked --bin agent -- update:: tailnet::` | 1 i 25 zaliczonych |
| CLI, format | `cargo fmt --check` | jedyna różnica w `tests/serve/mod.rs:233` (nie mój plik) |
| CLI, lint | `cargo clippy --all-targets --locked -- -D warnings` | kod wyjścia 0, po poprawce `src/move_thread/checkout.rs:209` zrobionej wyłącznie w mojej kopii (nie mój plik; w drzewie wspólnym clippy zatrzymywał się na nim) |
| Okno, moduły i glue | `cargo test --offline` w crate kontrolnym | 16 zaliczonych (activity 3, power 4, resume 3, state 1, glue 5); pierwszy przebieg 15 i 1 czerwony: brak pliku bindings |
| Okno, lint i format | `cargo clippy --offline --all-targets -- -D warnings`; `cargo fmt --check` | kody wyjścia 0 |
| Strona, jednostkowe | `vitest run src/background-model.test.ts src/background-views.test.tsx` | 26 zaliczonych (12 + 14); z sąsiadami `internationalization.test.ts` i `settings-sections.test.ts` 51 |
| Strona, typy | `tsc --noEmit -p tsconfig.background.json` (moje pliki i wszystko, co importują: 574 pliki) | kod wyjścia 0 |
| Strona, lint i format | `oxlint` i `oxfmt --check` na moich 8 plikach | 0 ostrzeżeń, 0 błędów; format poprawny |
| E2E | `playwright test --list e2e/background.e2e.ts` | plik się ładuje, 5 testów; **nieuruchomione** |

Czego te wyniki nie mówią:

- Glue `ade/tauri/src/background.rs` i `background/tests.rs` kompilowałem i uruchamiałem wyłącznie w crate
  kontrolnym z zastępczymi `tauri` i `ade-core` (sygnatury przepisane z prawdziwych źródeł, model magazynu mój; ten
  sam `Cargo.lock`, więc Specta i serde w wersjach okna). Moduły czyste (`activity`, `power`, `resume`, `state`) i
  eksport typów biegły na prawdziwym kodzie. Prawdziwego `cargo test -p ade-tauri` nie uruchamiałem (zakaz dużych
  buildów): rejestracja jest już w `main.rs`, `commands.rs` i `capabilities/default.json`, wynik należy do
  przebiegu centralnego.
- E2E nie biegły: wymagają zbudowanej aplikacji oraz podpięcia sekcji i przełącznika stopki. Asercje pisałem z
  kodu strony i harnessu, nie z działającego okna.
- Pełne `tsc --noEmit` zatrzymuje się dziś na błędach składni cudzego `e2e/environment-handoff.e2e.ts`
  (69 × TS1005/TS1128), stąd osobny `tsconfig` w mojej kopii.
- Ścieżki Linuksa w CLI (systemd, `loginctl`, `sudo`, drop-iny) sprawdzone tylko na atrapach w scratchu;
  prawdziwego launchd, systemd, `sudo`, SSH ani Tailscale nie dotykałem. Prawdziwych `caffeinate`, `pmset` i
  `ioreg` nie uruchamiałem: w testach `power` są atrapami, a blokadę uśpienia w `tests.rs` bierze `ade_core::awake`.
- Ponowienie testów CLI o 21:00 (czasu Studio) na bieżącym drzewie wspólnym nie skompilowało się na cudzych
  plikach w toku (`src/tui/controls/files.rs:9` i `:49`, `controls.rs:63`, `events.rs:22`); zielone przebiegi
  powyżej są z migawki z 20:01–20:05. `cargo fmt` z 20:02 zmienił w trzech moich plikach wyłącznie układ, a
  clippy z 20:04 skompilował wszystkie cele po nim; samych testów po formatowaniu nie powtórzyłem.

## Otwarte problemy

Do decyzji orkiestratora albo użytkownika:

1. **Windows / Task Scheduler (OPS-01).** `agent service` na Windows nadal odmawia z instrukcją `agent serve
   --tailnet`, zgodnie z przypiętym CLI-06. T3 ma tam Task Scheduler. Bez hosta Windows i z zakazem prawdziwych
   usług nie dopisałem kodu, którego nie da się uruchomić.
2. **Start czyści zastałe `working`.** `background::start` zapisuje `working: false` sesjom lokalnym, których nie
   wznawia (także przy domyślnie wyłączonym przełączniku), tak jak okno GPUI. To zmiana na ścieżce domyślnej:
   wcześniej okno Tauri zostawiało `working` do pierwszego otwarcia sesji. Sesji serwera sesji i prywatnych nie
   dotyka.
3. **Odbiorcy harmonogramu nie są podpięci.** Profil jest zapisywany, pauza liczona i pokazana, ale istniejące
   sondy mają stałe interwały: `forge-git-actions.tsx` (odpytywanie statusu co 15 s), `forge/watch.rs` (`POLL`
   120 s, `POLL_CHECKS` 30 s), zdrowie dostawców. Podpięcie to po jednej linii (`background::schedule(&app)` albo
   `probeEvery(useBackgroundSchedule(), …)`), ale w plikach centralnych. Do tego czasu OPS-03 zmienia ustawienie i
   jego opis, nie tempo sond.
4. **Podwójne pola.** Strona ogólna nadal rysuje wygenerowane `keep_awake` i `resume_on_start`; ich
   `set_setting` nie woła `store.keep_awake()`. Propozycja: `REPLACED_FIELDS` w `settings-sections.ts`.
5. **Widoczność przycisku stopki.** `div.session-actions` pokazuje się dopiero po najechaniu na stopkę
   (`window.css`). Jeśli przycisk ma być widoczny, gdy blokada jest wzięta, wystarczy dopisać
   `[data-held="true"]` do selektora `:has(…)` w `window.css:234`.
6. **`-900` dla nasłuchu (OPS-02).** Drop-in jednostki ustawia tylko `OOMPolicy=continue`. Pełny model T3 wymaga
   podnoszenia `oom_score_adj` narzędzi przy starcie w `cli/src/process` (poza moim zakresem).
7. **`XDG_RUNTIME_DIR` bez sesji logowania.** `status` zgłasza wtedy `user-manager-unavailable` z poradą; nie
   próbuje zgadywać ścieżki.
8. **Pliki centralne CLI** (z sekcji „API do integracji”): tekst `USAGE` w `main.rs`, klucze tabeli parzystości
   `cli:service protect`, `--undo`, `--yes`, `env:AGENT_SERVICE_UNIT`, nowy tekst użycia w CLI-06, dokumentacja
   `docs/remote-sessions.md` i `cli/docs/run-modes.md`.
9. **Zastane usterki poza moim zakresem:** clippy zatrzymuje się na `cli/src/move_thread/checkout.rs:209`,
   `cargo fmt --check` na `cli/tests/serve/mod.rs:233`.
10. **Tłumaczenia.** Nowe komunikaty strony są oznaczone `t(…)`/`msg(…)`, ale nie mają wpisów w `locale-*.json`
    (pliki centralne), więc w każdym języku czytają się po angielsku.
