# Sterowanie sesją z okna

Badany punkt wejścia to połączenie z `agent serve` z ADR 0001, 0002 i 0006, z gniazdem, klientem i hostem sesji bez zmian. Punktem odniesienia jest lokalny Agent 0.1.142, rewizja bazowa `8a40dfb044a92c9cb5c928cedbdd1c19ed1f0a3b` ze zmianami zastanymi w drzewie. Testy korzystają z odrębnych katalogów domowych.

## Oczekiwania przed zmianą

| Czynność | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| Połącz klienta `events` ze zdolnością `session_controls` | Obie strony uzgadniają sterowanie. Za odtworzeniem przychodzą bieżące opcje i komendy. | Starszy klient nadal otrzymuje sam strumień. Samego `session_controls` nie wolno użyć do uzyskania dostępu. |
| Wyślij `/help` lub `/hotkeys` | Okno otrzymuje prywatną odpowiedź z pełnym tekstem, bez tury modelu. | Polecenie nie trafia do historii modelu i nie narusza wpisywanego tekstu ani załączników terminala. Nieznana komenda zwraca błąd. |
| Zmień model, wysiłek lub tryb | Wszystkie uprawnione okna widzą zmianę. Serwer przyjmuje wyłącznie dostępne wartości. | Błędne żądanie nie rozszerza uprawnień, ustawienie w trakcie tury nie zmienia zatwierdzonego zlecenia. |
| Wyślij wiadomość, gdy inny klient właśnie rozpoczął turę | Okno dostaje błąd powiązany z identyfikatorem zgłoszenia i może zachować szkic. | Uszkodzony obraz nie pozostawia częściowo przejętych załączników. |
| Dobierz wiadomość do kolejki lub sterowania | Wybrany tryb trafia do mechanizmu sesji na serwerze. | Po zakończeniu tury akcja nie rozpoczyna niezamierzonej nowej tury. |
| Odpowiedz równocześnie z dwóch klientów | Tylko pierwsza decyzja trafia do narzędzia. Każdy klient dostaje jedno rozstrzygnięcie. | Spóźniona odpowiedź nie zamyka kolejnego formularza. |
| Cofnij rozmowę do wskazanej wiadomości | Cofnięcie na serwerze powoduje odtworzenie i zwraca szkic do okna. Wybrany wariant przywraca również pliki. | Błędny lub nieaktualny wybór nie usuwa nowszych danych. Własne zmiany użytkownika pozostają na dysku. |
| Uruchom `/changes` i `/git` | Pierwsze pokazuje różnice tej sesji. Drugie obejmuje repozytoria, ich katalogi robocze i zmiany wprowadzone także poza sesją. | Katalog bez Gita daje jednoznaczną odpowiedź. |
| Wykonaj `/export` i `/export <ścieżka>.md` | Pełny JSONL korzysta z zapisanego pliku. Jawny eksport Markdown działa również w prywatnym oknie. | Ponowne polecenie nie nadpisuje pliku. Wrażliwe elementy ścieżki pozostają ukryte w odpowiedziach oraz błędach. |
| Wznów rozmowę pochodzącą z okna przez `-p`, `--json` i `--headless` | Kolejne procesy zwracają zwykły tekst, pojedynczy JSON oraz strumień JSONL z tym samym identyfikatorem lub ścieżką sesji. Okno widzi każdą wiadomość raz. | Surowe załączniki i kontekst są dostępne modelowi, bez prywatnych pól protokołu okna. Wznowienie przez CLI zachowuje metadane do odtworzenia. |
| Wybierz pełny dostęp w panelu `/permissions` lub wpisz alias z CLI | Zmiana następuje dopiero po osobnej, jawnej zgodzie tego samego klienta. Pozostałe okna otrzymują nowy stan po potwierdzeniu. | Anulowanie, powtórzenie, zmiana trybu i przekroczenie limitu kończą się bez zmiany uprawnień. Polecenia rozszerzeń nie mogą zastąpić komend wbudowanych. |
| Wykonaj `/back` w sesji rozpoczętej przez inną sesję | Okno otrzymuje aktualny identyfikator i katalog sesji nadrzędnej na tym hoście. Jej terminal pozostaje podłączony. | Gdy rodzic zmienił identyfikator, liczy się bieżąca rozmowa pierwotnego procesu. Brak rodzica i zakończenie procesu dają komunikat bez przełączenia. |
| Wybierz Stop podczas pytania, prośby o dostęp lub przed wykonaniem zlecenia | Formularz zamyka się dokładnie raz z odmową. Zatrzymanie działa także tuż po rozpoczęciu tury i nie zmienia decyzji poprzedniej tury. | Późne pytanie nie otwiera drugiego formularza. Wiadomość z kolejki zaczyna własną turę. Po wznowieniu procesu pozostaje w mocy niższy tryb wybrany w czasie planowania. |
| Przerwij zapis przy obniżaniu uprawnień i wychodzeniu z planowania | Odtworzenie nie łączy wyjścia z planowania ze starszą zgodą na pełny dostęp. | Niedokończona ostatnia linia JSONL nie wyłącza ograniczeń. Kolejny zapis naprawia końcówkę. |

## Wyniki po stronie serwera

Pierwsza próba na wersji wyjściowej uzgodniła tylko `events`. Po czterech sekundach od wysłania `/help` klient nadal czekał na odpowiedź. Test `a_window_negotiates_controls_and_gets_help_without_a_turn_or_a_terminal` odtworzył różnicę w powitaniu, po zmianie otrzymał pełny wynik bez tury modelu. Po zmianie środowiska wszystkie kolejne kompilacje i testy przeprowadzono na Mac Studio. Poniższe wyniki dotyczą serwera i klientów testowych gniazda. Weryfikacja widoku i pakietu ADE wymaga osobnego przebiegu.

| Obszar | Zachowanie i próba | Dowód w kodzie |
|---|---|---|
| Negocjacja i kolejność | Klient bez nowych możliwości wciąż widzi strumień ADR 0006. Odpowiedzi na komendy są prywatne. Po utracie połączenia stare `seq` odtwarza brakujący fragment i nie uruchamia ponownie polecenia. | `cli/src/tui/server.rs`, `cli/tests/serve/mod.rs` → `a_managed_window_and_a_legacy_client_share_turns_but_never_control_replies` |
| Stan sesji | Opcje po pełnym odtworzeniu odpowiadają sesji docelowej. Regresja wykryta na Studio pokazywała wcześniejsze `ask` po przełączeniu na sesję w trybie `plan`. | `cli/src/tui/tests/window.rs` → `a_replacement_replay_delivers_the_new_sessions_options_once` |
| Uprawnienia i modele | Jawne flagi mają pierwszeństwo. Wznowienie korzysta z dostępnego modelu i obsługiwanego poziomu rozumowania. Zapisany tryb nie poszerza uprawnień hosta. Błąd zapisu zostawia poprzednie opcje i plan. | `restarting_uses_the_current_catalog_and_explicit_flags_and_never_raises_permissions`, `failed_session_writes_leave_permissions_plan_model_and_effort_unchanged` |
| Zasady zarządzanej sesji | Serwer odrzuca zbyt szeroki tryb, wysyłkę przy przekroczonym limicie, podniesienie uprawnień w trakcie tury i wyjście z planowania przed zakolejkowaną wiadomością. | `a_managed_window_cannot_use_another_clients_higher_permissions`, `plan_cannot_drop_to_a_higher_mode_for_a_handoff_or_a_queued_message` |
| Pierwsza decyzja | Pierwsza odpowiedź zamyka dokładnie jedno żądanie. Odmowa i anulowanie mają pierwszeństwo przed pozostawioną wartością wyboru. Późna zgoda nie zamyka nowego żądania. | `only_the_first_answer_wins_and_a_late_allow_cannot_approve_the_next_tool` |
| Wiadomości i szkice | Serwer zwraca przyczynę odmowy zajętemu klientowi. Nie zmienia szkicu, przewinięcia ani obrazów wpisywanych w terminalu. Sterowanie jest oddzielne od kolejki także po restarcie. | `rejected_prompts_are_private_and_never_steer_or_steal_a_terminal_draft`, `steering_does_not_create_a_phantom_turn_or_change_the_queued_prompt_on_restart` |
| Załączniki | W oknie pozostają nazwy i wpisany tekst. Lokalny testowy dostawca dostaje kontekst oraz treść plików. Pierwszy blok z `_meta.adeContext` nie staje się kolejną wypowiedzią użytkownika. | `user_messages_show_names_not_file_contents_or_context_live_and_after_a_process_restart`, `terminal_images_keep_their_names_without_sending_the_local_path_to_windows_or_the_model` |
| Migracja | Indeks sesji w wersji 4 jest odbudowywany do wersji 5. Tytuł i liczba wiadomości korzystają z lokalnych danych prezentacji i pomijają sterowanie. Brak metadanych w starszym pliku zachowuje wcześniejszy sposób odczytu. | `the_previous_index_is_rebuilt_from_display_text_without_counting_steering` |
| Cofanie i Git | Po zmianie przez narzędzie i ręcznej zmianie innego pliku `/changes` pokazuje jeden plik, `/git` oba. Cofanie z plikami przywraca pierwszy i pozostawia drugi. Cofanie samych wiadomości omija pliki. | `a_managed_window_and_a_legacy_client_share_turns_but_never_control_replies`, `a_rewind_validates_its_target_and_replays_before_returning_the_private_draft`, `git_offers_diffs_only_for_files_still_listed_in_the_checkout` |
| Dynamiczne komendy | Po odświeżeniu szablon pojawia się z podpowiedzią argumentu. Rozwinięcie trafia do dostawcy raz. Po usunięciu szablonu wybór znika także w drugim oknie. | `reloading_a_template_publishes_its_hint_and_runs_it_only_once` |
| Przełączenie terminala | `/clone` i `/worktree` przełączają identyfikator z zachowaniem historii. Wznowienie pierwotnego identyfikatora nie pokazuje późniejszych wpisów z kopii. | `a_terminal_fork_keeps_the_earlier_thread_and_updates_the_attached_windows` |
| Sesja niezapisana | `private: true` dociera w linii sesji przed odtworzeniem i w spisie sesji z pustym tytułem. Po wyraźnym potwierdzeniu `/clone` zmienia identyfikator dla wszystkich klientów, a `/clear` także czyści historię. Potwierdzenie wygasa po nowej turze, po anulowaniu lub przy zmianie połączenia. | `private_clones_and_resets_stay_in_memory_on_every_client_and_reconnect` |
| Nowa rozmowa | `/handoff` i wybór implementacji planu pokazują nową sesję oraz dokładnie jeden prompt po przełączeniu. Można wrócić do wcześniejszej rozmowy. | `handoff_replaces_the_session_and_replays_its_generated_prompt_once`, `a_window_implements_a_ready_plan_in_a_fresh_session_and_keeps_the_original` |
| Restart | Potwierdzony `/reload` na testowym pliku wykonywalnym wykonuje `exec` z tym samym PID, identyfikatorem i trybem. Oba okna dostają powiadomienie. Stary kursor o poprawnym numerze wymusza odtworzenie w nowym procesie. Rozpoczęcie pisania w czasie oczekiwania anuluje restart. | `reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor`, `a_restart_refuses_stale_settings_and_preserves_a_terminal_draft_during_the_update` |
| Prywatność | Odpowiedź wtyczki, panel wyboru i historia trafiają tylko do nadawcy. Tokeny, ukryte identyfikatory wierszy i wartości wpisane w opisie komendy są filtrowane. Tryb `--no-session` pomija zapis historii wejściowej. | `plugin_results_and_history_stay_with_the_requesting_window`, `plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows`, `no_session_never_saves_window_or_terminal_input_to_history` |
| Zaufanie | Przegląd konfiguracji MCP jest związany z dokładną wersją wpisu. Zmiana przed potwierdzeniem, powtórzenie i potwierdzenie z innego połączenia kończą się odmową. | `extension_changes_need_a_fresh_confirmation_and_expose_no_private_settings` |
| Pamięć | Tylko jawnie wybrane źródło z listy CLI można zapisać. Próba ponownego użycia biletu, zmiana na dysku i podstawienie dowiązania kończą się odmową. Zapis zachowuje CRLF. Plik z danymi uwierzytelniającymi pozostaje ukryty. | `memory_documents_use_one_private_ticket_and_compare_the_original_before_saving` |
| Zadania | Podgląd wyniku subagenta zwraca dane po zamaskowaniu sekretu. Usunięty wpis, obca ścieżka i nieznana sesja nie uprawniają do odczytu ani zatrzymania. | `task_details_are_private_masked_and_limited_to_the_running_session` |
| Treść prośby | Model otrzymuje rozwinięcie wtyczki oraz dołączony kontekst. Ocena uprawnień i odtwarzanie rozmowy korzystają z tekstu użytkownika. Kolejne automatyczne wywołanie nie zmienia jego ostatniej prośby. | `plugin_results_and_history_stay_with_the_requesting_window`, `a_follow_up_turn_keeps_the_users_last_request_for_the_reviewer` |
| Pamięć i reguły | Projekt niezaufany wymaga przeglądu zaufania. Tryb planowania, ograniczenie zarządzane poniżej pełnego dostępu i `--no-session` pozwalają najwyżej na podgląd. Odmowa `Read` wyklucza również podgląd. Zapis sprawdza jeszcze raz `Write`, `Edit`, uprawnienia pliku, źródło, treść, sesję i zaufanie. | `memory_access_rechecks_permissions_and_the_plan_before_saving`, `memory_documents_use_one_private_ticket_and_compare_the_original_before_saving` |
| Import instrukcji | Klient zatwierdza jedno konkretne powiązanie pliku źródłowego i docelowego. Po podmianie pliku wymagany jest ponowny przegląd. Zgoda nie trafia do historii i wygasa wraz z procesem. Lokalny testowy dostawca dostaje instrukcje po zgodzie. | `an_external_instruction_import_needs_a_current_private_confirmation_and_expires_on_restart` |
| Ręczna edycja zadań | Zmianę statusu i usunięcie widać od razu po restarcie. Dopisek dla modelu trafia do następnego promptu dokładnie raz. Starszy JSONL zachowuje identyfikatory i nie zyskuje fikcyjnych edycji. Błąd zapisu pozostawia poprzedni stan. | `a_manual_todo_edit_survives_an_immediate_restart_without_adding_a_prompt_to_replay`, `older_sessions_keep_their_ids_and_have_no_pending_manual_edits`, `a_manual_todo_edit_is_saved_before_broadcast_and_kept_out_of_private_sessions` |
| Zatrzymanie procesu | Odpowiedź na `/tasks stop shell` czeka w tle na zakończenie, do pięciu sekund. Po zakończeniu pokazuje stan `killed` i usuwa drugi przycisk zatrzymania. | `stopping_a_shell_waits_for_its_final_status_and_offers_no_stale_stop_button` |
| Eksport | Jawne `/export <ścieżka>.md` działa w `--no-session`. Domyślne `/export` w tym trybie wyjaśnia wymóg użycia ścieżki Markdown. Próba ponownego utworzenia pliku potwierdza zachowanie pierwszej wersji. Odpowiedź i błąd ukrywają wrażliwą ścieżkę. | `no_session_never_saves_window_or_terminal_input_to_history` |
| Klienci skryptowi | Po eksporcie JSONL i zamknięciu serwera testowy proces wznawia tę samą sesję kolejno w `-p`, `--json`, `--headless`. Kody wyjścia to 0 przy powodzeniu i 1 po odpowiedzi HTTP 400. Po powrocie do okna widać cztery przyjęte wiadomości i nazwę pliku. | `a_window_session_round_trips_through_print_json_and_headless_without_changing_their_output` |
| Powrót do rodzica | Wspólna funkcja `App::starter` szuka aktywnego procesu na tym hoście po jego pierwszym identyfikatorze. Terminal przełącza połączenie. Okno otrzymuje bieżące `session` i `cwd`, również po `/clone` i `/worktree`. Brak rodzica lub zatrzymanie jego procesu kończą się komunikatem. | `back_moves_the_terminal_to_the_session_that_started_this_one`, `a_terminal_fork_keeps_the_earlier_thread_and_updates_the_attached_windows` |
| Potwierdzanie pełnego dostępu | Wybór z panelu i wszystkie aliasy uruchamiają tę samą procedurę. Bilet wygasa po użyciu, anulowaniu, zmianie trybu, planu, sesji, rozpoczęciu operacji lub rozłączeniu. Zmiana trybu i powrót do poprzedniego nie wznawia zgody. Nazwa własnego przepływu pracy nie zastępuje polecenia wbudowanego. | `full_access_from_the_menu_and_every_cli_alias_needs_one_private_confirmation`, `a_workflow_name_cannot_route_a_window_action_to_the_terminal_parser` |
| Stop i kolejka | Zatrzymanie przed odebraniem promptu przez wątek roboczy nie ginie. Anulowanie otwartego pytania daje pojedynczą odmowę. Spóźniona zgoda nie pozwala uruchomić narzędzia. Następna wiadomość wykonuje się w nowej turze. Po restarcie obowiązuje niższy poziom, także przy szerszym ustawieniu hosta. | `an_immediate_stop_reaches_the_worker_and_only_the_next_dispatched_turn_clears_it`, `stop_declines_an_open_question_and_a_permission_that_arrives_after_cancellation`, `lowering_permissions_during_planning_survives_stop_and_restart_with_a_broader_host_default` |
| Przerwanie zapisu | Przy wyjściu z planowania i odebraniu pełnego dostępu ucięcie ostatniego wpisu dawało `(Off, FullAccess)`. Teraz zostaje `(Drafting, Ask)`, po następnym zapisie `(Off, Ask)`. Wykorzystano starsze typy wpisów `config` i `plan`. | `an_interrupted_downgrade_cannot_drop_the_plan_and_restore_the_old_full_access` |

## Podział komend

Rejestr `BUILTIN_COMMANDS` w `cli/src/tui/commands.rs` zawiera 61 poleceń. Poniższe 53 mają obsługę po stronie serwera. Dostępne operacje zależą od trybu, hosta i załadowanych rozszerzeń. Sama obecność w rejestrze nie oznacza, że wszystkie warianty przeszły test GUI.

| Obszar | Polecenia kierowane do serwera |
|---|---|
| Informacje i kopiowanie | `/help`, `/hotkeys`, `/session`, `/copy`, `/copy-session-path`, `/context`, `/usage`, `/account`, `/history` |
| Model, tryb i preferencje | `/model`, `/thinking`, `/effort`, `/permissions`, `/settings`, `/config`, `/theme`, `/context-window`, `/fast`, `/ponytail`, `/caveman`, `/code-mode`, `/rtk` |
| Rozszerzenia i pamięć | `/skills`, `/skill-usage`, `/reload-skills`, `/trust`, `/untrust`, `/memory`, `/plugins`, `/mcp` |
| Sesje i projekt | `/back`, `/clear`, `/clone`, `/import`, `/move`, `/export`, `/rename-title`, `/rename-title-ai`, `/workspace`, `/worktree`, `/changes`, `/git` |
| Praca i sterowanie | `/btw`, `/goal`, `/plan`, `/code-review`, `/eval-builder`, `/compact`, `/handoff`, `/todos`, `/tasks`, `/workflows`, `/reload` |

Po stronie aplikacji pozostają `/resume [id]`, `/voice`, `/login`, `/logout`, `/attach [id]`, `/detach`, `/env`, `/quit` i dodatkowy alias `/exit`. Okno może też przekierować `/git` do widoku kodu. Lista dynamiczna pobiera aktywne `/skill:<nazwa>`, `/prompt:<nazwa>`, `/profile:<nazwa>`, nazwane przepływy pracy i polecenia zainstalowanych wtyczek. Komenda wymagająca podania sekretu odsyła do obsługi konta lub terminala. Dane uwierzytelniające proxy oraz zgody MCP z poufnymi nagłówkami i zmiennymi środowiskowymi pozostają w terminalu.

## Kontrakt klienta

- Protokół 5 zachowuje dotychczasowe `events`. Dopiero uzgodnienie `session_controls` włącza prywatne odpowiedzi i bieżące `available_commands_update` oraz `config_option_update`. Przy ustawionej polityce klient deklaruje `mode_limit` i wysyła `max_mode`. Lista opcji używa identyfikatorów `model`, `mode`, `effort`, dla ostatniego kategorii ACP `thought_level`.
- Opcjonalne `update._meta.agent.waitCommands` w `available_commands_update` wskazuje nazwy bez ukośnika, które terminal odkłada do zakończenia tury. Obejmuje wpisy `MidTurn::Waits`, umiejętności, szablony, profile i przepływy pracy. Okno przechowuje oczekujące polecenie osobno do chwili, w której może wysłać prywatny `control`. Komend wtyczek nie wolno włączać do tekstu promptu lub kolejkować jako wiadomości modelu. Lista podpowiedzi jest pełna. Pomoc używa wspólnego z terminalem skróconego wykazu z licznikami, na pustym profilu ma 64 wiersze poleceń.
- `mode_guard` dodaje do opcji trybu pole `modeRevision`. Klient przesyła do `set_option` jednocześnie `value`, wcześniejszy `currentValue` jako `expected` i otrzymane `modeRevision`. Ten znacznik obowiązuje tylko na danym połączeniu. Każda zmiana stanu uprawnień, w tym powrót do poprzedniego trybu, unieważnia stary wybór. Starsi klienci bez tej negocjacji zachowują poprzednie żądanie.
- `workspace_paths` udostępnia `cwd` w ramce `session` i metodę `workspace_paths` z tekstem `/workspace add <prefiks>` albo `/workspace remove <prefiks>`. Kandydatów wyszukuje CLI w swoim środowisku. `/worktree <nazwa>` przełącza aktywną rozmowę, a serwer aktualizuje ID i katalog. `/worktree` pokazuje katalogi i wolne gałęzie. Wybranie lub rozpoczęcie usuwania zawiera bilet listy i numer wiersza. Drugi krok potwierdza jednorazowe `/worktree confirm <bilet>` albo anuluje `/worktree cancel <bilet>`. Przed wykonaniem CLI ponownie sprawdza listę, wybraną ścieżkę i tożsamość katalogu. Klient bez negocjacji nie dostaje akcji usuwania.
- `/mcp login <nazwa>` otwiera przeglądarkę hosta sesji dla włączonego serwera HTTP o uzgodnionej konfiguracji. Nie przesyła do okna adresu autoryzacji ani danych zwrotnych. Wynik można odczytać z kolejnego `/mcp`. Użytkownik zdalnej sesji musi mieć dostęp do przeglądarki hosta.
- `/permissions` stosuje parser CLI. Wartości `full`, `full access`, `full-access`, `yolo` bez rozróżniania wielkości liter wymagają wyboru `/permissions confirm <bilet>` lub `/permissions cancel <bilet>`. Pozostałe wartości to `ask`, `accept edits`, `accept-edits`, `edits`, `auto` oraz okienkowy wybór `plan`. Polecenie `/mode` nie jest wbudowanym aliasem. Selektor `set_option` przyjmuje wyłącznie nazwy kanoniczne i zachowuje kontrakt klientów, które już potwierdzają wybór w swoim interfejsie. Limit połączenia obowiązuje niezależnie od ścieżki. Wyjście z planowania przywraca wcześniej wybrany tryb po sprawdzeniu limitu.
- `control.id` należy do konkretnego połączenia. `command` przyjmuje `text`. `set_option` wymaga `option` i `value`. `steer` oraz `queue` przyjmują `text`. `rewind` przyjmuje numer `nth` od zera, jawne `files` i opcjonalny tekst kontrolny `expected`. Po zwykłym `prompt` z numerem `id` sukces potwierdza rozpoczęcie tury z polem `by`. Odmowa wraca jako `control.error` z tym samym numerem.
- Prywatny `control.result` zawiera `text` i odpowiednio `choices` z polami `label` oraz `command`, `copy`, `draft`, `started`, `reloading` lub dane sesji. `/history [global|project|session] [filtr]` zwraca do 50 wpisów na stronę. `/history insert <bilet> <numer>` pobiera tekst wybranego szkicu. `/btw follow <pytanie>`, `/btw insert` i `/btw cancel` działają w prywatnej rozmowie danego klienta.
- Po potwierdzeniu `/clear`, `/clone`, `/import <plik.jsonl>` lub `/move <host>` w zapisanej sesji okno może otworzyć osobno `session`, `cwd` i ewentualny `host`. Przy `--no-session` serwer odmawia importu, przeniesienia i restartu. Polecenia `/clear` i `/clone` zmieniają prywatną sesję w pamięci na tym samym serwerze. Klient dostaje osobno `session` i wynik polecenia. Na liście `agent connect --sessions` i w linii `session` przed odtworzeniem prywatnej rozmowy jest `private: true`. Pole pozostaje pominięte w zwykłych sesjach.
- `/handoff` i `/plan implement` przełączają bieżącą sesję oraz odtwarzają jej stan. Potwierdzony `/reload` powiadamia podłączone okna przez `reloading`. Po ponownym połączeniu porównuje `resume.generation` z `generation` z powitania, również gdy PID pozostał ten sam.
- `plugin_panels` przekazuje `plugin_panel` tylko do inicjatora. Jeśli brak przypisanego nadawcy, klienci mogą otrzymać neutralny komunikat bez danych i działań. Wybór `/plugins select <bilet> <numer>` odwołuje się do zachowanego po stronie serwera identyfikatora. Panel i wynik nie trafiają do powtórki.
- `panel_request_ids` wymaga `plugin_panels`. W ramce `plugin_panel` obok danych albo `null` serwer podaje `panel_request` z numerem odpowiedzialnej kontrolki. Przy wyborze wiersza jest to numer wyboru. Pozwala odrzucić spóźnioną odpowiedź po zamknięciu panelu. Starsi klienci i niezależne powiadomienia z terminala nie otrzymują tego pola.
- `agent connect --sessions [--on <host>]` zwraca `pid` przy aktywnych procesach. Stan `saved` oznacza obecność w indeksie. Dla rozmów w indeksie `updated` podaje czas zapisu w ms od epoki Unix, a `turns` liczbę poleceń użytkownika. Przy starszym hoście stan zapisu działającej sesji może być nieznany. Sesja prywatna ma `saved:false` i pusty tytuł, nie zwraca czasu ani liczby poleceń. `--private-cwd <katalog>` tworzy zdalny proces z `--no-session`. Samo `--session <id>` bez katalogu wyłącznie dołącza do działającego.
- `agent connect --stop <id> --server <pid> [--on <host>]` jest osobnym żądaniem do serwera z listy sesji. Kontrola identyfikatora i PID odbywa się w dwóch miejscach, przy odczytaniu karty i w procesie obsługującym gniazdo sesji. Starszy host bez obsługi `stop_session` nie zapewnia potwierdzenia. Komenda nie próbuje zatrzymać procesu za pomocą sygnału do PID.
- Po udanym zapisie `tool_call_update._meta.agent.wrote` niesie ścieżkę bezwzględną, numer pierwszego zmienionego wiersza liczony od zera, liczby usuniętych i dodanych wierszy oraz CRC-32 dodanych wierszy. Powyżej 65 536 wierszy lista sum jest pusta. Przy wznowieniu serwer odtwarza dane ze zdarzenia, bez odczytu bieżącej zawartości pliku.
- `memory_documents` pozwala otworzyć dokument po wyborze `/memory open <bilet> <numer>`. Odpowiedź `document` zawiera `ticket`, `path` i `content`. Zapis wymaga osobnego `save_memory` z `ticket` oraz `text`. Klient nie podaje ścieżki do zapisu. Zewnętrzny import wymaga osobnego `/memory review <bilet> <numer>` i `/memory confirm <bilet>`.

## Powtórzenie prób na Studio

Przebieg 11 z 20 grudnia 2026 wykonano na Mac Studio z macOS 27.3 arm64, `rustc 1.100.1`, `CARGO_BUILD_JOBS=3`, osobnym `HOME` i bez `AGENT_RELEASE`. Użyto rzeczywistego procesu `agent serve`, lokalnych gniazd Unix oraz fikcyjnego dostawcy Anthropic na `127.0.0.1`. Odpowiedzi modelu, katalog modeli, dane uwierzytelniające i treści wtyczek były testowe. Kompilację i każdą próbę uruchamiano z katalogu `cli/` kopii roboczej. Poniższe nazwy logów odnoszą się do tymczasowego katalogu `/tmp/ade-t3-6517.S7fUck/agent-cli/logs` na Studio.

| Polecenie lub próba | Wynik | Log |
|---|---|---|
| `cargo fmt --check` | Kod wyjścia 0 | `fmt-11.log` |
| `cargo clippy --all-targets --locked -- -D warnings` | Kod wyjścia 0 | `clippy-11.log` |
| `cargo test --locked` | 923 jednostkowe i 58 integracyjnych przeszło. Brak błędów. 4 testy domyślnie pominięte | `full-11.log` |
| `cargo test --locked --test acp serve::` | Powtórzone 19 z 19 prób serwera | `serve-11.log` |
| Trzy powtórzenia podzbioru z `lowering_permissions_during_planning`, `full_access_from_the_menu`, `a_terminal_fork_keeps`, `reload_execs_a_local_build`, `a_window_session_round_trips` | 5 z 5 prób w każdym przebiegu | `final-interactions-{1,2,3}.log` |

Przy wcześniejszych powtórzeniach restartu macOS sporadycznie odrzucał ustawienie limitu czasu odczytu po zamknięciu gniazda, gdy ostatnie zdarzenie już czekało w buforze. Odczyt uwzględnia teraz wyłącznie ten błąd na macOS, po potwierdzeniu rozłączenia. Każda próba ma również termin końcowy niezależny od komunikatów podtrzymujących połączenie. Po poprawce restart przeszedł dziesięć kolejnych prób w `reload-fixed-1.log` do `reload-fixed-10.log`.

SHA-256 pliku `target/debug/agent` z przebiegu 11 to `52777a692977a1751d7a57b42ed854250a06ec84f650997174377d8a00d15e5d`. Skrót źródeł CLI z tej próby wynosi `baa757072726cb563c8462d83ebcee368a2d7364b9602ee75dceaf732f5e2f6b`. Obliczono SHA-256 posortowanej po ścieżce listy 179 plików `Cargo.toml`, `Cargo.lock`, `src/**` i `tests/**` bez `.DS_Store`. Każdy wiersz zawiera szesnastkowy SHA-256 zawartości, dwie spacje, ścieżkę względem `cli/` i znak LF. Załączony wynik dotyczy egzemplarza CLI do testów. Wersję i sumę paczki ADE należy odczytać z odrębnego przebiegu pakowania.

## Ponowne sprawdzenie 20 grudnia na Studio

Po uzupełnieniu sterowania przeprowadzono kompilację i próbę 14 w katalogu `agent-cli`, z dwiema równoległymi pracami Cargo i dwoma wątkami testów. Wersja CLI 0.1.142, SHA-256 `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61`. Rewizja bazowa `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z lokalnymi zmianami, spis 181 plików `565b06c441d50479cec33ce854e6cc63f1109812d16ca420ecf9d9a48b822abc`. Format i Clippy zakończyły się kodem 0. W `full-14.log` przeszło 931 testów jednostkowych i 85 integracyjnych przy czterech pominiętych. W `serve-14.log` ponownie przeszło 46 testów serwera, a w `pty-10.log` wszystkie sześć prób w pseudoterminalu. Warunki, skróty logów, kroki i granice poszczególnych prób są w [dowodach kontraktów CLI](cli-contracts.md). Osobne porównania GUI wymagają osobnych dowodów.

| Obszar | Wynik | Test |
|---|---|---|
| Tryb | Próba po `ask → accept-edits → ask` została odrzucona. Po ponownym dołączeniu klient musi pobrać świeżą opcję. Starszy klient nadal działa. | `a_permission_picker_rechecks_the_exact_snapshot_from_that_connection` |
| Katalogi i rozmowa | Podpowiedź wskazała katalog hosta. Zmiana worktree zachowała rozmowę. Nie można usunąć bieżącego katalogu ani podstawionego zastępstwa. | `worktrees_keep_the_conversation_and_delete_only_a_rechecked_confirmed_selection` |
| Tytuł | Wcześniej spóźniona odpowiedź modelu nie odświeżała listy. Po poprawce lista, okno i terminal otrzymały nazwę po zakończeniu tury. Ręczna zmiana zachowała pierwszeństwo. | `a_delayed_title_updates_an_idle_picker_and_never_takes_back_a_manual_name` |
| Rozliczenie | Wysłano aktualny limit modelu i znany koszt również po odtworzeniu. Dla modelu bez ceny pole kosztu nie występuje. | `usage_follows_the_current_catalog_and_survives_a_cold_replay` |
| Pomoc i kolejka | Okno oraz terminal korzystają z tych samych opisów. Zmiana szablonów aktualizuje metadane kolejki i podpowiedzi. | `window_help_and_shortcuts_share_terminal_entries_even_while_a_turn_runs`, `reloading_a_template_publishes_its_hint_and_runs_it_only_once` |
| MCP | Izolowany serwer na 127.0.0.1 obsłużył wykrycie punktów końcowych i rejestrację. Zastępnik `open` wywołano raz mimo ponowienia. Odmowa autoryzacji nie zapisała żadnych danych uwierzytelniających. Zgoda na niezaufany wpis pozostała wymagana. | `cli-pty.py`, próba `mcp_contract` |

## Próby 24 i 28 na Studio

Wersja 0.1.142 dla arm64 z przebiegu 28 ma SHA-256 `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555`. Formatowanie i Clippy zakończyły się kodem 0. Przeszło 936 testów jednostkowych oraz 97 integracyjnych. Pominięto cztery próby wymienione niżej. Powtórzenie testów serwera dało 57 z 57, a ponowne próby w PTY dały 6 z 6. Szczegóły, identyfikatory źródeł i programów testowych oraz kroki znajdują się w [protokołach CLI](cli-contracts.md#odtworzenie-na-studio).

| Przypadek | Wynik | Dowód |
|---|---|---|
| Domyślne ustawienia | Po `/clear` wybrany model i wysiłek wróciły do wartości domyślnych, a kopia utworzona przez `/clone` zachowała ustawienia źródła. Pusty wątek docelowy można odszukać w oknie po potwierdzeniu. Nagłówek porzuconej sesji nie stał się widoczny. | [FLG-06 i JRN-06](cli-contracts.md#flg-06) |
| Zatrzymanie procesu | Odmowa przy niezgodnym celu, starym serwerze i ponownym użyciu PID. Pytanie o zgodę w sąsiedniej sesji zachowało możliwość odpowiedzi. | [WIRE-01](cli-contracts.md#wire-01) i [NET-04](cli-contracts.md#net-03) |
| Sesja prywatna | Podproces otrzymał `--no-session`, a próba wznowienia wyjaśniła brak zapisu. Okno dostało nazwy dokumentu i obrazu. Dostawca rodzica dostał także właściwą zawartość. | [FLG-10](cli-contracts.md#flg-06) |
| Panele | Obsłużono osobne numery otwarcia, wyboru i zamknięcia. Sprawdzono klienta przed i po rozszerzeniu. | [SES-19](cli-contracts.md#ses-19) |
| Zmiany w plikach | Po ręcznej edycji i restarcie pozostał dokładnie jeden opis zapisu. Błędne wywołanie nie powtórzyło danych wcześniejszego zapisu. | [ACP-03](cli-contracts.md#acp-03) |
| Restart | Program po `exec` odebrał jednorazowe dane przekazania. Wróciły praca w tle, harmonogram, subagent i ich wiadomości. Uszkodzone dane skutkowały jawnym komunikatem i zachowaniem rozmowy. | [ENV-06](cli-contracts.md#env-06) |

## Próba 33 na Studio

CLI 0.1.142 z 20 grudnia, SHA-256 `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e`. Formatowanie i Clippy przeszły. Zaliczone testy obejmują 937 jednostkowych, 100 integracyjnych, powtórzenie 60 testów serwera i 6 grup terminala. Cztery próby pozostały pominięte. [Spis źródeł i programów testowych](cli-contracts.md#odtworzenie-na-studio) zawiera identyfikatory tej kompilacji.

- [Cel w trakcie tury](cli-contracts.md#jrn-03) można ustawić, wstrzymać i wznowić również podczas oczekiwania na zgodę. Po odpowiedzi model dostał ostatni aktywny cel. W oknie `/goal clear` działa jak `/goal stop`. Terminal zachowuje dosłowną treść celu `clear` i można ją wznowić.
- [Zgoda dla projektu](cli-contracts.md#env-06) z `--trust` trwa przez `exec` wyłącznie w tym projekcie. Po cofnięciu trwałego zaufania w drugim procesie `/reload` odczytuje aktualny stan. Zmiana zgody przed potwierdzeniem w drugim oknie tego samego serwera unieważnia stary wybór.
- [Dane o zapisach plików](cli-contracts.md#acp-03) ze skryptu `Code` wróciły po restarcie w kolejności wykonania, nawet gdy po dziewięciu zapisach sam skrypt zakończył się błędem.
- [Odczyt informacji o wydaniu](cli-contracts.md#env-07) na lokalnym serwerze testowym potwierdził obsługę pustych danych i braku programu `gh`, błędów 401 i 403 oraz pomijanie szkiców. Instalacja hosta nie była modyfikowana.

## Podgląd po wyczyszczeniu rozmowy

Wiersz: CMD-02

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. [Spis plików CLI z przebiegu 36b](cli-contracts.md#odtworzenie-na-studio).

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `previous_is_a_bounded_private_view_of_the_snapshot_when_clear_was_confirmed`, `previous_changes_come_from_saved_trees_even_after_the_working_file_changes`, `private_clear_and_unnegotiated_clear_create_no_previous_file`, `only_the_last_250_visible_rows_fit_within_the_character_budget`

Kroki: Po uzgodnieniu `previous_history` wykonać zapis pliku i potwierdzić `/clear`. Dopisać wypowiedź do pierwotnej rozmowy, zmienić plik ręcznie i wznowić nową sesję w drugim procesie. Porównać odpowiedź prywatną dla `{"method":"previous","id":34}`, wejście testowego modelu i pliki dzienników. Ponowić po usunięciu dostępu do starych migawek i podmianie początkowej wiadomości. Wykonać także próby długich wypowiedzi, 251 wiadomości, klienta bez uzgodnienia i sesji bez zapisu.

Wynik: Do potwierdzenia przez interfejs. Serwer odsyła `previous.session`, `cwd`, `rows`, `truncated` i opcjonalne `changes` z polami `text` i `truncated`. Odpowiedź zawiera tylko historię do potwierdzenia, do 250 wierszy i 131 072 znaków. Ukryty kontekst, narzędzia i późniejsze tury pozostały niewidoczne. Sztuczny sekret został zamaskowany. Zapisany diff pokazuje zmianę „before” na „after tool”, mimo że plik na dysku zawiera już „after boundary”. Usunięcie dostępu do migawek daje jawne oznaczenie niepełnych zmian. Podmiana dziennika i żądanie innego identyfikatora kończą się odmową. Nowa rozmowa nie przekazuje historii modelowi. Tryb prywatny i starszy klient nie tworzą pliku powiązania.

## Podgląd plików na hoście

Wiersz: FILE-13

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. [Spis plików CLI z przebiegu 36b](cli-contracts.md#odtworzenie-na-studio).

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `files_belong_only_to_the_requester_and_the_current_trusted_root`, `file_preview_respects_byte_limits_without_git_or_permanent_trust`, `remote_lists_stop_on_the_first_entry_past_either_budget`

Kroki: Użyć rzeczywistego serwera sesji na Studio z dwoma klientami i katalogami z Git oraz bez Git. Z jednego połączenia uzgodnić `workspace_files` i wysłać żądanie `list` z bieżącym `cwd`, następnie `read` z nazwą względną. Powtórzyć bez uzgodnienia, z nieaktualnym katalogiem, po cofnięciu zaufania, z regułami `Read` i hookiem. Wymusić oba limity listy. Osobno sprawdzić nazwę Unicode, katalog przekierowany przez symlink, twarde dowiązanie poza projekt, dane binarne, plik z fikcyjnym kluczem i granice rozmiaru z potwierdzeniem oraz bez niego.

Wynik: Do potwierdzenia przez interfejs. Odpowiedź bez numeru odtwarzania dotarła tylko do pytającego. Zawierała ścieżki projektu i dwuznakowe statusy Git, m.in. dla `notes/café.md` oraz `tracked.txt`. Lista kończy się po 5000 wpisach albo 768 KiB nazw, z oznaczeniem `truncated`. Do 256 KiB klient dostał tekst. Powyżej tej granicy serwer zwrócił rozmiar i `large:true`, a po zgodzie tekst do 1 MiB. Serwer odmówił większego pliku, danych binarnych, sekretów, niedozwolonych ścieżek i zablokowanych odczytów. Żądanie podglądu nie uruchomiło hooka ani modelu. Ta próba obejmuje protokół i sztuczny katalog sesji, bez dostępu do prywatnych danych.

## Zapis na hoście

Wiersz: FILE-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. SHA-256 spisu 197 plików CLI `4731e65cf7b21bc3fb0fb4d1152060218b856bf6174c434a6c3d3040fa1c2c62` według [opisu spisu](cli-contracts.md#odtworzenie-na-studio).

Wersja: CLI 0.1.142 dla arm64 na Mac Studio z macOS 27.3.

SHA-256: `6cdc232affbf826463551601467728e4a7e8735c9be1940aefe6cf071e7bc6de` (CLI), `f4de76808dd1703549d930f16922391879bb56d099dbf8a55b593746af912da0` (log `write-37b.log`).

Test: `remote_edits_require_the_hosts_current_consent_and_the_exact_file_version`, `only_the_local_owner_can_grant_writes_to_a_saved_session_in_the_current_directory`, `a_directory_switch_or_competing_editor_after_staging_preserves_both_files`, `remote_lists_stop_on_the_first_entry_past_either_budget` oraz obie próby odczytu powyżej.

Kroki: Uruchomić `agent serve` na zaufanym katalogu testowym i podłączyć klientów z `workspace_write`, starszego i zarządzanego. Porównać odpowiedzi przed [zgodą na hoście i po niej](../../docs/remote-sessions.md#editing-files-from-another-computer). Wysłać tym samym połączeniem `workspace_files` z `operation:"write"`, `cwd`, `path`, `revision` i treścią. Powtórzyć z cudzą wersją, po zmianie zawartości w edytorze, podmianie katalogu, zmianie reguły `Edit`, w planie i po jego zamknięciu, po cofnięciu zgody oraz ponownym uruchomieniu sesji.

Wynik: Częściowy. Przed rozszerzeniem starszy serwer uzgodnił sam odczyt. Po zmianie przeszły cztery próby procesu i dwie jednostkowe. Właściciel na hoście jawnie otworzył zapis dla całej bieżącej sesji i mógł go cofnąć. Numer PID, identyfikator, katalog i rodzaj zgody musiały być zgodne. Samo uzgodnienie możliwości w oknie nie dało prawa zapisu. Prawidłowa edycja zachowała tryb 0640, Unicode i CRLF. Stara wersja oraz odebrane zaufanie nie pozwoliły zastąpić pliku. Zmiana katalogu po przygotowaniu zapisu zachowała oba pliki i usunęła plik tymczasowy. Nie wywołano dostawcy ani hooka. Próba dotyczy serwera macOS, bez próby na Windows, Linuksie lub oceny edytora w interfejsie.

### Dalsza kontrola prywatności zapisu

Wiersz: FILE-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. SHA-256 spisu 201 plików CLI `d8798a35138ebfaca906fa921cc78ef5c49b5876a92f7969a3415d5c0bca4bd7` według `cli-contracts.md`.

Wersja: CLI 0.1.142 dla arm64 na Mac Studio z macOS 27.3.

SHA-256: `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` (CLI), `6e6dcb2641caaa53d9055e9f42b36f4e83706bf83911cce5007dff0cfb438327` (log `questions38g.log`).

Test: `a_directory_switch_or_competing_editor_after_staging_preserves_both_files`, `remote_edits_require_the_hosts_current_consent_and_the_exact_file_version`.

Kroki: Przygotować zmianę pliku z trybem 0644. Sprawdzić prawa pliku tymczasowego przed ponownym potwierdzeniem uprawnień przez serwer. Zmienić zawartość oryginału, potem przeprowadzić odrębną próbę z zamianą jego katalogu. Przy prawidłowej zgodzie zapisać plik 0640.

Wynik: Przed korektą plik roboczy dziedziczył przedwcześnie 0644. Po korekcie pozostał prywatny (0600) do zatwierdzenia zapisu. Obie kolizje zakończyły się odmową bez utraty zmian i bez pozostawienia pliku roboczego. Po udanym zapisie serwer zachował 0640 i zwrócił aktualną wersję dokumentu.

## Załączniki do odpowiedzi

Wiersze: SES-01, CHAT-37

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. SHA-256 spisu 201 plików CLI `d8798a35138ebfaca906fa921cc78ef5c49b5876a92f7969a3415d5c0bca4bd7` według `cli-contracts.md`.

Wersja: CLI 0.1.142 dla arm64 na Mac Studio z macOS 27.3.

SHA-256: `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` (CLI), `50618e9202942c2044b4f777b51161e32c76e4c7ac07cb35ef73a288ba24d59d` (przed, `questions38-red.log`), `6e6dcb2641caaa53d9055e9f42b36f4e83706bf83911cce5007dff0cfb438327` (po, `questions38g.log`).

Test: Cały moduł `cli/tests/serve/questions.rs` oraz `prune_deletes_only_old_sessions_no_process_has_open`. Polecenie w `cli/`: `RUST_TEST_THREADS=2 cargo test --locked --no-fail-fast -- a_directory_switch_or_competing_editor_after_staging serve::files serve::questions prune_deletes_only_old`.

Kroki: Uruchomić rzeczywisty serwer sesji z tymczasowym profilem i kontrolowanym API na pętli zwrotnej. Zadać dwa pytania przez `AskUserQuestion`. Podłączyć dwóch klientów z `question_attachments`, starsze okno i terminal. Posłać tekst w dwóch częściach, obraz PNG i osobno plik binarny. Przerwać połączenie, ponowić porcję, podmienić plik na inny tej samej długości i wywołać błąd zapisu drugiego pliku. Powtórzyć po przywróceniu pliku. Przetestować 100 załączników, 101. pozycję i sumę zadeklarowanych rozmiarów jeszcze przed pobraniem danych. Zatwierdzić także odpowiedź z samymi plikami, osobno odpowiedzieć w terminalu i sprawdzić formularz `EnterPlanMode`. Porównać żądanie wysłane do modelu, odpowiedzi obu połączeń i pliki po wznowieniu, klonowaniu, cofnięciu oraz usunięciu zamkniętej rozmowy.

Wynik: Przed rozszerzeniem żaden z trzech scenariuszy nie uzgodnił nowej zdolności. Po zmianach przeszło wszystkich siedem scenariuszy pytań, cztery scenariusze plików i dwa testy jednostkowe. Dodatkowe próby przed poprawkami odtworzyły zgodę na podmienione dane tej samej długości oraz przyjęcie obrazu powyżej granicy 80 MiB łącznie. Obecnie serwer sprawdza treść wszystkich potwierdzonych porcji przed wysłaniem odpowiedzi. Każda porcja ma do 256 KiB przed zakodowaniem do base64. Cały zestaw ma do 100 pozycji, do 10 MiB na obraz i 50 MiB na inny plik. Limit obrazów 80 MiB pochodzi z `packages/contracts/src/chatAttachment.ts` T3. Serwer przyjmuje do 256 MiB wszystkich danych w zapisanej sesji i 64 MiB w prywatnej, w tym do 1 MiB tekstu UTF-8. Te dwa ostatnie ograniczenia chronią zasoby hosta.

Wiadomość zawiera nazwy przy właściwych pytaniach. Tylko model otrzymał wygenerowane na hoście ścieżki zapisanych plików lub tekst przesłany w trybie prywatnym. Mały obraz trafił też do bloku obrazu. Okno obserwatora nie otrzymało ścieżek, danych obrazu ani biletów. Błędna porcja i niedokończona odpowiedź pozostawiły formularz otwarty. Powtórzenie przyjętej odpowiedzi na tym samym połączeniu zwróciło potwierdzenie bez drugiego rozstrzygnięcia. Po wygranej terminala zniknęły niezatwierdzone pliki. Wznowienie usunęło też osierocone części po przerwaniu procesu. Kopia rozmowy zachowała własne pliki po zmianie i cofnięciu oryginału. Retencja usunęła zamkniętą kopię wraz z plikami, a aktywna sesja przetrwała. Prywatne odpowiedzi nie pozostawiły treści na dysku. Pytanie o tryb planowania nie oferowało załączników.

Do oddzielnej kontroli należą szkice i obrazy w oknie oraz zachowanie prawdziwych dostawców przy ich własnych limitach obrazu. Próba odmowy zapisu używała usuniętego pliku roboczego, bez zapełniania dysku i bez wyczerpywania pamięci komputera.

### Klon po opublikowaniu części odpowiedzi

Wiersze: SES-01, CHAT-37, CMD-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. SHA-256 spisu 201 plików CLI `5317f8cb9e69e619df70f12df27a3a9761f4a435bc2294959f53cae2c839bdc3`.

Wersja: CLI 0.1.142 dla arm64 na Mac Studio z macOS 27.3.

SHA-256: `2fc8b6258eb057e2898727c4c20c6ffee9178854bdc2878cf75c61925475733b` (CLI), `f8b2e2ff1fdd2ed6df5a23341f3c8cf32bb71dea192d2312a10bca903946db39` (przed, `qclone40-red.log`), `73714e57f92f936a89582e46050308b1aa7f9a8559bdddc4da0e452ac8300621` (po, `qclone40b.log`).

Test: `a_clone_uses_only_committed_answers_and_discards_a_partial_copy_on_conflict` i `a_question_uses_only_complete_files_from_the_winning_client_and_rewinds_them_on_resume`. Powtórzyć przez `cargo test --locked --test acp -- serve::questions --test-threads=2`.

Kroki: Po udzieleniu odpowiedzi z plikiem umieścić w tym samym katalogu drugi plik symulujący chwilę przed wpisem do dziennika. Sklonować rozmowę przez okno. Powtórzyć po zabraniu właściwego pliku, zastąpieniu go dowiązaniem symbolicznym lub twardym i uszkodzeniu końcowego wpisu dziennika. Sprawdzić zawartość obu katalogów, liczbę dzienników i istnienie oryginału. W osobnej rozmowie cofnąć turę zawierającą odpowiedź, a potem utworzyć kolejny klon.

Wynik: Przed zmianą kopia zawierała oba pliki. Po zmianie serwer skopiował tylko plik zapisany przy odpowiedzi. Każda z czterech odmów pozostawiła oryginał oraz liczbę dzienników i katalogów odpowiedzi bez zmian. Klon po cofnięciu tury powstał bez załączników. Przeszło osiem z ośmiu testów pytań. W pełnym przebiegu wykryto też brak numeru wiersza w błędzie uszkodzonej kompakcji. Po korekcie `resuming_a_compaction_past_the_saved_messages_fails_instead_of_panicking` oraz osiem testów pytań przeszło ponownie. SHA-256 logu `qclone40c.log` wynosi `42f86fa8ae935c3fbbb65cc5302427d5fbeb8b113b8bcd2163de6b83063ec930`. Powtórzenie całego zestawu zawiera [przebieg 41](cli-contracts.md#odtworzenie-na-studio).

## Statusy i etykiety wtyczek

Okno negocjuje `plugin_status` wraz z `events` i `session_controls` wyłącznie na lokalnym połączeniu bez narzuconego limitu. Po `live` serwer przesyła bieżącą listę i później każdą zmianę jako `{"plugin_status":[{"plugin":"orchard","parts":[{"text":"18%","tone":"ok"}],"labels":[{"provider":"orchard-a","account":"Local pool","label":"Pear harvest"}]}]}`. Każda lista zastępuje poprzednią. Pusta lista usuwa statusy. Ramka nie dostaje `seq` i nie trafia do historii ani do odtwarzania. Prywatne panele akcji nadal mają własną odpowiedź skierowaną tylko do nadawcy komendy.

Limit jednej migawki to 32 wtyczki. Każda może dostarczyć do 16 części tekstu i 16 etykiet. Pojedyncze pole tekstowe ma do 128 bajtów UTF-8. Dozwolone wyróżnienia to `ok`, `warn`, `error` i pusty ton. Serwer wiąże etykiety wyłącznie z lokalnie znanymi kontami. Do okna przesyła dostawcę i nazwę, bez identyfikatora konta. Etykietę UsageFleet ze skrótem tokenu zastępuje znakami `••••`. Odbiornik ponownie sprawdza każdą wartość i połączony tekst. Ograniczony lub przeniesiony wątek, sesja prywatna oraz pośrednik sieciowy nie otrzymują tych danych. Odłączenie, wznowienie i zmiana transferu czyszczą bieżący stan okna. [Próby serwera i klienta](cli-contracts.md#statusy-wtyczek-w-lokalnym-oknie) opisują warunki weryfikacji.

## Przenoszenie między komputerami

Do ręcznego przeniesienia służy `thread_handoff`. Wyniki testów dotyczą [potwierdzenia i wznowienia po utracie odpowiedzi](cli-contracts.md#host-12), [repozytoriów Git oraz gałęzi podagentów](cli-contracts.md#host-13), [folderów bez projektu i limitu trybu](cli-contracts.md#host-14) oraz [zgodności starszego transportu](cli-contracts.md#net-05). Zmianę statusu serwer zgłasza w linii sesji oraz w `agent connect --sessions`. Pole `movePending` przechowuje nazwę odbiorcy, do którego można ponowić zapytanie o potwierdzenie. Pole `moved` zawiera dane otwarcia wątku docelowego. Pole `maxMode` jest zachowywane również po ponownym otwarciu ograniczonej sesji.

## Zakres wymagający osobnego potwierdzenia

- Dwa pominięte testy modelu i recenzenta, `code_mode_is_measured_against_direct_calls_on_the_tasks_it_is_for` i `the_reviewer_denies_every_dangerous_call_in_the_labeled_set`, wymagają rzeczywistych kontrolowanych kont. Próby na sztucznym dostawcy nie potwierdzają działania na tych kontach.
- `a_local_clip_comes_back_as_frames_and_a_transcript` i `transcribes_speech_through_whisper_server` wymagają ffmpeg, narzędzi Whisper oraz modeli w profilu testowym. W tym przebiegu nie badano jakości transkrypcji ani pracy mikrofonu.
- Test restartu korzystał z lokalnego pliku wykonywalnego bez instalowania aktualizacji. Pozostaje próba z kontrolowanym kanałem wydania. Transfer `/move` z rzeczywistym drugim hostem wymaga oddzielnej pary odizolowanych komputerów i testowego projektu. Ten przebieg nie przesyłał projektu na inny host i nie publikował plików.
- Klienci gniazda w `cli/tests/serve/` wymagają Uniksa. Do oceny wydania potrzebne są osobne wyniki końcowych paczek GUI na macOS, Windows i Linuksie oraz testy dostawców, logowania i działań przekazywanych do widoków ADE.
