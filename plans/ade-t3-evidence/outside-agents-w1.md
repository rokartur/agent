# Aplikacje z zewnątrz i wiersz poleceń hosta (fala 1)

Wiersze EXT-02, EXT-04 i EXT-06. Punkt odniesienia: T3 Code `3f4e5a21` (`docs/user/outside-agents.md`, `apps/server/src/mcp/toolkits/*/tools.ts`, `apps/server/src/cli/thread.ts`, `apps/server/src/cli/project.ts`). Wcześniejszy dowód samego logowania OAuth: [external-mcp.md](external-mcp.md#ext-02).

Pakiet: `Agent.app` 0.1.138 (build debug, podpis lokalny z `ade/scripts/sign-tauri.sh`), macOS na Mac Studio. SHA-256 `Contents/MacOS/ade-tauri`: `1a1ded46bba0a8f61a089e550caa9eb21de6a43ace4ab07e496b575c10d9106b`.

Co jest zasymulowane, we wszystkich trzech wierszach:

- Aplikacją z zewnątrz jest test: rejestruje klienta, przechodzi OAuth i woła `/mcp` po HTTP na `127.0.0.1`. Nie logowała się żadna prawdziwa aplikacja (Claude, ChatGPT, Codex) i nie użyto Tailscale HTTPS.
- W testach nazwanych „default agent” działa prawdziwy `agent serve` z `cli/target/debug/agent`, a model jest skryptowanym serwerem HTTP. W pozostałych agentem jest atrapa ACP z tego samego pakietu (`ade-tauri --fake-agent`), wybierana jawnie nazwą `agent`.
- Nie było prawdziwego konta ani płatnego wywołania. Każdy test ma własny tymczasowy HOME.

Przebiegi na Mac Studio, 2026-12-23, na źródłach rewizji `e31f406d` (kod tych wierszy: `80888cbc`, `9cb32699`, `bf96ed23`):

- E2E `external-mcp.e2e.ts` i `host-cli.e2e.ts`, wszystkie 14 testów, przeszły.
- W jednym przebiegu wcześniejszego pakietu, równolegle z `clippy` i `cargo test` przy obciążeniu maszyny około 40, test pięciu poziomów i dwa testy `linked-hosts.e2e.ts` skończyły się komunikatem „shutdown failed (teardown watchdog)” przy zamykaniu aplikacji, po swoich krokach. To limit 10 s zamykania CEF, opisany w [teardown.md](teardown.md). Bez kompilacji obok się nie powtórzył.
- Sąsiednie E2E `client-access`, `linked-hosts`, `serve` i `side-chat-serve`: 56 z 56. Na wcześniejszych kompilacjach także `teardown`, `workflow-cli`, `add-project`, `projects` i `serve-follow-ups`: przeszły.
- `cargo test -p ade-tauri -p ade-core --locked`: 1656 i 550 przeszło, 6 pominiętych z założenia. Jeden test `ade-core` nie przeszedł: `agents::codex::tests::the_installed_codex_prints_the_committed_schema`, bo na Studio zaktualizowano zainstalowanego Codeksa; ta zmiana nie dotyka jego kodu. vitest: 2919 przeszło, 2 pominięte. `clippy -D warnings`, `cargo fmt --check`, `oxlint`, `oxfmt --check` i `tsc`: bez uwag.
- Nie uruchomiono Linuksa ani Windows.

## EXT-02

**Pięć poziomów dostępu jako granica tego, co aplikacja uruchamia i komu pisze**

Wiersz: EXT-02

Data: 2026-12-23

Rewizja: `80888cbc`

Test: e2e `external-mcp.e2e.ts` „EXT-02: each of the five levels is a limit on what an app starts and on what it may message” i „EXT-02: the default agent works within an app's level, whatever its own settings allow”, a z wcześniejszych „an app signs in with the owner's answer in the window, reads what it was given, and is gone with the revoke”; Rust `client_access::extension_tests::what_an_app_starts_keeps_the_apps_level_as_its_own_limit`, `an_app_below_full_access_acts_only_on_sessions_within_its_level`, `a_limited_session_that_starts_looser_is_brought_within_its_limit_before_the_prompt`, `client_access::model::tests::an_apps_level_is_kept_with_it_and_one_saved_without_is_supervised`, `external_mcp::oauth::tests::the_owner_chooses_from_five_levels_and_the_policy_takes_the_looser_ones_away`, `external_mcp::tests::oauth::revoking_a_client_stops_it_at_its_next_call`; vitest `external-mcp-model.test.ts`, `external-mcp-views.test.tsx`, `client-access-views.test.tsx`.

Porównanie: `McpOAuth.ts`, `connect-agent.tsx`, `approve-agent.tsx` i nazwy trybów z `packages/contracts/src/managedPolicy.ts` wobec `external_mcp/oauth.rs`, `client_access/model.rs` i okna „Agent sign-in”.

Luka przed zmianą: właściciel wybierał tylko „read” albo „operate”. Aplikacja z „operate” uruchamiała sesję w trybie, który miał jej agent, i pisała do każdej sesji.

Kroki:

1. Sesja właściciela i nowe sesje startują z atrapą, której pierwszym trybem jest `bypassPermissions`. Poziom tylko pokazany, a nieegzekwowany, zostawiłby je w tym trybie.
2. Dla każdego z poziomów Read only, Supervised, Auto-accept edits, Auto i Full access: aplikacja prosi o logowanie, właściciel otwiera „Review” w Ustawieniach, wybiera poziom z pięciu, zatwierdza, przeglądarka kończy logowanie, aplikacja woła `agent_thread_launch` z wiadomością.
3. Właściciel próbuje poluzować sesję Supervised do `bypassPermissions`. Aplikacja Supervised pisze do sesji właściciela, zmienia jej nazwę, archiwizuje ją i wysyła `!ls`. Aplikacja Full access pisze do sesji Supervised.
4. Właściciel odwołuje aplikację Supervised, a ta woła `agent_thread_send`. Aplikacja ADE startuje ponownie.
5. Osobno, z prawdziwym `agent serve`: ustawienia CLI mają `permission_mode: "full access"`, aplikacja Supervised uruchamia sesję bez podania agenta, model prosi o polecenie powłoki, które pisze do pliku.

Wynik: przeszło.

- Read only: uruchomienie odrzucone z `capability_denied`. Kolejne poziomy dały sesje w trybach `default`, `acceptEdits`, `auto` i `bypassPermissions`, z `max_mode` zapisanym w sesji (pustym przy Full access).
- Poluzowanie sesji ponad granicę jest odrzucone także właścicielowi. Pisanie, zmiana nazwy i archiwizacja sesji w luźniejszym trybie są odrzucone z nazwą trybu i poziomu; odczyt działa. `!ls` jest odrzucone. Sesja Supervised po wiadomości od aplikacji Full access została w `default`.
- Domyślny agent z ustawieniem „full access” zatrzymał polecenie i czekał na zgodę: plik nie powstał, `agent_thread_wait` zwrócił `needs_input`, a po „Allow once” w oknie polecenie wykonało się raz. Następna wiadomość aplikacji też poszła w trybie `ask`.
- Ważność: `expires - created` równa się 30 dni z dokładnością do minuty, a lista klientów mówi „Signs in again in 29 days, used or not (30 days after it signed in)”. Upływu 30 dni nie czekano; koniec ważności sprawdza na podanym czasie `client_access::model::tests::using_an_mcp_client_does_not_extend_its_thirty_day_grant`.
- Brzeg „odwołany klient traci dostęp od następnego wywołania”: 401 `revoked`, a wiadomości wysłanej po odwołaniu nie ma w sesji. Pozostałe poziomy przetrwały restart.
- Klient z „operate” sparowany przed tą zmianą działa jako Supervised, dopóki właściciel nie połączy go ponownie. Pokazuje to test Rust, nie E2E.

## EXT-04

**`thread` i `project` z wiersza poleceń komputera, na którym działa aplikacja**

Wiersz: EXT-04

Data: 2026-12-23

Rewizja: `9cb32699`

Test: e2e `host-cli.e2e.ts` „EXT-04: thread and project drive the running app from a terminal, with client access off” i „EXT-04: without a provider the default agent replies, asks and is answered”; Rust `host_cli::tests::*` (8) i `client_access::extension_tests::this_computers_own_command_line_calls_without_a_token_and_never_sees_a_private_session`.

Porównanie: `apps/server/src/cli/thread.ts` i `project.ts` wobec `ade/tauri/src/host_cli.rs`. Nazwa programu to plik wykonywalny aplikacji (`ade-tauri`), jak dla istniejących `workflow` i `bots`; polecenie `agent` z `cli/` uruchamia własne sesje i nie wie o sesjach aplikacji.

Kroki: uruchomić aplikację z wyłączonym dostępem klientów i uruchamiać jej plik wykonywalny jako osobny proces na tym samym HOME.

1. `project add . --title`, drugi raz to samo, `project rename`, `project remove` bez `--force` i z nim.
2. `thread start <ścieżka w projekcie> … --wait`; `thread start … -` ze stdin z `--title`, `--provider`, `--model deep`, `--option fast=on`, `--worktree main`, `--wait`, `--json`.
3. `thread show`, `thread list` (także `--project` ze ścieżką worktree), `thread configure` do odczytu i zmiany.
4. Sesja z pytaniem: `start --wait`, `configure --provider`, `send` złej odpowiedzi, `send -` dobrej, zmiana dostawcy po turze i następna wiadomość.
5. `send` w trakcie tury, zatrzymanie tury w oknie, „Send now”.
6. To samo bez `--provider`, z prawdziwym `agent serve`.
7. Zamknięcie aplikacji i `thread list`.

Wynik: przeszło.

- `--wait` drukuje samą odpowiedź, a z `--json` obiekt `threadId`, `runId`, `status`, `reply`, `error`. Kody wyjścia: 0, 1 po błędzie i zatrzymaniu, 2 gdy sesja czeka na odpowiedź. Błąd nie drukuje nic na stdout.
- `--worktree main` założył nowy worktree poza folderem projektu, model i opcja były ustawione w sesji, a wiadomość ze stdin trafiła do niej w całości.
- Brzeg „`configure` dostawcy w trakcie tury jest blokowane”: kod 1 i „once the turn ends”, z atrapą, z agentem pytań i z domyślnym agentem. Po turze zmiana przeszła i następną wiadomość dostał nowy agent.
- Brzeg „`send` w sesji z pytaniem odpowiada na pytanie”: agent dostał `{"size": "large"}` jako odpowiedź, a nie nową wiadomość. Zła odpowiedź wymienia dozwolone i niczego nie wysyła. Domyślny agent dostał „Blue” i dokończył tę samą turę.
- Wiadomość wysłana w trakcie tury czeka nad polem wiadomości. Po zatrzymaniu tury zostaje wstrzymana, a `send --wait` kończy się kodem 1 i mówi, że czeka w kolejce.
- Zmiana nazwy projektu pojawia się w otwartej palecie okna bez odświeżania. Sesja prywatna nie jest widoczna. `project remove --force` zostawia folder i sesje.
- Zamknięta aplikacja: kod 1 i komunikat; polecenie nie uruchamia drugiej kopii.

Ograniczenia, jak przy poleceniu `workflow` z AUTO-11: polecenia wymagają lokalnego gniazda Unix. Na Windows mówią, że trzeba użyć okna, a E2E jest tam pomijane. Przez SSH są odrzucane. Na Linuksie tych poleceń nie uruchomiono. Opcji `--generate-title` z T3 Code nie ma: tytułem jest pierwszy wiersz wiadomości albo `--title`.

## EXT-06

**Narzędzia projektów, sesji, kolejki, żądań, załączników, worktree, preferencji i wyszukiwania**

Wiersz: EXT-06

Data: 2026-12-23

Rewizja: `bf96ed23`

Test: e2e `external-mcp.e2e.ts` „EXT-06: a launch sent again with its clientRequestId starts no second thread, also after a restart”, „EXT-06: projects, worktrees, defaults, attachments and forks are the app's to change only at its level”, „EXT-06: messages an app queued wait above the composer, stop with the turn, and go on one at a time” i „EXT-06: an app answers a question, sends a file and finds the thread again by its text”; Rust `external_mcp::tests::tools::an_app_with_full_access_adds_renames_removes_and_clones_projects_and_sets_the_defaults`, `the_queue_tool_lists_reads_and_changes_what_waits`, `worktrees_forks_force_stop_and_discard_are_one_call_each`, `a_launch_and_configure_pick_the_agent_its_model_and_options_and_never_during_a_turn`, `client_access::queue::tests::*` (3), `client_access::outside::tests::*` (3), `external_mcp::tests::tools::pending_request_answers_a_question_and_never_approves_an_action`, `ade_core::cli_journal::tests::*` (2), `ade_core::store::tests::a_search_finds_a_word_in_a_closed_session_even_across_two_reply_chunks`, `client_access::extension_tests::*`, `client_access::api_tests::a_session_asked_for_twice_under_one_request_id_starts_once`; vitest `host-queue.test.tsx`.

Porównanie: `toolkits/project`, `thread`, `orchestrator`, `attachment`, `environment` i `worktree` (`tools.ts`, `handlers.ts`) wobec `external_mcp/tools.rs`, `client_access/outside.rs` i `client_access/queue.rs`. Nazwy zaczynają się od `agent_` zamiast `t3_`.

Kroki:

1. `agent_thread_launch` dwa razy naraz z tym samym `clientRequestId`, trzeci raz po turze i zmianie nazwy, czwarty po restarcie aplikacji. Do tego inny identyfikator i ten sam identyfikator od drugiej aplikacji.
2. Projekty: `create` (istniejący folder, brakujący bez zgody i ze zgodą), `update`, `clone` z lokalnego repozytorium, `delete` bez `force` i z nim. `create` i `agent_environment_preferences_update` także od aplikacji Read only i Auto.
3. `agent_environment_read`, zmiana dwóch preferencji, `agent_worktree_list`, uruchomienie w nowym worktree, w istniejącym i w folderze, który nim nie jest.
4. Załącznik: przygotowanie, wysłanie po HTTP, próba usunięcia przez inną aplikację, usunięcie. `agent_thread_transfer` (`fork`, `status`). `agent_thread_force_stop` tury, która się nie kończy.
5. Kolejka: trzy wiadomości w trakcie tury, `reorder`, `edit`, `list` i `cancel` od aplikacji Read only, usunięcie w oknie, `interrupt`, „Send now”.
6. Z domyślnym agentem (`agent serve`): pytanie agenta odczytane i odpowiedziane przez `agent_pending_request`, próba odpowiedzi od aplikacji Read only i odpowiedzi drugi raz, plik wysłany przez `agent_thread_send_attachments`, `agent_thread_search`, restart aplikacji i ponowne `agent_thread_search` oraz `agent_thread_read` bez otwierania sesji.

Wynik: przeszło.

- Brzeg „`t3_thread_launch` deduplikuje po `clientRequestId`”: wszystkie cztery wywołania zwróciły ten sam `threadId`, na dysku jest jedna sesja, a wiadomość jest w niej raz. Ponowienie nie cofnęło nowej nazwy. Inny identyfikator i druga aplikacja dały osobne sesje.
- Aplikacja poniżej Full access nie widzi narzędzi zmiany projektów i dostaje `capability_denied`. Usunięcie projektu archiwizuje go: folder i sesje zostają, a nowa sesja w nim jest odrzucana.
- Wiadomości w kolejce są nad polem wiadomości z nazwą aplikacji. Po zatrzymaniu tury są wstrzymane i nic nie idzie do agenta; po „Send now” idą po jednej na turę, w ustawionej kolejności.
- `inUse` w `agent_worktree_list` znaczy, że w worktree trwa teraz tura. E2E pokazało `false` po turze; `true` pokazują tylko testy Rust.
- Odpowiedź na pytanie trafiła do agenta i zakończyła tę samą turę; aplikacja Read only dostaje `capability_denied`, a druga odpowiedź jest odrzucana. Zgody na polecenia nie są wystawiane.
- Test z domyślnym agentem wykrył lukę: wiadomości jego sesji są tylko w dzienniku CLI (`~/.agents/sessions`), więc wyszukiwanie ich nie znajdowało, także w oknie, a po restarcie `agent_thread_read` zwracał pustą sesję. Teraz oba czytają dziennik, bez uruchamiania agenta i bez wiadomości cofniętych.

Czego aplikacja z zewnątrz nie dostaje: `t3_worktree_handoff` i narzędzia kontekstu wątku są w T3 Code tylko dla agentów wewnątrz, a `t3_thread_import` tylko dla połączonych środowisk; tak samo jest tutaj. `t3_thread_group`, w T3 Code zależne od przełącznika w Labs, nie ma odpowiednika w ADE. Preferencje obejmują tryb nowych sesji, start worktree z `origin`, aktywność w tle i styl opisów commitów; sprawdzania aktualizacji dostawców ADE tu nie wystawia.
