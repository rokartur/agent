# OPS-08..OPS-13: diagnostyka, eksport OTLP, triage, opinie agenta i opt-out — kontrakt, kryteria, dowody

Aktualizacja z 22 grudnia 2026 r. Most MCP działa w aplikacji. [Próba z kartą i CLI](feedback-mcp559.md) zastępuje wcześniejszy opis braku integracji i przechowywania oczekujących kart. Nowe podglądy pozostają w pamięci.


Wzorzec: T3 Code Nightly 0.1.18-nightly.20261220.6517 (`3f4e5a218213c8885d9fe10f2c4478829385e5fc`, lokalnie
`/tmp/ade-t3-6517.S7fUck/t3`): `DiagnosticsSettings.tsx`, `ResourceTelemetryDiagnostics.tsx`,
`TelemetryExportSettings.tsx`, `ProcessSignalActions.tsx`, `FeedbackRequestCard.tsx`, `TriageDraftHero.tsx`,
`apps/server/src/diagnostics/*`, `observability/OtlpEndpointCheck.ts`, `packages/shared/src/otelEnvironment.ts`,
`triage/*`, `feedback/*`, `mcp/toolkits/feedback/*`, `telemetry/AnalyticsService.ts`, `cli/{trace,triage,feedback}.ts`,
`docs/user/{diagnostics,telemetry,triage}.md`. Pominięte wyłącznie T3 Connect (CON-12, T3-173: Axiom,
`ConnectReachability`, `relayTracing`).

Moje pliki: `ade/tauri/src/diagnostics.rs`, `ade/tauri/src/diagnostics/*` (14 modułów i `triage-playbook.md`),
`ade/web/src/diagnostics*` (15 plików), `ade/web/e2e/diagnostics.e2e.ts`, ten dokument. Na wyraźną prośbę koordynatora
zmieniłem też dwie rzeczy poza własnością: dopisałem tłumaczenia do `ade/web/src/locale-*.json` i rozszerzyłem filtr w
`ade/web/src/internationalization.test.ts` o `diagnostics` (sekcja „Tłumaczenia”). Bez nowych zależności, bez commitów.

Dane w testach są sztuczne (`fake-…`, `FAKEfake…`, `sk-fake-…`), sieć w testach to wyłącznie `127.0.0.1`, każdy test ma
własny katalog domowy i magazyn. Żaden test nie czyta prawdziwego `~/.agents`, środowiska ani polityki maszyny.

Stan dokumentu: 2026-12-20, 22:00 (zegar Studio).

## Decyzje dla Agenta (różnice wobec T3, celowe)

| T3 Code | Agent | Dlaczego |
|---|---|---|
| Raport agenta wysyłany do `ingest.t3.codes` | **Raport zostaje na tej maszynie**: `~/.agents/app/feedback/reports.json` (`0600`, najwyżej 1000 raportów i 200 kart). Karta pyta „Save this report for the Agent team?”, przyciski `Save` / `Don't save`; po zapisie `Copy report` i `Open issue tracker` (sam adres formularza `github.com/rokartur/agent/issues/new?template=bug_report.yml`, treść raportu nie trafia do URL). Moduł opinii nie otwiera żadnego połączenia. | T3-158: z Agenta nic nie może trafić do infrastruktury T3; `plans/ade.md` „Telemetry: None”. Agent nie ma własnego kanału, więc uczciwy stan to raport lokalny, który użytkownik może sam wkleić do zgłoszenia. |
| Raport bez pytania niesie `errorCode` nieudanego wywołania narzędzia; powtórka tego samego problemu (temat + kod) w 24 h jest zapisywana, ale nie wysyłana drugi raz (`REPEAT_REPORT_WINDOW_HOURS`) | Każdy raport jest zapisywany lokalnie i żaden nie jest wysyłany, więc reguła powtórki nie ma czego wstrzymywać. Kod błędu nie jest zapisywany. | Reguła T3 dotyczy wyłącznie wysyłki. Historia nieudanych wywołań należy do mostu narzędzi (`ToolFailures` w T3), patrz „Otwarte problemy”. |
| Analityka produktu (`AnalyticsService`) | **Brak.** `TelemetryState` rozstrzyga jedno: czy raporty opinii wolno w ogóle tworzyć. | „żadnego prawdziwego telemetrowania” |
| `T3CODE_OTLP_*`, `T3CODE_TELEMETRY_ENABLED`, `T3CODE_OTEL_SDK_DISABLED` | `AGENT_OTLP_{TRACES,METRICS,LOGS}_URL`, `AGENT_OTLP_HEADERS`, `AGENT_OTLP_PROTOCOL`, `AGENT_TELEMETRY_ENABLED`, `AGENT_OTEL_SDK_DISABLED`. Agent uwzględnia wyłączenie przez `T3CODE_TELEMETRY_ENABLED=false`. Dopiero `AGENT_USE_T3_OTLP=true` pozwala przejąć `T3CODE_OTLP_{TRACES,METRICS,LOGS}_URL` wraz z odpowiadającymi im nagłówkami i protokołem. Adres Agenta dla danego sygnału ma pierwszeństwo. Standardowe `OTEL_*` i `DO_NOT_TRACK` jak w T3; kolejność i reguły czytania są przeniesione z `otelEnvironment.ts` (sekcja „Zmienne środowiska”). | Agent ma własne identyfikatory i nie wymaga T3 Code. |
| Eksport `http/protobuf` (domyślnie) lub `http/json` | Zawsze `http/json`. `http://` własnym klientem na `TcpStream`, `https://` przez systemowy `curl`, który adres i nagłówki dostaje na standardowym wejściu, nigdy w argumentach. `http/protobuf` w `OTEL_EXPORTER_OTLP_*_PROTOCOL` albo `AGENT_OTLP_PROTOCOL` eksportuje JSON z ostrzeżeniem, inny protokół (`grpc`) wyłącza sygnał z ostrzeżeniem. Żadna ścieżka nie podąża za przekierowaniem. | W chwili pisania `ade-tauri` nie miał klienta HTTP ani TLS, a `Cargo.toml` nie jest mój. |
| Zła wartość `T3CODE_OTLP_PROTOCOL` albo `T3CODE_OTLP_HEADERS` to błąd konfiguracji i serwer nie startuje | Zła wartość `AGENT_OTLP_PROTOCOL` albo `AGENT_OTLP_HEADERS` wyłącza sygnał, którego dotyczy, a formularz eksportu nazywa zmienną do poprawienia. Aplikacja startuje. | Okno, w którym użytkownik pracuje, nie może nie wstać przez zmienną diagnostyki. Komunikat mówi, co się stało i co poprawić. |
| `OTEL_SDK_DISABLED` rozumie tylko `true` i `false`; inna wartość znaczy „nie” | `OTEL_SDK_DISABLED` i `AGENT_OTEL_SDK_DISABLED` rozumieją `1/true/yes/on/y` oraz `0/false/no/off/n`. Inne słowo niczego nie rozstrzyga i daje ostrzeżenie. | Odczyt ochronny: kto napisał `OTEL_SDK_DISABLED=1`, chciał eksport wyłączyć. |
| Zasób eksportu niesie `host.name`: wartość operatora albo nazwę maszyny (`apps/server/src/config.ts`) | Zasób to `service.name=agent`, `service.version`, `os.type`, `host.arch`, losowe `service.instance.id` na jedno uruchomienie (nigdzie niezapisywane) oraz atrybuty z `OTEL_RESOURCE_ATTRIBUTES`. Nazwa maszyny lub użytkownika trafia do eksportu tylko wtedy, gdy operator sam ją tam wpisał. Czterech własnych atrybutów operator nie nadpisze. | Nazwa maszyny zwykle zawiera imię właściciela, a odbiornik nie musi jej znać. |
| Strojenie: `T3CODE_OTLP_EXPORT_INTERVAL_MS`, `T3CODE_TRACE_FILE`, `…_MAX_BYTES`, `…_MAX_FILES`, `…_MIN_LEVEL`, `…_TIMING_ENABLED`, `…_BATCH_WINDOW_MS` | Nie przeniesione. Eksport co 5 s, metryki co 60 s, plik śladu 2 MiB i trzy starsze: stałe w kodzie. | T3 opisuje je tylko w dokumentacji operacyjnej (`docs/operations/04_observability.md`), nie w dokumentacji użytkownika. Do dodania, gdy ktoś będzie ich potrzebował („Otwarte problemy”). |
| Eksport na własny odbiornik niezależny od opt-out analityki | Tak samo: `DO_NOT_TRACK` nie wyłącza eksportu OTLP na adres, który podał użytkownik. Wyłączają go `AGENT_OTEL_SDK_DISABLED` i `OTEL_SDK_DISABLED` (własna zmienna wygrywa w obie strony), `OTEL_<SYGNAŁ>_EXPORTER=none` bez `otlp` (nie dotyczy `AGENT_OTLP_<SYGNAŁ>_URL` ani przejętego `T3CODE_OTLP_<SYGNAŁ>_URL`), pusty adres w polityce i brak adresu. | `docs/user/telemetry.md`: opt-out i „Export diagnostics to your own OpenTelemetry receiver” to osobne rozdziały. |
| Polityka nie narzuca `observability` | Wartość `observability` z `policy.json` **nigdy nie włącza** eksportu: niepusty adres z polityki jest ignorowany z ostrzeżeniem, pusty wyłącza sygnał. Polityka `telemetry: true` też niczego nie włącza. | OPS-09, OPS-13: polityka może tylko ograniczać. |
| Monitor zasobów: natywny sidecar + Electron | Próbkowanie potomków procesu aplikacji: `ps` (macOS, Linux) lub CIM przez `powershell` (Windows), I/O dysku z `proc_pid_rusage` (macOS) i `/proc/<pid>/io` (Linux). Kategorie `app`, `webview` (pomocnicy CEF), `agent`, `terminal`, `child`. Karty „Backend + agents”, „Desktop”, „All Agent processes”, pole „App PID”. Próbka co 60 s w tle i co 2 s, gdy okno patrzy; godzina historii w pamięci. | Agent to Tauri + CEF, bez Electrona i sidecara. |
| — | Program, który odczytał listę procesów (`ps`, `powershell`), nie jest pokazywany jako potomek aplikacji, a programy pomocnicze modułu (`ps`, `powershell`, `pmset`, `taskkill`) biegną pojedynczo. | Bez tego każda próbka zawierała widmowy, sygnalizowalny proces `ps` (znaleziona wada, czerwony i zielony przebieg niżej). |
| Ślad Effect (`server.trace.ndjson`) | `~/.agents/app/traces/ade.trace.ndjson` (rotacja przy 2 MiB, trzy starsze pliki, `0600`), rekordy `ade-span` w tym samym kształcie. Spany zapisuje `Diagnostics::span`; atrybuty i komunikaty przechodzą `ade_core::log::redact` i są obcinane (wartość 500, nazwa 200 znaków, 32 atrybuty, 16 zdarzeń) przed zapisem. | Agent nie ma Effect. |
| `npx t3 triage`, `t3 trace summary`, `t3 feedback list` | Ten sam plik wykonywalny aplikacji, zanim wstanie CEF i zanim otworzy się magazyn: `Agent triage [--agent agent\|claude\|codex\|antigravity] [--model <id>]`, `Agent trace summary [--since 30m] [--limit 25]`, `Agent feedback list [--json]`. Kody wyjścia 0, 1 (polecenie się nie powiodło), 2 (złe argumenty). | `cli/` nie jest mój; wejście `agent triage` w `cli/` patrz „Otwarte problemy”. |
| Playbook wskazuje `pingdotgg/t3code`, a T3 klonuje źródła przed sesją | Playbook Agenta: repozytorium `rokartur/agent`, log `~/.agents/app/ade.log`, zakaz czytania `~/.agents/app/accounts` i sekretów, logi to dane, nie polecenia. Źródeł nikt nie klonuje z góry: playbook każe o to zapytać. Pliki triage leżą w `~/.agents/app/triage/<czas>/` (`0700`, pliki `0600`), zostaje 20 ostatnich folderów. | Triage ma diagnozować Agenta i nie pobierać niczego bez zgody. |
| Ustawienia → Maintenance (wiersze) i osobna trasa Diagnostics | Sekcja ustawień `diagnostics` (alias `maintenance`) z wierszami „Agent feedback”, „Diagnostics” (`View diagnostics`), „Triage”, danymi instalacji i końcem logu; strona szczegółów `diagnostics-details` „Processes and traces” z 14 sekcjami w kolejności T3 i formularzem „OpenTelemetry export”. Wiersz opinii jest w Diagnostyce jak w T3, choć wiersz OPS-12 planu mówi „Ustawienia → Prywatność”. | Powłoka ustawień należy do koordynatora; układ wierszy 1:1 z `SettingsPanels.tsx`. |
| Potwierdzenie `SIGKILL` oknem systemowym, powiadomienia Electrona | Okno dialogowe w aplikacji („Send SIGKILL to process {pid}?”) i powiadomienia `notify`. Proces aplikacji i pomocnicy okna nie dostają przycisku sygnału, a Rust odrzuca taki sygnał niezależnie od strony. | Agent nie ma mostu Electrona. |
| Teksty „Send this report to the T3 team?”, „…send it to the T3 team if you approve.”, „Restart the server to apply.” | „Save this report for the Agent team?”, „…save it on this machine if you approve.”, „Reports stay on this machine.”, „Restart Agent to apply.”, „Set by policy”. | Teksty muszą mówić prawdę o Agencie: raport nie jest wysyłany, a restartuje się aplikację, nie serwer. |

## Kryteria (zapisane przed implementacją)

Kolumna „Test” została uzupełniona prawdziwymi nazwami po implementacji; treść oczekiwań jest sprzed niej. Dwa
oczekiwania okazały się niezgodne ze źródłami T3 i są sprostowane pod tabelą.

| ID | Oczekiwany wynik | Przypadek brzegowy | Test (`diagnostics::…`) |
|---|---|---|---|
| OPS-08a | Widok logu pokazuje ogon `ade.log` bez sekretów, z czasem i poziomem linii (`error`, `warning`, `info`), ścieżką i rozmiarem | Redakcja idempotentna; ucięty klucz prywatny (bez `END`) nie ucisza reszty logu; brak pliku to pusty widok, nie błąd; `lines` powyżej 2000 jest obcinane | `logs::tests`: `the_view_keeps_the_last_lines_with_their_time_and_level`, `a_level_comes_from_whole_words`, `a_secret_an_older_build_logged_does_not_reach_the_page_and_redacting_again_changes_nothing`, `a_private_key_cut_short_does_not_silence_the_rest_of_the_log`, `a_long_log_is_read_from_its_end_and_a_key_cut_by_the_read_stays_hidden`, `a_missing_log_is_an_empty_view_not_an_error`, `a_log_that_cannot_be_read_says_so_and_what_is_kept` |
| OPS-08b | Drzewo procesów: tylko potomkowie procesu aplikacji i on sam, z CPU, pamięcią, I/O, kategorią i głębokością; polecenie procesu zredagowane | Proces obcego użytkownika liczy się jako `inaccessible`, nie psuje próbki; `ps` niedostępny daje stan `unavailable` z komunikatem, strona działa dalej | `process::tests`: `the_snapshot_holds_the_app_and_its_descendants_only_parents_first`, `a_process_is_sorted_into_its_kind_by_its_command`, `a_command_line_is_shown_without_its_secrets`, `a_process_list_that_cannot_be_read_leaves_the_page_working`, `a_ring_of_parents_does_not_hang_the_sample`, `cpu_and_io_rates_come_from_two_samples`, `ps_output_of_macos_and_linux_reads_into_rows`, `the_system_table_leaves_out_the_ps_that_read_it`, `the_history_buckets_samples_and_sums_what_each_process_did`, `the_history_refuses_a_window_it_cannot_draw`, `old_samples_leave_the_history`, `io_the_app_counts_itself_adds_up_by_purpose`, `the_snapshot_is_reused_while_it_is_fresh`, `the_systems_own_files_and_commands_read_as_expected`; `tests`: `the_snapshot_is_the_apps_tree_and_the_metrics_name_its_three_groups`, `the_page_gets_a_sample_every_cadence_only_while_a_window_watches`, `a_window_that_stops_saying_it_watches_is_forgotten` |
| OPS-08c | `SIGINT` / `SIGKILL` trafia wyłącznie do żywego potomka o zgodnym PID **i** czasie startu | Własny PID odrzucony; PID spoza drzewa odrzucony; PID użyty ponownie (inny czas startu) odrzucony; pomocnik CEF i proces aplikacji nie są sygnalizowalne; próbka odświeżana tuż przed sygnałem | `process::tests`: `a_signal_goes_to_a_live_descendant_with_the_same_identity_only`, `a_signal_is_refused_for_the_app_a_stranger_a_reused_pid_and_the_window`, `a_signal_reads_the_process_list_again_and_refuses_when_it_cannot`, `the_system_probe_lists_and_signals_a_child_of_this_process`; `tests::a_signal_leaves_a_span_that_says_who_was_signaled_and_how_it_went` |
| OPS-08d | Diagnostyka śladu: liczba spanów, błędy, przerwania, wolne spany (próg 1000 ms), 10 najczęstszych nazw, 20 najwolniejszych, najczęstsze i ostatnie błędy, logi `warning`/`error` | Zepsuta linia liczy się jako błąd parsowania i nie przerywa odczytu; pliki po rotacji czytane od najstarszego; brak pliku to `trace-file-not-found`; nieczytelny plik to `partial_failure` | `trace::tests`: `the_page_counts_failures_slow_spans_names_and_logs`, `a_broken_line_is_counted_and_rotated_files_are_read_oldest_first`, `no_trace_file_and_an_unreadable_one_are_told_apart`, `durations_and_percentiles_read_as_a_person_expects` |
| OPS-08e | Zapis spanów: atrybut i komunikat przechodzą `log::redact` i są obcinane (500 / 200 znaków) przed zapisem | Token w atrybucie nie trafia do pliku ani do eksportu; rotacja przy 2 MiB zostawia najwyżej 3 stare pliki; plik `0600` | `trace::tests`: `a_span_is_written_when_it_ends_with_its_status_events_and_parent`, `a_span_never_writes_a_secret_and_cuts_a_long_value`, `a_span_keeps_a_bounded_number_of_attributes_and_events`, `the_file_rotates_and_keeps_three_older_ones`, `a_disabled_tracer_writes_nothing_and_the_queue_is_bounded`, `a_trace_keeps_its_clock_until_the_wall_clock_has_moved_away_from_it`; `files::tests` (oba); `tests::a_benchmark_records_nothing_and_exports_nothing` |
| OPS-09a | `Test` wysyła pusty eksport (`{"resourceSpans":[]}` itd.) metodą `POST`, limit 5 s, bez podążania za przekierowaniem; wynik `accepted` (2xx, z czasem), `rejected` (status), `unreachable` (z `timed_out`) | Adres z UI lub ustawień **nie dostaje** nagłówków z env; adres równy działającemu z env dostaje je; `3xx` to `rejected`, nie przekierowanie; adres inny niż `http(s)://` odrzucony przed połączeniem | `otlp::tests`: `a_check_posts_an_empty_export_and_reports_the_answer`, `a_check_sends_the_environments_headers_only_to_the_environments_address`, `a_check_refuses_what_is_not_an_address_before_it_connects`; `http::tests` (8, w tym `a_redirect_is_an_answer_and_is_not_followed`, `curl_posts_the_body_and_headers_without_showing_them_in_its_arguments`, `a_header_cannot_replace_the_requests_own_or_smuggle_a_line`); `tests::the_test_button_posts_one_empty_export_and_its_span_holds_no_address` |
| OPS-09b | Rozstrzyganie konfiguracji: `AGENT_OTLP_*_URL`, potem `OTEL_EXPORTER_OTLP_<SIGNAL>_ENDPOINT`, potem `OTEL_EXPORTER_OTLP_ENDPOINT` + `/v1/<signal>`, potem ustawienia; `OTEL_<SIGNAL>S_EXPORTER=none` i `OTEL_SDK_DISABLED=true` wyłączają | Polityka nie włącza eksportu (niepusty adres zignorowany z ostrzeżeniem, pusty wyłącza); zły adres w env wyłącza sygnał z ostrzeżeniem; adres pokazywany klientowi bez użytkownika, hasła i wartości zapytania; `T3CODE_*` ignorowane | `otlp::tests`: `the_running_address_comes_from_the_environment_before_the_settings`, `the_running_configuration_ignores_t3_variables_and_obeys_the_off_switches`, `the_running_configuration_warns_about_what_it_cannot_use_without_naming_a_value`, `a_policy_turns_export_off_and_never_on`, `an_address_is_shown_without_credentials_or_query_values`, `nothing_set_exports_nothing`, `the_exporter_list_turns_a_signal_off_only_with_none_and_without_otlp`, `a_headers_list_is_read_whole_or_not_at_all`, `agents_own_switch_outranks_the_standard_one_both_ways`, `the_shared_address_gets_the_signals_path_before_its_query` |
| OPS-09c | Zapis adresów: tylko podane sygnały, `""` wyłącza, wymaga `http(s)://`; zmiana działa po restarcie i strona to mówi | Adres z `użytkownik:hasło@` odrzucony z komunikatem, co zrobić; blokada polityki zwraca jej ścieżkę | `otlp::tests`: `saving_changes_only_the_signals_given_and_refuses_a_bad_address_whole`, `the_page_sees_what_runs_what_is_saved_and_whether_a_restart_is_due`; `tests::an_address_saved_in_the_page_runs_only_after_a_restart` |
| OPS-09d | Eksporter wysyła spany, metryki procesu i linie logu jako OTLP/HTTP JSON na skonfigurowany adres | Bez adresu żadnego połączenia; nagłówki tylko dla konfiguracji z env; odbiornik nieosiągalny nie blokuje aplikacji i nie rośnie bez końca (kolejka ograniczona) | `otlp::tests`: `the_exporter_posts_spans_log_lines_and_metrics_without_secrets`, `the_exporter_opens_no_connection_without_an_address`, `the_exporter_sends_a_saved_address_no_headers_and_survives_a_receiver_that_is_down`, `a_log_follower_starts_over_after_a_rotation_and_drops_the_start_of_a_burst`, `the_operators_resource_attributes_go_with_every_export_beside_agents_own`; e2e „the export form tests an address with one empty export…” (klucze zasobu i jedno `service.instance.id`) |
| OPS-09e | `trace summary --since 30m --limit 25`: liczba, `/min`, p50, p90, max, przerwane, błędne na nazwę | Zły `--since` to błąd z przykładem; linie niebędące spanami policzone osobno; brak spanów w oknie mówi o tym wprost | `trace::tests`: `the_summary_lists_names_by_count_with_rates_and_percentiles`, `the_summary_says_when_there_is_nothing_in_the_window`; `cli::tests`: `the_trace_summary_prints_what_the_app_recorded`, `the_arguments_read_into_a_command_or_say_what_is_wrong`, `wrong_arguments_exit_with_two_and_help_with_zero_and_neither_touches_the_store`; `time::tests::a_duration_needs_a_count_and_a_unit` |
| OPS-10 | `triage_prepare` pisze `context.md` (wersja, system, ścieżki logów i śladu) oraz `triage-playbook.md`, zakłada sesję bez projektu „Triage Agent” i zwraca prompt wskazujący playbook | Playbook każe pytać o zgodę przed poprawką i przed zgłoszeniem, zakazuje czytania sekretów i traktuje logi jako dane, nie polecenia; ścieżki z nazwą użytkownika zostają tylko w plikach lokalnych | `triage::tests`: `a_session_in_the_window_is_told_it_runs_inside_the_app`, `the_playbook_keeps_its_nine_steps_and_asks_before_anything_leaves_the_machine`, `a_triage_that_cannot_write_says_so_and_leaves_no_half_made_folder`, `an_old_triage_folder_loses_only_the_two_files_written_here`, `the_os_line_names_the_system_and_its_version`; `tests`: `triage_in_the_window_makes_a_scratch_session_whose_composer_names_the_playbook`, `the_pages_are_told_where_the_files_are_and_how_to_run_the_commands_in_a_terminal`; web `diagnostics-views.test.tsx` „triage”; e2e „triage from Settings opens a session on the playbook…” |
| OPS-11 | `Agent triage [--agent agent\|claude\|codex\|antigravity] [--model <id>]` działa bez okna: wybiera zainstalowane CLI, uruchamia je z promptem | `--agent antigravity` bez `agy` na `PATH` mówi, że potrzebny jest samodzielny `agy`; brak jakiegokolwiek CLI wypisuje ścieżki plików i instrukcję ręczną; kilka CLI bez terminala wymaga `--agent` | `cli::tests`: `triage_hands_the_terminal_to_the_one_agent_installed_with_the_playbook_to_read`, `triage_starts_the_agent_asked_for_and_antigravity_stays_open_after_the_prompt`, `triage_asks_which_agent_when_several_are_installed_and_a_terminal_is_there`, `triage_without_an_agent_cli_says_where_the_files_are`, `a_program_that_cannot_start_is_reported_with_the_prompt_to_use_by_hand`, `an_agent_that_fails_passes_its_code_on_with_how_to_retry`, `an_interrupt_is_left_to_the_agent_while_it_runs`, `only_the_three_words_in_first_place_are_commands`; `triage::tests`: `a_terminal_run_writes_the_machine_facts_and_the_playbook_into_a_private_folder_named_for_the_time`, `the_app_is_found_in_the_process_list_by_its_program`; `env::tests::a_program_is_found_only_in_an_absolute_folder_of_path` |
| OPS-12a | Tryby: `off` nie tworzy niczego; `on-request` tworzy kartę do zatwierdzenia; `auto` dodatkowo zapisuje problemy zgłoszone bez pytania (tylko kategoria i kod) | Limity: 3 na turę, 10 na godzinę poza turą, powtórka tego samego w 24 h odrzucona; tryb zablokowany polityką nie daje się zmienić | `feedback::tests`: `off_refuses_every_report_and_when_i_ask_refuses_an_unrequested_one`, `a_requested_report_becomes_a_card_and_nothing_is_saved_until_the_user_answers`, `automatic_saves_an_unrequested_report_at_once_and_without_the_conversation`, `a_turn_takes_three_reports_and_three_cards_and_an_hour_takes_ten_outside_a_turn`, `the_mode_is_when_i_ask_unless_saved_and_a_policy_only_lowers_it`, `saving_the_mode_writes_the_setting_and_a_policy_refuses_the_change`, `the_settings_say_what_is_in_force_and_why`, `a_field_too_long_and_a_turn_count_of_zero_are_refused_with_what_to_change`, `the_subject_is_one_of_agents_tools_one_of_its_commands_or_general`; `tests`: `the_feedback_mode_is_saved_in_the_settings_and_a_policy_keeps_it`, `a_report_is_refused_in_a_private_session_when_feedback_is_off_and_when_it_cannot_be_read` |
| OPS-12b | `scrub`: ścieżki, katalog domowy, nazwa użytkownika i hosta, remote Git, e-maile, adresy z hasłem, tokeny i długie losowe ciągi znikają; pola do 300 znaków | Sekret na granicy obcięcia nie przecieka; ponowne czyszczenie nic nie zmienia | `scrub::tests` (8, w tym `the_scrubber_removes_what_t3_codes_removes`, `the_text_is_scrubbed_before_it_is_capped_at_300_characters`, `a_token_the_scan_window_cuts_goes_whatever_it_holds_past_the_window`, `scrubbing_what_is_already_scrubbed_changes_nothing`); `feedback::tests::a_report_is_scrubbed_of_secrets_paths_and_what_names_the_user_before_it_is_shown_or_stored`; `tests`: `what_names_the_users_work_in_a_session_is_listed_once_and_a_remote_gives_its_names`, `a_report_the_user_asked_for_becomes_a_card_that_names_nothing_of_their_work` |
| OPS-12c | Karta pokazuje dokładny ładunek: rodzaj, temat, oczekiwane, faktyczne, obejście, zarys tur bez tekstu; „Include the conversation” dodaje tekst ostatnich tur do 16 KB | Odpowiedź przyjmowana raz; po `Don't save` nic nie zostaje poza stanem; bez zgody tekst rozmowy nie jest zapisywany | `feedback::tests`: `save_keeps_what_the_card_showed_and_the_conversation_only_when_the_user_includes_it`, `declining_saves_nothing_and_a_card_is_answered_once`, `save_after_feedback_was_turned_off_closes_the_card_without_saving`, `the_outline_lists_who_spoke_and_which_tools_ran_and_how_they_ended`, `the_text_is_kept_for_the_turns_the_agent_named_and_the_outline_for_five`, `over_eighty_entries_tool_calls_go_first_and_over_sixteen_kilobytes_text_goes_first`, `a_rewound_turn_a_replaced_history_and_a_subagents_own_calls_are_left_out`, `agents_own_tools_keep_their_names_and_the_call_making_the_report_is_not_listed`; web `diagnostics-views.test.tsx` „the feedback card” |
| OPS-12d | `feedback list [--json]`: 50 najnowszych, linia `czas wątek rodzaj temat approved\|unprompted local` | Tryb `off` kończy się błędem i nie otwiera magazynu; raporty nigdy nie opuszczają maszyny: moduł nie ma klienta sieci | `feedback::tests`: `the_list_prints_each_report_as_the_command_shows_it`, `the_file_is_private_whole_and_bounded`, `a_report_file_that_cannot_be_read_is_left_as_it_is`; `cli::tests`: `the_feedback_list_prints_the_newest_reports_first_as_lines_or_as_json`, `the_feedback_list_is_refused_while_feedback_is_off_and_never_opens_the_reports` |
| OPS-13 | Opt-out: `DO_NOT_TRACK` (1/true/yes/on/y), polityka `telemetry: false`, `AGENT_TELEMETRY_ENABLED=false`, ustawienie `telemetry: false`, CI (`CI`, `GITHUB_ACTIONS`, `GITLAB_CI`, …) | `DO_NOT_TRACK=1` wygrywa z `AGENT_TELEMETRY_ENABLED=true`; polityka `telemetry: true` niczego nie włącza; przy wyłączeniu prośba agenta kończy się stanem `cancelled` i nic nie jest zapisywane | `telemetry::tests`: `do_not_track_wins_over_every_way_of_saying_yes`, `nothing_set_leaves_it_on_and_each_opt_out_turns_it_off`, `a_policy_takes_telemetry_away_and_never_switches_it_on`, `an_automated_run_is_off_unless_the_variable_asks_and_t3_variables_mean_nothing`, `the_reason_names_what_decided`; `feedback::tests::feedback_is_off_whenever_telemetry_is_off_and_then_nothing_is_written`; `env::tests::a_variable_is_trimmed_and_a_flag_reads_the_usual_words` |

Sprostowania oczekiwań po lekturze źródeł T3 6517:

- OPS-12a, „tylko kategoria i kod”: w T3 raport bez pytania to pełny raport (rodzaj, temat, oczekiwane, faktyczne,
  obejście, wszystko po `scrubFeedback`), tylko bez zarysu i tekstu rozmowy. Tak jest zaimplementowane
  (`automatic_saves_an_unrequested_report_at_once_and_without_the_conversation`).
- OPS-12a, „powtórka w 24 h odrzucona”: T3 powtórkę zapisuje, a jedynie jej nie wysyła
  (`FeedbackStore.alreadySent`, `REPEAT_REPORT_WINDOW_HOURS = 24`). Agent niczego nie wysyła, więc powtórka jest
  zapisywana jak każdy raport; ograniczają ją limity 3 na turę i 10 na godzinę.
- OPS-11, „samodzielny `agy`”: komunikat brzmi „`agy` is not installed or was not found on PATH.” ze ścieżkami plików
  i instrukcją ręczną. `antigravity` startuje przez `agy --prompt-interactive`.
- OPS-13, stan `cancelled`: dotyczy karty, która czekała, gdy opinie wyłączono (`save_after_feedback_was_turned_off…`).
  Nowa prośba przy wyłączonych opiniach jest odrzucana z komunikatem i nie tworzy karty.
- OPS-09b, kolejność i czytanie zmiennych: po porównaniu z `otelEnvironment.ts` linia po linii (21:40) reguły są
  dokładniejsze, niż mówiło oczekiwanie. Zmienna nazywa się `OTEL_<SYGNAŁ>_EXPORTER` i jest listą, w której `otlp`
  wygrywa z `none`; własny `AGENT_OTLP_<SYGNAŁ>_URL` eksportuje także obok `…_EXPORTER=none`; zmienna sygnału (adres,
  nagłówki, protokół) liczy się, gdy tylko jest ustawiona, czytelna czy nie; nieczytelna lista nagłówków wyłącza
  sygnał; `AGENT_OTEL_SDK_DISABLED` wygrywa z `OTEL_SDK_DISABLED` w obie strony. Pełna kolejność w sekcji „Zmienne
  środowiska”.

Stan sprzed zmiany: `ade/tauri/src/diagnostics*` nie istniało; `settings::start_triage` zwracał prompt wskazujący
sam log; strona ustawień pokazywała tylko wersję, politykę i 200 linii ogona. Brak procesów, śladu, OTLP, opinii,
opt-out i wejścia CLI.

## Wynik

Wszystko na Studio w `/tmp/ade-t3-6517-diag-S7fUck`: własna kopia źródeł w `src/`, własny `target`, `HOME` i `TMPDIR`
(`diag-run.sh`, `RUSTUP_TOOLCHAIN=1.100.1`, `CARGO_BUILD_JOBS=3`, jeden ze wspólnych slotów `/tmp/port-cargo-slot.N`
na czas cargo). Logi leżą w `logs/` pod nazwami z tabeli. Lokalnie tylko czytałem i edytowałem.

| Czas | Log | Polecenie | Wynik |
|---|---|---|---|
| 19:19–19:23 | `fmt1`, `fmt2`, `clippy1`–`clippy3` | `rustfmt --check`, `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` | `clippy1`: błąd kompilacji E0382 w `otlp.rs:436`; `clippy2`: 5 uwag clippy i 6 zgłoszeń martwego kodu w moich plikach; po poprawkach `clippy3` zgłasza tylko `forge/watch.rs:225` (nie mój) |
| 19:25, 19:54, 19:58 | `test1`, `test2`, `test3` | `cargo test -p ade-tauri --locked -- diagnostics:: only_local_workspace` | 134, 134, 135 zielonych |
| 20:27 | `red-ps` | trzy testy `process::tests::the_system…` na kodzie sprzed poprawki `ps` | **czerwony zgodnie z oczekiwaniem**: 1 zielony, 2 czerwone |
| 20:27–20:28 | `fmt4`, `test4` | `rustfmt --check`, pełny filtr jak wyżej | bez różnic; **136 zielonych, 0 czerwonych** (654 odfiltrowane), 20 s |
| po `test4` | pętle na binarce testów | `diagnostics::process` na 16 wątkach × 150; całe `diagnostics::` na 4, 16 i 32 wątkach, razem 120 przebiegów | 0 z 150 i 0 z 120 przebiegów czerwonych |
| 20:54 | `clippy4` | clippy jak wyżej, kopia sprzed wpięcia przez koordynatora | w moich plikach tylko martwy kod wynikający ze starej kopii (`io`, `record_io`, `Span::{interrupt,child}`, `Anchor::kept`, `DRIFT`), dziś wołany z `ipc.rs` |
| 21:00–21:03 | `fmt5`, `clippy5` | kopia odświeżona z lustra koordynatora, 7 `allow(dead_code)` mostu zdjęte na próbę | `fmt5` bez różnic; `clippy5`: 68 zgłoszeń martwego kodu w stożku `feedback_tool` (bin) i 2 w celu testowym, żadnej innej uwagi w moich plikach. Wniosek: `external_mcp` nie jest jeszcze kompilowany, adnotacje przywrócone |
| 21:05 | `fmt6` | `rustfmt --check` na plikach końcowych | bez różnic; suma kontrolna modułu na Studio równa lokalnej (`93103d55f549b98a`) |
| 19:39–20:14 | `web-model1`, `web-model2`, `web-views1`, `web-views2`, `web-tsc1`, `web-tsc2`, `web-lint1`, `web-fmt1`, `web-fmt2` | vitest, `tsc`, oxlint, `oxfmt --check` | czerwone przebiegi opisane niżej, potem 35/35 i 61/61; oxlint 0 ostrzeżeń i 0 błędów; pliki sformatowane |
| 20:37–20:50 | `web-tsc3`, `web-tsc4`, `web-lint2`–`web-lint4`, `web-fmt3`–`web-fmt6`, `web-views3`, `web-views4`, `web-theirs1` | jak wyżej po e2e i poprawce „About” | `tsc`: 44 i 36 błędów, **0 w plikach diagnostyki**; oxlint 0/0; oxfmt bez różnic; vitest 61/61, potem **62/62** (model 36, widoki 26); testy koordynatora używające moich modułów 50/50 |
| 20:51–20:53 | `web-i18n-merged`, `web-i18n1`, `web-fmt7`, `web-lint5`, `web-tsc5`, `web-related1` | po scaleniu katalogów | `internationalization.test.ts` i `locale.test.ts` **24/24**; 15 plików testów wokół ustawień, palety i katalogów **207/207**; oxfmt i oxlint czyste; `tsc` 54 błędy, 0 dotyczących katalogów, testu i diagnostyki |
| 21:06 | `web-tsc6`, `web-lint6`, `web-fmt8`, `web-related2` | po usunięciu `ThreadFeedback` | `tsc` 37 błędów, 0 w moich plikach; oxlint 0/0 na 16 plikach; oxfmt bez różnic na 17; 9 plików testów (moje, katalogi, ustawienia, `thread.test.ts`, `transcript-model.test.ts`) **191/191** |
| 21:29–21:31 | `e2e-nav17-1`, `e2e-nav17-2` | `playwright test e2e/diagnostics.e2e.ts -x` na paczce nav17 z własnej kopii runnera (porty 33610+), potem sam test triage z posianym czatem `--fake-agent` | **4 zielone, 1 czerwony** w 28 s: nagłówek „What went wrong?” niewidoczny; drugi przebieg czerwony tak samo |
| 21:32–21:39 | `e2e-nav17-debug1`–`debug5` | spec pomocniczy, tylko w mojej kopii runnera | sesja triage powstaje, hero jest w DOM, jego korzeń ma `display: none`; po poprawce (emulowanej w oknie nav17) wąski i szeroki czat dają `inside: true, oneLine: true` |
| 21:36–21:39 | `web-hero-red`, `web-hero-green`, `web-lint7`, `web-fmt9`, `web-tsc7`, `web-related3` | vitest, oxlint, `oxfmt --check`, `tsc` | dwa nowe testy **czerwone zgodnie z oczekiwaniem** przed poprawką, potem 78/78; oxlint 0/0; oxfmt bez różnic; `tsc` 43 błędy, 0 w moich plikach; 9 plików testów **197/197** |
| 21:41–21:46 | `fmt7`, `clippy6`, `test5` | nowy `otlp.rs`: `rustfmt --check`, clippy z flagami CI, pełny filtr testów | bez różnic; clippy zgłasza wyłącznie `linked_hosts/*` (nie moje), nic w `src/diagnostics*`; **141 zielonych, 0 czerwonych** (1045 odfiltrowanych), 202 s z kompilacją |
| 21:47 | `loop6/*` | pętle na binarce testów: 60 × `diagnostics::otlp` (16 wątków), 24 × `diagnostics::` (4, 16, 32 wątki) | 0 z 60 i 0 z 24 przebiegów czerwonych |
| 21:50 | `web-otlp-green`, `web-lint8`, `web-fmt10`, `web-tsc8` | po zmianach w e2e i w danych testu widoków | 78/78; oxlint 0/0; oxfmt bez różnic; `tsc` 56 błędów, 0 w moich plikach |
| 21:50 | `e2e-nav17-otlp-red` | test formularza eksportu z nową asercją zasobu na nav17 (stary Rust) | **czerwony zgodnie z oczekiwaniem**: klucze zasobu to `service.name service.version os.type host.arch`, bez `service.instance.id`; wszystko przed tą asercją zielone |
| 21:54–21:55 | `red-otlp`, `green-otlp` | sześć asercji nowych testów (tylko `resolve` i jego wynik) dopisanych do starego, potem do nowego `otlp.rs`, wyłącznie w mojej kopii | stary plik: **0 zielonych, 6 czerwonych**; nowy plik: **6 zielonych, 0 czerwonych**. Kopia przywrócona do pliku z shared checkout (suma `026d8faea68e3431`) |
| 21:59 | `web-related4` | 9 plików testów na najświeższym stanie shared checkout | **205/205** |
| 22:02 | `e2e-nav18-1` | cały spec (5 testów) na paczce **nav18**, zbudowanej z poprawionych plików (sumy `otlp.rs`, `diagnostics-triage.tsx` i `diagnostics.css` w `nav18/sources` równe lokalnym), własna kopia `runner18`, porty 33610+ | **5 zielonych, 0 czerwonych** w 31,7 s: także test triage (nagłówek widoczny, linia w granicach hero) i asercja zasobu eksportu |
| 22:00–22:02 | `e2e-nav17-signal1`, `e2e-nav18-debug1` | nowy test sygnału z drzewa procesów (jeszcze poza shared checkout) i spec pomocniczy | **czerwony**: po `SIGINT` proces zostaje na liście. Spec pomocniczy: sygnał dochodzi, proces kończy się, ale jako nieodebrany (stan `Z`) zostaje w drzewie, a kolejny sygnał wraca jako „Sent SIGKILL” (opis niżej) |
| 22:06 | `fmt8`, `web-fmt11`, `web-lint9` | `rustfmt --check` szkicu poprawki `process.rs` w mojej kopii; `oxfmt --check` i oxlint speca | bez różnic; 0/0. Kompilacja i testy poprawki czekają na zgodę koordynatora (obciążenie Studio) |

Błędy `tsc` poza moimi plikami biorą się z tego, że `node_modules` mojej kopii nie ma nowszych zależności dodanych
przez innych, i z cudzej pracy w toku. Centralne przebiegi koordynatora na zintegrowanym drzewie: `nav16c-clippy.log`
(20:27) bez zgłoszeń w `diagnostics*`; 1181 testów Rust i ich powtórzenie zielone (wiadomość koordynatora, ok. 21:05).

Testy Rust według modułów (141, stan z `test5`): `cli` 13, `env` 2, `feedback` 22, `files` 2, `http` 8, `logs` 7,
`otlp` 20, `process` 18, `scrub` 8, `telemetry` 5, `tests` 14, `time` 2, `trace` 12, `triage` 7 oraz
`permissions::only_local_workspace_windows_can_call_the_registered_commands`. Web: `diagnostics-model.test.ts` 36,
`diagnostics-views.test.tsx` 28. Wyrocznia czyszczenia: `oracle/oracle-run.ts` uruchamia oryginalne
`scrubFeedback.ts` z T3 na 40 przypadkach, wynik `40 cases, 0 differ`; przypadki są wpisane w
`scrub::tests::the_scrubber_removes_what_t3_codes_removes`.

Czerwone przebiegi i naprawy:

- **Widmowy `ps` w drzewie procesów** (`red-ps`). `ps -A` wypisuje sam siebie z aplikacją jako rodzicem, więc każda
  próbka zawierała sygnalizowalny proces `child` „/bin/ps -A -ww -o pid= -o ppid= …”, a przy równoległych odczytach
  nawet cztery. Najpierw test `the_system_table_leaves_out_the_ps_that_read_it` (3 wątki × 4 odczyty) i asercja w
  `the_system_probe_lists_and_signals_a_child_of_this_process`: 2 czerwone. Poprawka w `process.rs`: wiersz o PID
  programu czytającego jest usuwany (`run_child` zwraca PID), a programy pomocnicze biegną pod jednym muteksem.
  Potem `test4` 136/136 i pętle bez czerwonych. Czerwony przebieg zostawił osierocony `/bin/sleep 600` z testu
  sondy; sprawdziłem PID, rodzica i polecenie i zakończyłem go.
- **Wyścig w testach telemetrii** (zgłoszony przez koordynatora). Testy równoległe dzieliły katalog
  `scratch("telemetry")`. `env::test_support::scratch` daje teraz każdemu wywołaniu własny folder. Pętla 300
  przebiegów: 96 czerwonych przed, 0 po (dwie serie po 300 i jedna 120).
- **Niestabilny czas spanu.** Czas końca liczony z zegara ściennego mógł wyprzedzić początek. Ślad trzyma teraz
  kotwicę (zegar monotoniczny + ścienny) i odnawia ją, gdy zegar ścienny odejdzie o ponad sekundę:
  `a_trace_keeps_its_clock_until_the_wall_clock_has_moved_away_from_it`.
- `clippy1`: przeniesiona wartość w `otlp.rs:436`. `clippy2`: `type_complexity` w `tests.rs`, dwa zbędne `clone`,
  `bool::then`, `sort_by_key` i sześć zgłoszeń nieużywanych elementów (wariant `Unsupported`, metody śladu,
  eksportera i monitora); usunięte albo użyte.
- `web-model1`: oczekiwanie skrótu identyfikatora śladu miało błędną liczbę znaków końca. `web-views1`: cztery
  oczekiwania nie zgadzały się z widokiem (tekst ładowania, przycisk `Save`, liczba pól, nagłówek triage). W obu
  przypadkach poprawione testy, kod widoków bez zmian. `tsc`: TS4104 w `historyCpuScaleMax` (tablica `readonly`),
  poprawione w kodzie.
- **Kolizja tłumaczeń „About”.** Pole karty wołało `t("About")`, a katalogi tłumaczą ten klucz jako stronę ustawień
  („O aplikacji”). Pole ma teraz własny klucz `About (what a report is about)`; test „the About field keeps its own
  translation apart from the settings' About page”.
- **Niewidoczny nagłówek triage** (`e2e-nav17-1`, pierwsze uruchomienie e2e na prawdziwej paczce). Sesja triage
  powstawała, szkic wskazywał playbook, a nagłówka „What went wrong?” nie było widać. Pierwsza hipoteza, brak agenta
  w świeżym katalogu domowym testu, była błędna: po posianiu czatu z `--fake-agent` test dalej był czerwony
  (`e2e-nav17-2`). Spec pomocniczy pokazał hero w DOM z `display: none` na korzeniu: reguła `index.css`
  `.chat-body[data-empty="true"] .transcript > :not(.welcome)` zostawia w pustym czacie tylko element klasy
  `welcome`, a `TriageHero` jej nie miał. Poprawka w moich plikach: korzeń ma klasę `welcome` (bierze z niej szerokość
  i krój nagłówka), a `diagnostics.css` mówi, czym się różni (wersja lżejszą czcionką, polecenie bez tła po
  najechaniu). Test „the heading stands where the welcome does, in the class an empty chat keeps” czyta tę regułę z
  `index.css`; przed poprawką czerwony (`web-hero-red`). Posiany czat zostaje w teście: sprawdza też, że sesja triage
  dziedziczy agenta czatu, z którego ją otwarto.
- **Długie polecenie rozpychało linię pod nagłówkiem** (znalezione przy tej samej emulacji). Polecenie terminala to
  pełna ścieżka pliku aplikacji w cudzysłowie i słowo `triage`; w czacie o szerokości 360 px „This machine” kurczyło
  się do zera, a linia łamała się na trzy. Teraz nazwa maszyny nie ustępuje, ścieżka jest ucinana wielokropkiem,
  słowo `triage` zostaje, a całe polecenie jest w dymku i trafia do schowka. Test „a long command gives way before the
  machine's name does, and keeps its word” (czerwony przed poprawką) i asercja geometrii w e2e: części linii w
  granicach hero, żadna wyższa niż 24 px.
- **Czytanie zmiennych OTLP** (`red-otlp`, `green-otlp`). Porównanie z `otelEnvironment.ts` linia po linii dało osiem
  rozbieżności, w tym jeden błąd, który psuł eksport: wspólny adres z zapytaniem stawał się
  `…/otlp?api-key=x/v1/traces` zamiast `…/otlp/v1/traces?api-key=x`. Pozostałe: `OTEL_<SYGNAŁ>_EXPORTER=none`
  wyłączało także własny `AGENT_OTLP_<SYGNAŁ>_URL`; lista eksporterów była porównywana z dokładnym `none`;
  nieczytelny wpis nagłówków był pomijany, a eksport szedł bez niego; `AGENT_OTLP_PROTOCOL` nie było czytane;
  `AGENT_OTEL_SDK_DISABLED=false` nie włączało eksportu obok `OTEL_SDK_DISABLED=true`; `OTEL_RESOURCE_ATTRIBUTES`
  nie było czytane; z dwóch powodów wyłączenia sygnału strona dostawała jeden. Sześć asercji nowych testów, które
  stary plik umie skompilować, jest na nim czerwonych (6/6) i zielonych na nowym (6/6); cały moduł 141/141 (`test5`).
- **Lista wyciszanych zmiennych w e2e** nie obejmowała `AGENT_OTLP_*` ani `OTEL_RESOURCE_ATTRIBUTES`: runner z
  własnym `AGENT_OTLP_TRACES_URL` skierowałby eksport testowanej aplikacji na swój odbiornik. Dopisane do `QUIET`.
  Dane testu widoków formularza eksportu cytują teraz zdania, które Rust naprawdę pisze.
- **Proces, który się skończył, zostaje w drzewie jako żywy** (`e2e-nav17-signal1`, `e2e-nav18-debug1`; poprawka
  napisana, **jeszcze nie w shared checkout**). Nowy test e2e wysyła `SIGINT` z drzewa procesów do zastępczego agenta
  (`--fake-agent`). Sygnał dochodzi i proces się kończy, ale aplikacja nie odbiera go od razu (`Rpc` w
  `ade/core/src/agents/rpc.rs` woła `wait()` dopiero przy `kill()`), więc system dalej go wymienia: ten sam PID, ten
  sam czas startu, stan `Z`. Moduł rozpoznawał proces po PID i czasie startu, więc strona pokazywała zakończony
  proces z przyciskami sygnału, a ponowny sygnał wracał jako „Sent SIGKILL to process …”, choć niczego nie zmieniał.
  Poprawka w `process.rs`: wiersz w stanie `Z` nie należy do drzewa aplikacji, więc nie jest pokazywany ani liczony,
  a sygnał do niego jest odrzucany zdaniem „…is not a live descendant of the Agent app. It might already have
  exited.”. Testy: `a_process_that_has_ended_is_not_shown_and_a_signal_to_it_is_refused` i rozszerzony
  `the_system_probe_lists_and_signals_a_child_of_this_process` (prawdziwy nieodebrany proces potomny). Szkic leży w
  mojej kopii na Studio i w scratchpadzie; `rustfmt --check` czysty, kompilacja i testy czekają na zgodę
  koordynatora. Test e2e sygnału dołączę do speca razem z paczką, która ma poprawkę.

Czego nie uruchomiono:

- **Poprawka procesu w stanie `Z`**: nieskompilowana i nietestowana (wstrzymanie kompilacji na Studio od 22:04).
  Do tego czasu `process.rs` w shared checkout jest bez zmian, a spec e2e ma pięć testów sprawdzonych na nav18.
- Windows i Linux: gałęzie `powershell`/CIM, `taskkill` i `/proc` są pokryte testami parsowania na danych wzorcowych,
  nie uruchomieniem na tych systemach.

## API do integracji

Stan wpięcia w shared checkout (21:10). Numery linii pomijam, pliki koordynatora zmieniają się co kilka minut.

### Rust: wpięte przez koordynatora

```rust
// ade/tauri/src/main.rs
mod diagnostics;

// Zaraz po `--fake-agent`, przed `instance::hand_off`, `log::capture` i `Store::open`. `None` = zwykły start.
if let Some(code) = doctor::cli::run(&args).or_else(|| diagnostics::cli::run(&args)) { … }

// W `setup`, gdy `Mutex<Store>` jest już zarządzany. `background == false` dla benchmarku.
app.manage(diagnostics::init(&handle, &root, bench.is_none()));
```

`diagnostics::init(app: &AppHandle, root: &Path, background: bool) -> Diagnostics` czyta ustawienia i politykę z
magazynu, środowisko procesu raz, i przy `background` startuje wątek próbkowania. Eksport OTLP startuje tylko wtedy,
gdy jakiś sygnał ma adres. Przy `background == false` nic nie jest zapisywane, próbkowane ani eksportowane.
`Diagnostics` jest `Clone` (`Arc`).

`ade/tauri/src/commands.rs` (makro `all!`) i `capabilities/default.json` mają komplet 18 komend i 18 uprawnień
`allow-…`; test `permissions::only_local_workspace_windows_can_call_the_registered_commands` pilnuje, że woła je tylko
lokalne okno.

| Komenda | Argumenty (JS) | Wynik | Uwagi |
|---|---|---|---|
| `diagnostics_about` | — | `DiagnosticsAbout` | Wersja, system, folder stanu, ścieżki logu i śladu, trzy polecenia terminala |
| `diagnostics_logs` | `lines?: number` (200, najwyżej 2000) | `LogView` | Ogon `ade.log` po `log::redact`, z poziomem linii |
| `diagnostics_open_logs` | — | `null` | Otwiera folder stanu w menedżerze plików |
| `diagnostics_resources` | — | `ResourceSnapshot` | Świeża próbka, gdy ostatnia ma ponad 1 s |
| `diagnostics_resource_history` | `windowMs`, `bucketMs` | `ResourceHistory` | Z próbek w pamięci (godzina) |
| `diagnostics_resource_retry` | — | `ResourceSnapshot` | „Retry monitor”: zapomina historię i czyta listę ponownie |
| `diagnostics_watch` | `watching: boolean` | `null` | Okno patrzy: próbka co 2 s i zdarzenie `diagnostics-resources`; okno, które zamilkło na 45 s, jest zapominane |
| `diagnostics_signal` | `pid`, `startTimeMs`, `signal: "SIGINT" \| "SIGKILL"` | `SignalResult` | PID i czas startu sprawdzane na liście odczytanej tuż przed sygnałem |
| `diagnostics_traces` | — | `TraceDiagnostics` | Agregat z pliku śladu i plików po rotacji |
| `otlp_state` | — | `OtlpState` | Zapisane adresy, działająca konfiguracja (adres bez danych logowania i wartości zapytania), ostrzeżenia, czy potrzebny restart |
| `otlp_save` | `traces?`, `metrics?`, `logs?` (`string`) | `OtlpState` | Zmienia tylko podane sygnały; `""` wyłącza; działa po restarcie |
| `otlp_check` | `signal`, `url?` | `OtlpCheck` | Pusty eksport, 5 s, bez przekierowań; nagłówki z env tylko dla adresu z env |
| `feedback_settings` | — | `FeedbackSettings` | Tryb zapisany i obowiązujący, blokada polityki, stan opt-out z powodem, ścieżka raportów |
| `feedback_set_mode` | `mode: "off" \| "on-request" \| "auto"` | `FeedbackSettings` | Zapis `agent_feedback` w `settings.json` |
| `feedback_requests` | `thread?: string` | `FeedbackRequest[]` | Karty wątku albo wszystkie, od najstarszej |
| `feedback_reports` | — | `FeedbackReport[]` | 50 najnowszych zapisanych raportów |
| `feedback_answer` | `id`, `answer: "save" \| "decline"`, `includeConversation: boolean` | `FeedbackRequest` | Odpowiedź przyjmowana raz; `Save` przy wyłączonych opiniach zamyka kartę i wraca błędem z powodem |
| `triage_prepare` | `command: string[]` | `TriageSession` | Pisze `context.md` i `triage-playbook.md`, zakłada sesję scratch „Triage Agent” z promptem w szkicu |

Zdarzenia: `diagnostics-resources` (`ResourceSnapshot`, tylko gdy okno patrzy) i `feedback-request`
(`FeedbackRequest`, przy powstaniu karty i po odpowiedzi). Typy: `ade/web/src/diagnostics-bindings.ts`, generowane
testem `diagnostics::tests::diagnostics_bindings_match_the_rust_types`
(`UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked diagnostics_bindings`).

Wywołania z reszty aplikacji, już używane w `ipc.rs`:

```rust
let diagnostics = app.state::<diagnostics::Diagnostics>();
// Span w pliku śladu i w eksporcie OTLP; kończy się przy `drop`. Atrybuty i komunikaty są redagowane.
let mut span = diagnostics.span("session.prompt");      // koordynator: tylko dla sesji nieprywatnych
let mut opening = span.child("session.agent");
span.attr("agent", "codex");
span.warn("…"); span.fail("…"); span.interrupt();       // zwykły drop = sukces
// Wiersz „Instrumented application I/O”.
diagnostics.io("attachments", "save", read_bytes, written_bytes, elapsed);
```

### Rust: most narzędzia `agent_feedback` (napisany, jeszcze niekompilowany)

```rust
// ade/tauri/src/external_mcp.rs rejestruje narzędzie i woła:
access::AppTool { name: feedback::TOOL.into(), description: feedback::TOOL_DESCRIPTION.into(), schema: feedback::tool_schema() }
diagnostics.feedback_tool(&app, &diagnostics::ToolCall { session, id: None, arguments, tools }) -> Result<Value, String>
```

`ToolCall { session: Option<&str>, id: Option<&str>, arguments: Value, tools: &[String] }`. `feedback_tool` czyta
sesję i jej rekordy (prywatnej sesji nie czyta wcale i odmawia), zbiera nazwy, które wskazują pracę użytkownika
(foldery, identyfikatory, gałąź, `origin`), tworzy kartę albo raport, wysyła `feedback-request` i zwraca to, co widzi
agent: `{"status":"awaiting_approval","note":…}` albo `{"status":"saved", …pola raportu…, "note":"Saved locally.
Nothing was sent."}`. Agent nigdy nie dowiaduje się, co zawiera zarys ani co wybrał użytkownik. Strona nie ma komendy
tworzącej raport, więc kod strony nie może go sfabrykować.

`main.rs` nie deklaruje jeszcze `mod external_mcp;`, więc ten plik nie wchodzi do binarki. Dlatego w moich plikach
zostaje siedem `#[allow(dead_code, reason = …)]`: `diagnostics.rs` (`ToolCall`, `feedback_tool`, `git_names`) i
`feedback.rs` (`TOOL`, `TOOL_DESCRIPTION`, `tool_schema`, `Outcome::for_agent`). Bez nich clippy zgłasza 68 martwych
elementów (`clippy5`). Zdejmę je jedną edycją, gdy koordynator wepnie `external_mcp` (uzgodnione z nim).

### Terminal

`diagnostics::cli::run(&args) -> Option<i32>` dopasowuje wyłącznie dokładne słowo w `args[1]` (`triage`, `trace`,
`feedback`), więc folder o takiej nazwie otwiera się jako `Agent ./triage`. Uzgodnione z wątkiem doctor: jeden dispatch
w `main.rs`, kody 0, 1, 2, `-h`/`--help` z kodem 0. Żadne z poleceń nie otwiera magazynu ani okna.

### Zmienne środowiska

Czytane raz, przy starcie. Pusta wartość znaczy to samo co brak zmiennej. Ostrzeżenie na stronie nazywa zmienną i
nigdy nie cytuje jej wartości.

Opinie agenta (OPS-13), w tej kolejności, pierwsza pasująca reguła rozstrzyga: `DO_NOT_TRACK` na „tak” wyłącza i nic
tego nie cofa; polityka `telemetry: false` wyłącza; `AGENT_TELEMETRY_ENABLED` na „nie” wyłącza; ustawienie
`telemetry: false` wyłącza; `AGENT_TELEMETRY_ENABLED` na „tak” włącza, także w przebiegu automatycznym; zmienna
usługi automatyzacji o wartości innej niż `false` i `0` wyłącza (`CI`, `GITHUB_ACTIONS`, `GITLAB_CI`, `CIRCLECI`,
`TRAVIS`, `BUILDKITE`, `JENKINS_URL`, `TEAMCITY_VERSION`, `TF_BUILD`, `BITBUCKET_BUILD_NUMBER`,
`CODEBUILD_BUILD_ID`, `DRONE`, `APPVEYOR`); bez żadnej z nich włączone. „Tak” to `1/true/yes/on/y`, „nie” to
`0/false/no/off/n`.

Eksport OTLP (OPS-09), w tej kolejności dla każdego sygnału:

1. `AGENT_OTEL_SDK_DISABLED`, potem `OTEL_SDK_DISABLED`: pierwsza ustawiona i czytelna rozstrzyga. „Tak” wyłącza
   wszystko i zmienne sygnałów nie są wtedy czytane, więc nie ma też ostrzeżeń o nich; „nie” w zmiennej Agenta
   pozwala eksportować mimo `OTEL_SDK_DISABLED=true`.
2. Polityka: pusty adres sygnału wyłącza go; niepusty jest ignorowany z ostrzeżeniem.
3. `AGENT_OTLP_<SYGNAŁ>_URL`, z nagłówkami z `AGENT_OTLP_HEADERS` i protokołem z `AGENT_OTLP_PROTOCOL`. Bez niego, przy
   `AGENT_USE_T3_OTLP=true`, `T3CODE_OTLP_<SYGNAŁ>_URL` z `T3CODE_OTLP_HEADERS` i `T3CODE_OTLP_PROTOCOL`. Oba adresy
   wygrywają z `OTEL_<SYGNAŁ>_EXPORTER=none`.
4. `OTEL_<SYGNAŁ>_EXPORTER` (lista po przecinku): `none` bez `otlp` wyłącza sygnał, także zapisany adres. Nieznana
   nazwa jest pomijana z ostrzeżeniem.
5. `OTEL_EXPORTER_OTLP_<SYGNAŁ>_ENDPOINT` (używany tak, jak jest napisany), a bez niego
   `OTEL_EXPORTER_OTLP_ENDPOINT` z `/v1/<sygnał>` dopisanym do ścieżki przed zapytaniem. Nagłówki:
   `OTEL_EXPORTER_OTLP_<SYGNAŁ>_HEADERS`, a bez nich `OTEL_EXPORTER_OTLP_HEADERS`. Protokół:
   `OTEL_EXPORTER_OTLP_<SYGNAŁ>_PROTOCOL`, a bez niego `OTEL_EXPORTER_OTLP_PROTOCOL`.
6. Adres zapisany w `settings.json`: bez nagłówków, protokół z `AGENT_OTLP_PROTOCOL`.

Zmienna, która zadecydowała, ale nie da się jej użyć, wyłącza sygnał i zapisany adres jej nie zastępuje: adres inny
niż `http(s)://` albo z `użytkownik:hasło@`, lista nagłówków, której nie da się przeczytać w całości (`nazwa=wartość`
po przecinku, wartość kodowana procentowo), protokół inny niż `http/json` i `http/protobuf`. Przy `http/protobuf`
Agent wysyła JSON i mówi o tym. `OTEL_RESOURCE_ATTRIBUTES` (`klucz=wartość` po przecinku, obie strony kodowane
procentowo) trafia do zasobu każdego eksportu; nieczytelna lista jest pomijana w całości z ostrzeżeniem i nie
zatrzymuje eksportu. Strona nie dostaje ani nagłówków, ani atrybutów zasobu.

### Web

| Plik | Eksport | Gdzie wpięte |
|---|---|---|
| `diagnostics-settings.tsx` | `diagnosticsSections({ command, openSession, shouldOpen? })` → sekcje `diagnostics` i `diagnostics-details`; stałe `DIAGNOSTICS_SECTION`, `DIAGNOSTICS_DETAILS_SECTION`, `AGENT_FEEDBACK_ROW`, `VIEW_DIAGNOSTICS_ROW`, `TRIAGE_ROW` | `settings-page.tsx` (lista sekcji; `withDoctor` dokłada raport doctora do sekcji `diagnostics`) |
| `diagnostics-page.tsx`, `-resources.tsx`, `-traces.tsx`, `-otlp.tsx` | `DiagnosticsPage`, sekcje strony, `TelemetryExportSettings`, `TELEMETRY_EXPORT_ID` | przez `diagnosticsSections` |
| `diagnostics-triage.tsx` | `TRIAGE_ACTION`, `useStartTriage`, `StartTriage`, `isTriagePrompt`, `TriageHero` | `palette.tsx` („Triage an issue”), `tab-content.tsx` (pusta sesja scratch ze szkicem triage) |
| `diagnostics-feedback.tsx` | `FeedbackRequestCard({ request, thread?, onOpenTracker? })`, `FeedbackRequestCardView`, `FeedbackPreviewView` | `thread-view.tsx`: karty pod turą, która je złożyła (`feedbackPlaces` w `transcript-model.ts`) |
| `diagnostics-ipc.ts` | komendy, klucze zapytań, hooki (`useFeedbackRequests`, `useDiagnosticsAbout`, …), `errorText` | `thread-view.tsx`, `settings-page.test.tsx` |
| `diagnostics-model.ts` | formatowanie i logika bez Reacta, `FEEDBACK_TRACKER_URL` | `thread-view.tsx` |
| `diagnostics-parts.tsx`, `diagnostics-icons.tsx`, `diagnostics.css`, `diagnostics-bindings.ts` | części wspólne, ikony, style, typy | wewnątrz modułu |

Mój wcześniejszy `ThreadFeedback` (lista wszystkich kart wątku) został usunięty za zgodą koordynatora: widok wątku
rysuje karty sam, każdą przy swojej turze.

Umowa z `index.css`: korzeń `TriageHero` ma klasę `welcome`, bo w pustym czacie `index.css` zostawia w `.transcript`
tylko element tej klasy. Test „the heading stands where the welcome does, in the class an empty chat keeps” czyta tę
regułę z `index.css`, więc zmiana nazwy klasy tam zatrzyma test tutaj, zamiast po cichu schować nagłówek.

## Tłumaczenia

Na prośbę koordynatora scaliłem tłumaczenia sam. Strony diagnostyki mają 310 komunikatów. 211 ma źródło angielskie
dosłownie obecne w katalogach T3 (`apps/web/src/i18n/translations/<kod>.json`) i dostało słowa tłumaczy T3 we
wszystkich dziesięciu językach; pozostałe 99 to komunikaty własne Agenta, przetłumaczone przeze mnie na polski
słownictwem katalogu T3 („trace'y”, „triaż”, „we/wy”, „ten komputer”).

- Do `locale-{de,es,fr,ja,ko,pt-BR,ru,sv,zh}.json` doszło po 206 kluczy (211 minus 5 już obecnych z tym samym
  tłumaczeniem: App, Cancel, Diagnostics, Name, Version), do `locale-pl.json` 305. Dopisywanie wyłącznie na końcu:
  dotychczasowa treść każdego pliku była dokładnym prefiksem nowej, zero kolizji. Po późniejszych zmianach innych
  wątków wszystkie moje klucze są w katalogach bez zmian i żaden klucz się nie powtarza (sprawdzone skryptem, 21:15).
- `internationalization.test.ts`: filtr `sources()` obejmuje teraz także pliki `diagnostics*`, więc test wymaga
  polskiego tłumaczenia każdego komunikatu diagnostyki, zgodnych symboli zastępczych i braku martwych kluczy.
- Słowa o innym znaczeniu w innych miejscach T3 dobierałem po kontekście, nie po brzmieniu: About, Other, Off,
  Automatic, Current, Max, Time, Write, Desktop, Unreachable, Unavailable, `{value}m`, `{value}h`, `{count}m/h/d`.
  „System” w T3 to motyw, więc tutaj jest tłumaczeniem własnym. Pole karty ma klucz
  `About (what a report is about)` z tłumaczeniem pola T3.
- Ograniczenie środowiska `t()`: jedno źródło, jedno tłumaczenie, bez liczby mnogiej i bez kontekstu. Polskie
  komunikaty z liczbą są więc w formie neutralnej („Procesy: {count}”, „Próbkowanie co {seconds} s”), a około
  dziesięciu komunikatów z liczbą, które T3 zapisuje jako formy mnogie, zostaje po angielsku w dziewięciu pozostałych
  językach. Zdania o powodzie wyłączenia przychodzą z Rusta i nie są tłumaczone.

Generator i fragmenty: `/tmp/ade-t3-6517-diag-S7fUck/locale/` na Studio (`catalog.py`, `own-pl.json`, fragment na
język). Ponowne scalenie niczego nie zmienia.

## Otwarte problemy

1. **Most `agent_feedback` nie jest w binarce.** `external_mcp.rs` woła `feedback_tool`, ale `main.rs` nie deklaruje
   modułu. Do tego czasu żaden agent nie złoży raportu, karta nie ma jak powstać w działającej aplikacji, a siedem
   adnotacji `allow(dead_code)` zostaje. Test e2e karty (prośba → karta → `Save` → `Agent feedback list`) dopiszę po
   wpięciu; dziś tę ścieżkę pokrywają testy Rust (`submit_feedback`, `answer_feedback`) i testy widoków.
2. **Kod błędu i historia nieudanych wywołań.** T3 dołącza do raportu bez pytania `errorCode` ostatniego nieudanego
   wywołania narzędzia z tematu (`mcp/ToolFailures.ts`) i po nim rozpoznaje powtórkę. `ToolCall` nie ma takiego pola.
   Bez kanału wysyłki niczego to dziś nie zmienia; razem z kanałem trzeba dodać pole i regułę 24 h.
3. **Czytanie zmiennych OTLP: zamknięte 21:48.** Rozbieżności względem `otelEnvironment.ts` (osiem, nie trzy, jak
   sądziłem przed pełnym porównaniem) są poprawione i pokryte testami („Czerwone przebiegi i naprawy”). Zostają
   różnice celowe z tabeli decyzji: tylko `http/json`, zła wartość własnej zmiennej wyłącza sygnał zamiast
   zatrzymywać start, brak `host.name` i brak zmiennych strojenia (`…_EXPORT_INTERVAL_MS`, `…_TRACE_*`).
4. **`https://` przez systemowy `curl`.** Testowany jest tylko `http://` na pętli zwrotnej i sposób wywołania `curl`
   (argumenty, wejście). `ade-tauri` ma od dziś bezpośrednie `rustls`, więc eksport mógłby mówić TLS sam.
5. **Wejście `agent triage|trace|feedback` w `cli/`** należy do koordynatora. Dziś polecenia działają jako słowa
   pliku aplikacji (`Agent triage`).
6. **Stary przepływ triage** wciąż istnieje obok nowego: `settings::start_triage` w `commands.rs`, `startTriage` w
   `ipc.ts`, wpis w `mobile-ipc.ts`, uprawnienie `allow-start-triage`. Paleta i Ustawienia używają już
   `triage_prepare`. Usunięcie należy do koordynatora.
7. **Procesy eksportera w drzewie.** `curl` eksportu `https://` i `git` czytający `origin` są prawdziwymi potomkami
   aplikacji i mogą mignąć na liście. Pomijany jest tylko program, który czytał listę.
8. **Windows i Linux bez uruchomienia.** Ścieżki CIM, `taskkill`, `/proc/<pid>/io` i `ps` BusyBoxa (inne kolumny) nie
   były wykonane na tych systemach.
9. **Stan hosta.** Bezczynność, sesja, temperatura oraz starty i wyjścia procesów, które T3 zbiera sidecarem, nie są
   zbierane; wiersze „Host & collection” pokazują to, co jest (zasilanie przez `pmset` na macOS).
10. **„Restart Agent to apply.”** Formularz eksportu mówi o restarcie, ale nie ma komendy restartu aplikacji.
11. **Opinie w sesji prywatnej** są odrzucane w całości. T3 nie ma sesji prywatnych; to rozszerzenie zasady „nic o
    sesji prywatnej nie jest zapisywane”.
12. **Rzeczy utrzymywane ręcznie:** lista `COMMANDS` (polecenia `agent`, które mogą być tematem raportu) w
    `feedback.rs`; `logs::Lines` powtarza czytanie ogona z ade-core; `Store::open` czyta politykę z jej stałej ścieżki
    (testy modułu budują warstwy same i jej nie dotykają).
13. **Clippy całego crate'u** nie jest zielony w mojej kopii z powodów spoza modułu (`linked_hosts/*` w `clippy6`,
    wcześniej `forge/watch.rs`): kopia jest lustrem stanu koordynatora z ok. 20:59. W moich plikach zgłoszeń nie ma.
14. **e2e: zamknięte 22:02.** Cały spec zielony na nav18 (`e2e-nav18-1`, 5/5). Otwarty zostaje szósty test, sygnał z
    drzewa procesów, razem z punktem 17.
15. **Triage w katalogu domowym bez żadnego agenta.** Gdy sesja triage nie może uruchomić agenta (świeży profil bez
    CLI na `PATH`), czat pokazuje błąd startu („Cannot start agent…”), a nie nagłówek „What went wrong?” ani
    powitanie: warunek `blank` w `tab-content.tsx` wymaga pustej, działającej sesji. Szkic z playbookiem i polecenie
    terminala w Ustawieniach zostają. Czy w tym stanie pokazać nagłówek z samym poleceniem terminala, to decyzja
    koordynatora (jego plik).
16. **Środowisko runnera w pozostałych specach e2e.** `sandboxEnv` w `e2e/app.ts` dziedziczy zmienne runnera, więc
    aplikacja uruchomiona przez dowolny spec na maszynie z ustawionym `OTEL_EXPORTER_OTLP_ENDPOINT` albo
    `AGENT_OTLP_*_URL` eksportowałaby ślady i log testu na ten odbiornik. Mój spec czyści te zmienne sam (`QUIET`);
    wyczyszczenie ich w `sandboxEnv` dla wszystkich speców należy do koordynatora.
17. **Zakończony proces w drzewie (stan `Z`).** Poprawka i testy są napisane, niezweryfikowane („Czerwone przebiegi i
    naprawy”). Do weryfikacji potrzebny jeden przebieg `cargo test` w mojej kopii, potem paczka z poprawką dla
    testu e2e sygnału. Do tego czasu strona może pokazać zakończonego agenta jako proces z przyciskami sygnału.
18. **Agent, który sam się zakończył, nie jest odbierany** (obserwacja spoza moich plików). `Rpc::kill` w
    `ade/core/src/agents/rpc.rs` jest jedynym miejscem, które czeka na proces agenta; agent zakończony sygnałem albo
    własnym błędem zostaje w tablicy procesów systemu, dopóki sesja nie zostanie zamknięta lub uruchomiona ponownie.
    Po poprawce z punktu 17 strona diagnostyki go nie pokazuje; odebranie procesu należy do koordynatora.
19. **Potomkowie znajdowani po rodzicu.** Proces, którego rodzic się zakończył, przechodzi pod proces systemowy i
    znika z drzewa aplikacji, choć działa dalej (na przykład narzędzie agenta zabitego `SIGKILL` ze strony). T3
    wysyła sygnał tak samo, do jednego PID; `Rpc::kill` aplikacji kończy całą grupę procesów agenta.
