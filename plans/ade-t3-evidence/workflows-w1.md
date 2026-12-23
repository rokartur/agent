# Workflow w TypeScript: czas na odpowiedź, ponawianie kroku i opisany podzbiór API

## AUTO-09

Wiersz: AUTO-09

Data: 2026-12-23

Rewizja: commit `375dbbb1` na bazie `d5e2b573`, paczka zbudowana z drzewa `6b1ca232`. ADE 0.1.138, `ade-tauri` SHA-256 `7fed977452882ea2aa71386252b0ac3a4716d843ed5951b27ac9a14b3427dc8c`. Agent CLI 0.1.159, SHA-256 `c6e77e10c28437946ac80433442f5f6e3b21013e74b4c7b2bff4076d765a7118`. Podpisana paczka debug na macOS Studio. Odniesienie: T3 Code `3f4e5a2`, docs/user/workflows.md.

Wynik: wcześniej `timeout` w `ask` i `retry` w `step` były przyjmowane i pomijane bez słowa. Teraz działają, a każda inna nieobsługiwana opcja lub nazwa zatrzymuje przebieg błędem, który ją wymienia. Oba przypadki brzegowe wiersza przeszły w zbudowanej aplikacji. Po przeglądzie poprawione jest też `step` z `retry` wewnątrz `within` (sekcja [Pule](#pule-a-ponawianie)).

Test: Playwright `automations.e2e.ts` i `workflow-cli.e2e.ts` na paczce, `cargo test` w `cli` i `ade-tauri`.

| Wymaganie | Co pokazał przebieg | Test |
|---|---|---|
| Skrypty `.ts`, hot reload | Zmiana pliku w innym edytorze pojawia się w Definitions. Dwa nieudane zapisy nie przejmują cudzej wersji | `automations.e2e.ts` :408 |
| Edytor Definitions | Zapis szablonu, edycja, osobne zapisanie wyzwalaczy, import podglądem z plików T3 | :489, :700, :762 |
| `step` z `retry` | `Schedule.spaced("1 second")` ponawia krok, aż się uda. Próby kroku nie zwiększają licznika prób przebiegu. Po wyczerpaniu prób przebieg `down` ma błąd i jedną próbę | :562 |
| `ask` z `timeout` | Pytanie pokazuje, do kiedy czeka. Po zamknięciu aplikacji, upływie 20 s i ponownym uruchomieniu przebieg kończy się wynikiem `done, no answer` | :562 |
| Nieobsługiwana opcja | `agent({model})` kończy się błędem `agent("writer") does not support model` | :562 |
| `agent`, zachowane kroki | Po wznowieniu przebieg ma ten sam wynik kroku i uruchamia wybranego agenta | :489 |
| `within` z `retry` | Drugi przebieg nie wchodzi do puli, gdy pierwszy czeka na ponowienie kroku. Przebieg, którego ponowienie trafia na zajętą pulę, czeka bez terminu i nie uruchamia CLI w pętli | „a run that waits to retry a step keeps its pool…” |
| `within`, `subject`, `tags`, `wait` | Pula zatrzymuje pytanie, temat i etykiety trafiają do stanu przebiegu | `agent::workflow::durable::tests` |
| Wyzwalacze | `every`, `daily`, `webhook`, otwarte issue i PR, bez powtórki po restarcie | :700, :869 |
| Brzegowy: wyłączone Labs | Wyłączenie, restart i odpowiedź nie ruszają przebiegu. Po włączeniu kończy się z tą samą historią | :489 |
| Brzegowy: krok `@pool:` | Krok `@pool:reserved` jest odrzucony, agent po nim nie startuje | :657 |

Test silnika `a_workflow_question_closes_at_its_deadline_even_after_a_restart_and_an_answer_in_time_wins` sprawdza dodatkowo zegarem testowym, że odpowiedź przed terminem wygrywa, a spóźniona jest odrzucona. Testy `a_question_carries_its_timeout_and_the_label_of_its_kind`, `a_step_retries_at_once_or_on_its_schedule_then_fails` i `what_the_runtime_lacks_is_refused_by_name` obejmują zapisy czasu, błędne wartości i listę odrzucanych nazw.

### Pule a ponawianie

Przegląd znalazł dwa błędy, oba potwierdzone w kodzie i poprawione w `158ecafe`:

- Przebieg czekający na ponowienie kroku oddawał miejsce w puli, bo liczyły się tylko stany `Waiting` i `Running`. Teraz trzyma je także między krokami i przed ponowieniem. Oddaje je dopiero wstrzymany przebieg i po wznowieniu czeka na nie znowu, jak w T3 Code (`WorkflowStore.ts`, miejsca `away`). To samo dotyczy `concurrency` skryptu i limitu zadania.
- Gdy termin ponowienia minął, a miejsca nie było, silnik budził się bez przerwy i za każdym razem uruchamiał CLI (194 razy w 3 s w próbie z przeglądu). Teraz taki przebieg nie ma już terminu i rusza, gdy zwolni się miejsce.

W paczce skrypt przed CLI liczył uruchomienia: w ciągu 5 s czekania na zajętą pulę były mniej niż 3. Zegarem testowym sprawdzają to `a_run_that_waits_to_retry_a_step_keeps_its_place_in_the_pool_and_under_the_limit` (też po restarcie), `a_retry_that_comes_due_without_a_free_place_waits_without_waking_the_timer`, `a_paused_run_gives_its_place_up_and_waits_for_it_once_resumed` i `a_task_limit_counts_a_run_between_its_steps_and_a_due_retry_behind_it_does_not_spin`. Gospodarz testowy podaje w nich odpowiedzi CLI.

### Przebiegi

Po poprawkach, paczka debug na macOS Studio z drzewa `d204c23f`, `ade-tauri` SHA-256 `ead2456f49464272537363f54d5918adf40f78cd9d3eb4886c9b06e2cfa39045`, to samo CLI:

- `automations.e2e.ts` i `workflow-cli.e2e.ts`, port 45400: 15 z 16. Jedyne niepowodzenie to błąd w nowym teście, który oczekiwał `null` zamiast braku pola `checkpoint`. Po poprawce testu wszystkie testy AUTO-09 po dwa razy: 14 z 14.
- `cargo test -p ade-tauri --locked`: 1643 przeszło. Clippy z `-D warnings`, `cargo fmt --check`, oxfmt, typecheck i oxlint bez uwag. Vitest: 2931 przeszło, 2 pominięte.

Wcześniej, na paczce z `6b1ca232`:


- Pełne `automations.e2e.ts` i `workflow-cli.e2e.ts`, port 45200: 13 z 15 przeszło. Testy :225 i :348 wykonały wszystkie sprawdzenia, ale zamknięcie aplikacji przerwał watchdog Chromium („Teardown watchdog expired”), opisany w [teardown.md](teardown.md). Wszystkie testy AUTO-09 przeszły.
- Powtórka :225 na tej samej paczce: 4 z 4.
- Powtórka :348 na tej samej paczce: 2 z 2.
- `cargo test --locked` w `cli`: 0 błędów, w tym 1159 testów `agent`. `cargo test -p ade-tauri --locked`: 1636 przeszło. Vitest: 2928 przeszło, 2 pominięte. Clippy z `-D warnings`, `cargo fmt --check`, typecheck i lint bez uwag.

### Kroki

1. `cargo build --locked` w `cli/`, potem `bun run tauri build --debug --bundles app -- --locked` i `../scripts/sign-tauri.sh` w `ade/web`.
2. `ADE_APP=<paczka>/Contents/MacOS/ade-tauri ADE_E2E_PORT=45200 bunx playwright test automations.e2e.ts workflow-cli.e2e.ts`.

### Co było symulowane i czego nie sprawdzono

Agentem był lokalny agent testowy, a issue i PR podawał atrapowy `gh`. Każdy test miał własny, pusty HOME. Nie uruchamiałem tego na Windows ani Linuksie.

Obsługiwany podzbiór opisuje [docs/desktop.md](../../docs/desktop.md), sekcja „Write a workflow”. Poza nim zostają z T3 Code: `sleep`, `skip`, `invoke`, `signal`, `start`, `runs`, `step.try`, `agent.try`, `onEnd`, `resumeAfter`, `timeout` w `wait` i `agent` oraz model i obszar roboczy agenta. Wiersz ich nie wymienia, a plik, który ich używa, dostaje błąd. Definicje zapisuje tylko okno na tym komputerze: zdalny klient nie ma takiego wywołania, więc osobnego uprawnienia `terminal:operate` nie ma.
