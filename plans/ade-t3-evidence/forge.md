# Forge: hosty, PR, CI, stosy, zgłoszenia i akcje Git (T3-123…T3-131, FORGE-01…16, DIFF-09…14)

Wzorzec: T3 Code `0.1.18-nightly.20261220.6517` (`3f4e5a21`), `docs/user/source-control.md`,
`apps/web/src/components/{GitActionsControl.tsx,pullRequest/*,issue/*,settings/SourceControl*.tsx,settings/IssueTrackerSettings.tsx}`.
Lokalna kopia tylko do odczytu: `/tmp/ade-t3-6517.S7fUck/t3`.

Istniejący rdzeń `ade/core/src/forge.rs` zostaje bez zmian (GPUI `ade/src` i `wake.rs` nadal go używają). Nowy kod
jest w `ade/tauri/src/forge.rs` i `ade/tauri/src/forge/*.rs` oraz w `ade/web/src/forge*`.

## Zasady

1. **Żadnych dowolnych programów.** Rust uruchamia wyłącznie programy ze stałej listy: `git`, `gh`, `glab`, `fj`,
   `gt`, `az`, `cafe`, `origin`, `src`, dla Linear i Jira `curl`, a do odczytu odwołań do sekretów `security`
   (Keychain) i `op` (1Password). Strona nie podaje nazwy programu ani argumentów,
   tylko typowane akcje. Wartości od użytkownika idą jako `--flaga=wartość` albo po `--`, więc tekst zaczynający się
   od `-` zostaje tekstem.
2. **Potwierdzenie egzekwuje Rust.** Akcja, która coś scala, zamyka, usuwa, publikuje albo pisze na gałęzi domyślnej,
   bez `confirm` nie robi nic i zwraca `ForgeOutcome.confirm` (`token`, `title`, `detail`). Token jest związany z
   procesem, katalogiem, akcją i stanem (`HEAD`, numer, `headRefOid`), więc zgoda na jeden stan nie przechodzi na inny.
3. **Sekrety nie przechodzą przez stronę.** Ustawienia trzymają tylko odwołania `keychain:<service>` albo
   `op://vault/item/field`. Zwykły token w polu jest odrzucany z komunikatem. Token trafia do programu przez
   środowisko procesu potomnego (`GH_TOKEN`) albo przez stdin (`curl --config -`), nigdy przez argumenty ani log.
4. **Zakres katalogu.** Komenda działa tylko w katalogu sesji (`{ session }`) albo zarejestrowanego projektu
   (`{ project }`); inne ścieżki odrzuca.
5. **Błąd mówi, co się stało, co zostało i co dalej.**

## Kontrakt dla właściciela okablowania

### Rejestracja

1. `mod forge;` już jest w `ade/tauri/src/main.rs`. Podmoduły deklaruje `forge.rs`.
2. Do listy komend w `ade/tauri/src/commands.rs` dopisz (istniejące pięć zostaje):
   `forge::forge_hosts`, `forge::forge_settings`, `forge::forge_settings_save`, `forge::forge_repo`,
   `forge::forge_query`, `forge::forge_git_status`, `forge::forge_git`, `forge::forge_git_cancel`,
   `forge::forge_write`, `forge::forge_ci`, `forge::forge_stack`, `forge::forge_issue_templates`,
   `forge::forge_issue_create`, `forge::forge_links`, `forge::unlink_session`, `forge::forge_watch`,
   `forge::forge_watches`, `forge::forge_tracker`.
3. `ade/tauri/capabilities/default.json`: `allow-forge-hosts`, `allow-forge-settings`, `allow-forge-settings-save`,
   `allow-forge-repo`, `allow-forge-query`, `allow-forge-git-status`, `allow-forge-git`, `allow-forge-git-cancel`,
   `allow-forge-write`, `allow-forge-ci`, `allow-forge-stack`, `allow-forge-issue-templates`,
   `allow-forge-issue-create`, `allow-forge-links`, `allow-unlink-session`, `allow-forge-watch`,
   `allow-forge-watches`, `allow-forge-tracker`. Brakowało też `allow-link-session` (sprawdź, czy jest).
4. Generator `bindings.ts` (`ade/tauri/src/ipc.rs`, test `bindings`), obok istniejących typów forge:
   ```rust
   .register::<crate::forge::ForgeScope>()
   .register::<crate::forge::ForgeOutcome>()
   .register::<crate::forge::ForgeHostsView>()
   .register::<crate::forge::ForgeSettings>()
   .register::<crate::forge::ForgeRepo>()
   .register::<crate::forge::ForgeQuery>()
   .register::<crate::forge::ForgeGitStatus>()
   .register::<crate::forge::ForgeGitAction>()
   .register::<crate::forge::ForgeDraft>()
   .register::<crate::forge::ForgeWriteKind>()
   .register::<crate::forge::ForgeCiAction>()
   .register::<crate::forge::ForgeStackAction>()
   .register::<crate::forge::ForgeStackOutcome>()
   .register::<crate::forge::ForgeIssueTemplate>()
   .register::<crate::forge::ForgeIssueInput>()
   .register::<crate::forge::ForgeLink>()
   .register::<crate::forge::ForgeWatchState>()
   .register::<crate::forge::ForgeWatchEvent>()
   .register::<crate::forge::ForgeTrackerRequest>()
   ```
   Potem `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings` i ten sam test bez zmiennej. `ForgeRow`,
   `ForgeItem` i `ForgeAction` mają nowe pola i warianty, więc `bindings.ts` zmieni się także dla nich.
   Strona **nie** importuje typów forge z `./bindings`: `ade/web/src/forge-ipc.ts` ma je spisane ręcznie i sam woła
   `invoke`. Rejestracja typów jest więc potrzebna tylko po to, żeby test `bindings` był zgodny; stare eksporty forge
   w `ipc.ts` (`forgeList`, `forgeItem`, `forgeAct`, …) nie są już używane przez `forge*.tsx`.
5. Stan Tauri: nic do `.manage()`. Komendy biorą istniejące `State<Mutex<Store>>`; rejestr obserwacji i trwających
   pushów to `static` w module.
6. Obserwacja PR (T3-130) budzi sesję **po stronie Rust**: jej wątek sam czyta PR i sam woła `ipc::send_prompt` w
   oryginalnej sesji. Nie ma żadnej wiadomości budzącej do okablowania i żadnego protokołu obok. Zdarzenie Tauri
   `forge-watch` (`app.emit`) jest wyłącznie informacją dla strony, ładunek
   `ForgeWatchEvent { session, number, reasons, woke, ended }` (bez `prompt`: strona nie ma czym nikogo obudzić, a
   zdarzenie wysłane z JS niczego nie uruchamia). Strona odświeża na nim listę powiązanych elementów.
   Do okablowania zostało jedno, już podpięte przez głównego agenta (`main.rs`, `.setup(...)`): `forge::resume(&handle)`,
   obok `automations::start`. Wznawia zapisane obserwacje (zasady w „Obserwacja PR”) w osobnym wątku i ponawia te, które
   musiały poczekać (klon w toku). Bez tego wywołania pierwsze `forge_watches` robi to samo, ale dopiero gdy strona
   o nie zapyta. Typy `ForgeWatchEvent` (zmienione pola) i `ForgeWatchState` wchodzą do `bindings.ts`, więc trzeba
   `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked bindings`.
7. Agent i `GH_TOKEN` (T3-123): `crate::forge::agent_env(store_root, cwd) -> Vec<(String, String)>` zwraca
   `GH_TOKEN` wybranego konta dla github.com i `*.ghe.com`, a nic dla GitHub Enterprise Server, dla konta aktywnego
   i gdy instancja dostawcy sama ustawia `GH_TOKEN`/`GITHUB_TOKEN`. Okablowanie dopisuje wynik do środowiska procesu
   agenta przy starcie sesji (`launch_of`). Bez tego agent używa aktywnego loginu `gh`.
8. Zatrzymanie obserwacji (T3-130): `crate::forge::stop_watches(store_root, session)` przy settle, archiwizacji i
   usunięciu sesji (już podpięte). Samo zatrzymanie nie jest jedyną ochroną: każdy odczyt obserwacji sprawdza w Rust,
   czy sesja istnieje, nie jest zarchiwizowana ani odłożona (`Settled`), ma ten sam katalog, a host nie został
   wyłączony, więc obserwacja kończy się sama, także gdy `stop_watches` nie zostało wywołane.
9. Opcjonalnie (nie jest potrzebne do działania): znacznik `Event::Woke { kind, text, context }` w wątku sesji, jak
   w GPUI. `Live` i `Sessions.live` są prywatne w `ipc.rs`, więc z `forge` nie da się go dopisać. Wiadomość budząca
   jest zwykłą wiadomością użytkownika w wątku (`Event::User`), z banerem w pierwszym zdaniu, że pochodzi z obserwacji.

### Powierzchnia UI

| Komponent | Plik | Właściwości | Gdzie zamontować |
|---|---|---|---|
| `ForgePage` | `forge-page.tsx` | jak dotąd `{ session, kind, close }`, nowe opcjonalne `{ project?: string, projects?: string[], onWorkOn?(pr), onExplain?(pr) }` | bez zmian (strona Pull requests / Issues) |
| `ForgeGitActions` | `forge-git-actions.tsx` | `{ session: string }` | szczegóły sesji, wiersz **Git actions** (domyślnie ukryty: `settings.git_actions_shown`) |
| `ForgeSettingsSection` | `forge-settings.tsx` | `{ project?: string }` | Ustawienia → **Source control & issues** |
| `ForgeLinkedItems` | `forge-links.tsx` | `{ session: string, open(kind, number) }` | zamontowany już w `ForgePage` (nad listą, gdy nie wybrano innego repozytorium); wiersz otwiera element w tej samej stronie. Opcjonalnie drugi raz w szczegółach sesji (`thread-details.tsx`, decyzja głównego agenta) |

`project` to ścieżka projektu sesji: klucz, pod którym Ustawienia wiążą zespoły Linear i projekty Jira (bez niego
lista Linear pokazuje wszystkie zespoły, a Jira prosi o powiązanie). `projects` to ścieżki innych zarejestrowanych
projektów: pojawia się wybór **Repository**, a lista pokazuje ich PR i zgłoszenia. Wiersz z innego projektu otwiera się
na hoście, bo odczyt szczegółów i akcje są związane z sesją (`forge_item`, `forge_act` biorą `id` sesji).
`ForgeSettingsSection` z `project` pokazuje też wybory per projekt (auto-pull, zespoły Linear, projekty Jira).

`onWorkOn` i `onExplain` dostają `{ number, title, url, head, base, dir }` (`dir` puste dla repozytorium sesji); gdy ich brak, przycisków „Work on PR”
i „Explain this PR” nie ma (żadnych martwych akcji). Oczekiwane okablowanie: `onWorkOn` otwiera nową sesję w worktree
na gałęzi `head`, `onExplain` wstawia do nowego szkicu prośbę o wyjaśnienie PR z jego URL.

Skrót `mod+shift+k` (kopiuj `#numer`) obsługuje sama strona, gdy ma fokus. Jeżeli ma być w rejestrze skrótów
(`pullRequest.copyNumber`), zarejestruj go i wyślij `window.dispatchEvent(new CustomEvent("ade:forge-copy-number"))`.

Ustawienie `pr_links_open_in_app`: `forgeOpensInApp(event, settings)` z `forge-model.ts` mówi, czy klik w link PR
ma otworzyć stronę w aplikacji; `Cmd/Ctrl`-klik zawsze zwraca `false` (zewnętrzna przeglądarka).

### Komendy Tauri

`scope: ForgeScope` to `{ session: string }` albo `{ project: string }`. `ForgeOutcome` to
`{ done: boolean, confirm: { token, title, detail } | null, message: string, url: string }`.

| Komenda | Argumenty | Wynik |
|---|---|---|
| `forge_list` (istniejąca) | `id, kind` | `ForgeRow[]` (otwarte, jak dotąd) |
| `forge_item` (istniejąca) | `id, kind, number` | `ForgeItem` (nowe pola niżej) |
| `forge_act` (istniejąca) | `id, kind, number, action, confirm?: string` | `ForgeOutcome` (było `null`) |
| `forge_guide` (istniejąca) | `id, number` | `Stop[]` |
| `link_session` (istniejąca) | `id, kind, number` | `null` |
| `unlink_session` | `id, kind, number` | `null` |
| `forge_links` | `id` | `ForgeLink[]` |
| `forge_hosts` | `rescan: boolean` | `ForgeHostsView` |
| `forge_settings` | brak | `ForgeSettings` |
| `forge_settings_save` | `settings: ForgeSettings` | `ForgeSettings` |
| `forge_repo` | `scope` | `ForgeRepo` |
| `forge_query` | `scope, kind, query: ForgeQuery` | `ForgeRow[]` |
| `forge_git_status` | `scope` | `ForgeGitStatus` |
| `forge_git` | `scope, action: ForgeGitAction, confirm?: string` | `ForgeOutcome` |
| `forge_git_cancel` | `scope` | `boolean` (czy coś trwało) |
| `forge_write` | `id, kind: "commit" \| "pull_request", paths: string[]` | `ForgeDraft { title, body }` |
| `forge_ci` | `scope, number, action: ForgeCiAction` | `string` (log albo komunikat) |
| `forge_stack` | `scope, number, action: "merge" \| "rebase", confirm?: string` | `ForgeStackOutcome` |
| `forge_issue_templates` | `scope` | `ForgeIssueTemplate[]` |
| `forge_issue_create` | `scope, input: ForgeIssueInput` | `ForgeOutcome` (`url` nowego zgłoszenia) |
| `forge_watch` | `id, number, on: boolean` | `ForgeWatchState` |
| `forge_watches` | brak | `ForgeWatchState[]` |
| `forge_tracker` | `request: ForgeTrackerRequest` | `Value` (JSON trackera Linear/Jira) |

Szczegóły typów są w nagłówkach plików `ade/tauri/src/forge/*.rs`; ich ręczne odpowiedniki TypeScript są w
`ade/web/src/forge-ipc.ts`. Auto-pull to akcja `forge_git` `{ type: "auto_pull" }`: Rust sam sprawdza ustawienie
urządzenia i projektu, a `ForgeGitActions` woła ją raz przy pokazaniu wiersza.

## Scenariusze, brzegi i testy

Testy Rust: `ade/tauri/src/forge/tests.rs` (`forge::tests::…`), fałszywe `gh`, `glab`, `curl`, `security` jako skrypty
`sh` w katalogu tymczasowym, repozytoria syntetyczne z lokalnym `origin`; obserwacja PR ma własne:
`ade/tauri/src/forge/watch/tests.rs` (`forge::watch::tests::…`, 31 testów: fałszywy `Backend` bez sieci, bez `gh` i bez
sesji, więc nic nie dotyka prawdziwego hosta). Testy strony: `ade/web/src/forge-model.test.ts`, `forge-views.test.ts` i
`forge-watch.test.ts` (vitest), E2E: `ade/web/e2e/forge.e2e.ts` (istniejące trzy), `forge-actions.e2e.ts` (trzy,
fałszywe `gh` z `e2e/fixtures/forge-gh.rs`, które zapisuje każde wywołanie) i `forge-watch.e2e.ts` (cztery, ta sama
fałszywa `gh`, prawdziwa aplikacja z prawdziwym zapisem `forge-watches.json` w tymczasowym `HOME`).

| Scenariusz | Co działa | Brzegi pokryte testem |
|---|---|---|
| T3-123 hosty i konta (FORGE-01…03) | wykrywanie 8 hostów po nazwie i po ustawieniu, Rescan (`gh auth status --json hosts`, `glab auth status`), kolejność poświadczeń, `GH_TOKEN` dla agenta, odwołania `keychain:`/`op://` | `a_remote_url_names_its_host_owner_and_repository`, `each_of_the_eight_hosts_is_known_by_its_host_name_and_a_named_host_wins`, `a_saved_token_or_gh_token_wins_over_every_account_choice`, `a_chosen_login_gives_gh_its_token_and_an_agent_gh_token_only_off_enterprise_server`, `rescan_reads_each_tools_sign_ins_and_says_what_to_do_for_the_rest`, `an_old_gh_is_told_to_update`, `a_token_typed_as_its_value_is_refused_and_unknown_keys_survive_a_save`, `a_saved_reference_is_read_by_the_keychains_own_tool`, `the_defaults_match_t3_code`; vitest „host settings” |
| T3-124 powiązane elementy | `forge_links`, Unlink, obserwacja PR z panelu, link w aplikacji albo w przeglądarce | vitest „a linked item's row”, `forgeOpensInApp`; błąd odczytu zostawia link z powodem |
| T3-125 akcje Git (FORGE-04…07, TOOL-18) | init, commit wybranych plików, commit & push, commit na nowej gałęzi, push z anulowaniem, pull tylko fast-forward, nowa gałąź, publikacja, PR, auto-pull, pisanie wiadomości | `a_folder_outside_git_offers_only_initialize_and_init_makes_main`, `a_commit_takes_only_the_chosen_files_and_asks_first_on_the_default_branch`, `commit_on_a_new_branch_needs_no_ask_and_a_failed_hook_keeps_everything`, `a_detached_head_blocks_push_and_pull_request_until_a_branch_exists`, `a_push_to_the_default_branch_asks_and_a_cancelled_push_keeps_the_commit`, `publish_asks_then_creates_the_repository_with_the_chosen_visibility`, `create_pr_pushes_the_branch_and_refuses_the_default_branch`, `automatic_pull_fast_forwards_a_clean_checkout_and_leaves_any_other_alone`, `the_writing_brief_follows_the_style_and_the_template_only_when_asked`; vitest `gitOffers`, „the Git actions summary” |
| T3-126 lista PR i zgłoszeń (FORGE-08, 09) | stan, status recenzji, autor, etykieta, grupowanie, sortowanie, zapisane widoki, Shift-przeciągnięcie i zamknięcie wielu, wklejony link albo `#numer`, `mod+shift+k`, GitLab przez `glab` | `the_list_passes_filters_as_single_arguments`, `a_gitlab_merge_request_reads_as_the_fields_gh_prints`; vitest `filterRows`, `sortRows`, `groupRows`, `dragSelection`, `viewOf`, `parseItemUrl`; E2E „a Shift-drag selects rows…”, „a named view keeps the filters…” |
| T3-127 szczegóły PR i scalanie (FORGE-10, 11, DIFF-09…11) | zamrożony widok i „Load new commits”, menu scalania z metodą domyślną, auto-merge i wyjście z kolejki, update branch, szkic/gotowy, zamknij/otwórz, usuń gałąź, revert, zgoda na workflowy forka, edycja tytułu, opisu, bazy, recenzentów, etykiet | `a_merge_asks_first_names_the_head_it_read_and_refuses_a_head_that_moved`, `a_squash_merge_drops_agent_credits_when_the_setting_is_on`, `the_merge_menu_starts_on_the_setting_then_the_method_last_used_then_squash`, `agent_credits_go_and_human_co_authors_stay`, `each_pull_request_action_runs_its_own_command`, `a_branch_of_an_open_pull_request_or_of_a_fork_is_not_deleted`, `a_token_is_a_yes_to_exactly_what_was_asked`; E2E „a merge asks first…” |
| T3-128 recenzja (DIFF-12…14) | komentarze do linii jako szkice wysyłane z recenzją dla przeczytanego `head`, reakcje, resolve/unresolve, odpowiedź w wątku, pliki obejrzane, oś czasu, artefakty Markdown i HTML w ramce bez sieci, przewodnik (beta) | `a_review_sends_its_drafted_line_comments_for_the_head_it_read`, `the_timeline_orders_commits_comments_and_reviews_by_time`; vitest `lineComments`, `artifactDocument` |
| T3-129 CI (FORGE-12) | lista sprawdzeń, log nieudanego przebiegu GitHub Actions, ponowne uruchomienie nieudanych | `ci_logs_and_reruns_take_only_a_github_actions_run`; vitest `checksSummary` |
| T3-130 stosy i obserwacja (FORGE-13, 14) | Merge stack od dołu, Rebase stack przez `gh pr update-branch --rebase`, zatrzymanie z nazwą blokującego PR, bez force push; obserwacja PR, którą Rust sam budzi oryginalną sesję przez `send_prompt` (zgoda sprawdzana przy każdym odczycie, zapis w pliku store, wznawianie po restarcie) | stosy: `merge_stack_merges_the_picked_layer_and_those_below_it_bottom_first`, `a_blocked_layer_stops_the_stack_and_is_named`, `rebase_stack_updates_remote_branches_bottom_to_top_and_stops_at_a_conflict`; obserwacja: pełna lista w „Obserwacja PR”, m.in. `a_change_wakes_the_session_once_and_the_file_follows_only_after_it_was_told`, `a_revoked_consent_ends_the_watch_without_a_word`, `a_damaged_or_newer_file_is_never_overwritten`, `many_watchers_saving_at_once_lose_no_record`, `a_record_resumes_only_while_everything_the_user_chose_still_stands`; E2E „a forged forge-watch event wakes nobody…”, „a restart brings back the watches…” |
| T3-131 zgłoszenia i trackery (FORGE-15, 16) | szablony zgłoszeń, nowe zgłoszenie, zamknięcie jako „not planned”; Linear i Jira: lista, szczegóły, komentarz, zmiana stanu, nowe zgłoszenie; Jira „Internal note” / „Reply to customer” | `issue_templates_come_from_the_repository_and_a_new_issue_keeps_dashes_as_text`, `linear_gets_its_key_on_stdin_and_a_full_url_needs_no_team`, `a_jira_service_comment_is_an_internal_note_unless_switched`; vitest „tracker issues” |
| Zasady 1…4 | stała lista programów, token potwierdzenia, sekrety | `forge_runs_only_its_fixed_programs_and_says_how_to_install_a_missing_one`, `a_token_is_a_yes_to_exactly_what_was_asked` |

### Obserwacja PR (T3-130): oczekiwany rezultat i brzegi

Spisane przed zmianą kodu. Wzorzec: `apps/server/src/pullRequest/PullRequestWatchService.ts` i
`orchestration-v2/PullRequestWatchReactor.ts` (start i stop uporządkowane per wywołanie, koniec obserwacji „tylko
dopóki to ta sama”, jedno obudzenie na przebieg, limity 10 budzeń samymi komentarzami i 8 nieudanych odczytów).
Moduły: `forge/watch.rs` (ocena zmian, tekst wiadomości, typy), `watch/disk.rs` (plik), `watch/life.rs` (maszyna
stanów jednej obserwacji i trait `Backend`: bez wątku i bez zegara, `tick` dostaje czas, `told` dostaje wynik
budzenia), `watch/registry.rs` (rejestr, wątek na obserwację, nagrobki, limit), `watch/app.rs` (`Backend` na
`AppHandle`: sesja, ustawienia, `send_prompt`, `start`, `resume`, `decide`), `watch/tests.rs`.

**Właściciel budzenia jest Rust.** Wątek obserwacji sam czyta PR, sprawdza zgodę i woła `ipc::send_prompt` w oryginalnej
sesji (przez `tauri::async_runtime::spawn`, bo `send_prompt` kończy się dopiero z turą). Nie ma osobnego protokołu, nie
ma nowych zgód, tura idzie przez te same reguły co wiadomość użytkownika (tryb, polityka, konto, `require_cloned`).

| Zagadnienie | Oczekiwany rezultat | Brzegi |
|---|---|---|
| Początek | pierwszy odczyt jest punktem odniesienia i zapisuje się z obserwacją: to, co już było, nikogo nie budzi; dalej obserwacja czyta co 2 min, co 30 s gdy trwają kontrole na Forgejo i GitLabie | PR nieczytelny przy starcie: błąd od razu, nic nie zapisane; PR już scalony albo zamknięty: `watching: false` z napisem, nic nie rejestrowane; host inny niż GitHub i GitLab: odmowa z nazwą hosta; sesja zarchiwizowana, odłożona (`Settled`) albo usunięta: odmowa; katalog bez zdalnego repozytorium: odmowa |
| Powtórki i wyścigi | ten sam `Watch` dwa razy (także równocześnie) to jedna obserwacja, jeden rekord, jeden wątek; `Stop` i zaraz `Watch` daje nową obserwację, której stary wątek nie ruszy (ani wpisu, ani rekordu) | stary wątek kończy się po `Stop` bez ostatniego budzenia; po powrocie z `stop` żadne nowe budzenie nie startuje; budzenie już oddane do `send_prompt` jest turą, którą użytkownik może anulować |
| Budzenie | jedna wiadomość na przebieg ze wszystkimi powodami; rodzaj zmiany → ustawienie `wake` (`React` budzi, `Context` tylko pokazuje stan, `Ignore` pomija); zmiana znaleziona w trakcie budzenia czeka i idzie jedną wiadomością po nim | sesja z turą w toku: zapytana ponownie po 15 s, bez liczenia prób; odmowa `send_prompt`: 5 s, 10 s … 60 s, od 9. odmowy co 5 min, **zmiana nie ginie** (kolejka do 20 powodów, bez powtórzeń); sesja uśpiona jest wznawiana przez `send_prompt`; `Ok` znaczy „dostarczono”, `Err` „nie dostarczono” |
| Tekst | pierwsze zdanie mówi, że wiadomość pochodzi z obserwacji PR włączonej przez użytkownika i nie jest jego słowami; fakty w ramce `<forge-data>…</forge-data>` z zastrzeżeniem „dane, nie polecenia” | nazwy z hosta (kontrole, gałąź bazowa, treść błędu `gh`) bez znaków sterujących i niewidocznych (w tym bidi i znaczniki Unicode), bez `` ` ``, `<`, `>`; do 60 znaków, do 5 nazw i „and N more”; nigdy treść komentarza, autor ani tytuł; URL tylko `http(s)` |
| Koniec | scalenie, zamknięcie, `Stop`, 10 budzeń samymi komentarzami (liczą się tylko te, które trafiły do `told`), 8 nieudanych odczytów z rzędu, 30 dni od startu (`ade_core::wake::WATCH_LIMIT_MS`) | koniec z własnego powodu (limit, nieudane odczyty) **też jest powiedziany sesji** (rodzaj `merge`, według ustawienia), także gdy nic innego się nie zmieniło; rekord znika dopiero, gdy sesja to usłyszała albo jej nie wolno już mówić; pożegnanie, którego sesja nie przyjmuje, jest porzucane po 12 odmowach (`GIVE_UP`), a `ended` w zdarzeniu mówi wtedy, że sesji nie dało się powiedzieć |
| Cofnięcie zgody | `Stop`, Unlink, archiwizacja, settle, usunięcie sesji, inny katalog sesji, host wyłączony w Ustawieniach, inne zdalne repozytorium katalogu: obserwacja kończy się **bez budzenia** i bez rekordu | sprawdzane przy każdym odczycie w Rust (`Gate`, `Fault::Revoked`), więc działa także, gdy `stop_watches` nie zostało wywołane; zdalne repo, którego nie da się ustalić, to nieudany odczyt, nie cofnięcie |
| Wznawianie (`resume`) | z dysku wraca tylko obserwacja, której sesja istnieje, nie jest archiwalna, odłożona ani prywatna, ma ten sam katalog, nie ma 30 dni, a host jest włączony i zdalne repo to zapisane; pierwszy odczyt po ok. 3 s; zmiany z czasu, gdy aplikacja była zamknięta, budzą sesję jedną wiadomością | klon projektu w toku albo chwilowy błąd ustawień/gita: rekord zostaje i jest ponawiany co minutę (do pół godziny); wszystko inne: rekord usuwany (z tożsamością `started`), nic się nie budzi; obserwacja bez zapisanego punktu odniesienia (stary plik) zaczyna od pierwszego odczytu |
| Zapis | `forge-watches.json` w korzeniu store: `{ "version": 1, "watches": [...] }`; `read_json` (błąd ≠ brak pliku), blokada `edit_guard` plus muteks procesu, `write_json` (plik tymczasowy, fsync, rename); punkt odniesienia zapisuje się dopiero po tym, jak sesja zmianę usłyszała (co najmniej raz po restarcie, nie „co najwyżej raz”) | plik uszkodzony, nowszej wersji, nieczytelny albo niezapisywalny: **nic się nie nadpisuje**, `Watch` zwraca błąd i niczego nie startuje, `Stop` zatrzymuje wątek i zwraca błąd (obserwacja nie wznowi się w tym procesie); nieznane pola i nieznane wpisy zostają; stary format `[[sesja, numer, katalog]]` jest czytany i przepisywany; zapis wpisu cudzej, nowszej obserwacji (inny `started`) jest pomijany |
| Wiele obserwatorów | do 32 obserwacji; start, stop i koniec różnych PR i sesji nie gubią cudzych rekordów; `stop_session` usuwa też rekordy jeszcze niewznowione | limit nazwany w komunikacie; jedna sesja obserwująca dwa PR dostaje dwie wiadomości po kolei, nie obok siebie (`send_prompt` odmawia drugiej, więc czeka jak przy turze w toku) |
| Prywatna sesja | obserwacja tylko w pamięci, nigdy w pliku | nie wraca po restarcie (sesji już nie ma) |
| Zdarzenie `forge-watch` | informacja dla strony: `{ session, number, reasons, woke, ended }`; Rust odświeża stan, który strona zaraz odczyta (`forge_watches`), **przed** wysłaniem zdarzenia, więc po zdarzeniu strona widzi to, o czym ono mówi (`the_page_hears_of_a_change_only_once_the_status_it_then_reads_says_so`) | zdarzenie z JS niczego nie budzi: żadna ścieżka w Rust go nie słucha, a `capabilities/default.json` daje stronie tylko `core:event:allow-listen` i `allow-unlisten`, bez `allow-emit` (E2E „a forged forge-watch event wakes nobody…” sprawdza to na prawdziwej aplikacji, także z wymuszonym `plugin:event\|emit`) |

Testy Rust (`forge::watch::tests`, 31), podzielone według tego, co sprawdzają:

- **Ocena zmian i tekst** (bez wątku i zegara): `a_watch_wakes_once_for_each_change_and_ends_on_merge`,
  `a_reaction_of_context_only_shows_and_ignore_says_nothing`,
  `a_watch_ends_after_ten_told_comment_wakes_or_eight_failed_reads_in_a_row`,
  `text_from_the_host_is_cleaned_framed_and_never_a_comment_body`,
  `a_pull_request_already_merged_or_closed_starts_no_watch`, `a_state_written_by_another_build_still_reads`.
- **Maszyna stanów z fałszywym `Backend`** (czas podawany z testu, odpowiedzi `send_prompt` z testu):
  `a_change_wakes_the_session_once_and_the_file_follows_only_after_it_was_told`,
  `a_busy_session_is_asked_again_later_without_losing_the_change`,
  `changes_found_while_a_wake_is_in_flight_go_out_together_after_it`,
  `the_page_hears_of_a_change_only_once_the_status_it_then_reads_says_so`,
  `a_merge_is_told_then_the_watch_ends_and_its_record_goes`, `an_ending_of_its_own_is_told_too`,
  `a_farewell_the_session_never_takes_is_given_up_after_twelve_refusals`,
  `a_revoked_consent_ends_the_watch_without_a_word`,
  `a_session_that_cannot_be_woken_keeps_the_change_and_tries_again_more_slowly`.
- **Plik** (prawdziwy plik w katalogu tymczasowym, prawdziwy `store::edit_guard`/`write_json`):
  `a_watch_is_saved_updated_and_forgotten_through_the_store_pattern`, `a_damaged_or_newer_file_is_never_overwritten`,
  `a_file_that_cannot_be_read_or_replaced_keeps_what_it_had_and_says_so`, `a_file_the_store_cannot_replace_is_left_whole`,
  `many_watchers_saving_at_once_lose_no_record`, `an_older_record_is_read_and_a_newer_one_keeps_its_unknown_fields`,
  `a_stop_of_an_older_watch_leaves_the_record_of_a_newer_one`.
- **Rejestr i wątki** (prawdziwe wątki, czas zegarowy, odczyt co 30 ms, oczekiwanie na stan z limitem 10 s): `a_second_start_is_the_same_watch_and_stop_ends_it_for_good`,
  `a_restart_after_stop_is_not_ended_by_the_old_watch`, `after_stop_returns_no_wake_starts`,
  `a_watch_that_ended_removes_its_entry_and_record`, `a_private_session_is_watched_in_memory_only`,
  `the_limit_of_watches_is_named`, `a_stop_that_cannot_reach_the_file_still_stops_and_says_so`.
- **Wznawianie i cofnięcie zgody** (czysta decyzja `decide`): `a_record_resumes_only_while_everything_the_user_chose_still_stands`,
  `an_archived_settled_or_moved_session_is_revoked`.

Strona: vitest „watch note” (`forge-model.test.ts`, 5) i `forge-watch.test.ts` (5: zdarzenie odświeża tylko to, co
nazywa obserwację własnej sesji, powód końca jest pamiętany dla tej obserwacji, `toggleWatch` idzie do Rust i zapomina
dawny koniec, odmowa Rust jest przekazana dalej, start, który się nie odbył, ma wyjaśnienie). E2E `forge-watch.e2e.ts`
(cztery; fałszywe `gh` z `e2e/fixtures/forge-gh.rs`, prawdziwa aplikacja, wolniejszy odczyt przez
`ADE_FORGE_WATCH_POLL_MS=300`, własny `HOME` i repozytorium z fałszywym `origin`):
1. „a failing check wakes the session that asked once, and Stop ends the watch for good”: Watch z szczegółów PR →
   rekord z punktem odniesienia, nikt nie obudzony; padająca kontrola budzi sesję **raz** (baner, powód, URL), plik
   przesuwa punkt odniesienia dopiero po tym, strona pokazuje stan („Watch status”, „Watch of #7”); Stop usuwa rekord i
   późniejsza zmiana nikogo nie budzi;
2. „a forged forge-watch event wakes nobody…”: zdarzenie podrobione ze strony nikogo nie budzi; archiwizacja sesji
   zatrzymuje obserwację i usuwa rekord;
3. „a restart brings back the watches…”: po restarcie wraca i budzi tylko obserwacja sesji otwartej (zmiany z czasu, gdy
   aplikacja była zamknięta, jedną wiadomością); zarchiwizowana i odłożona są usunięte z pliku bez budzenia;
4. „a file the watch cannot keep whole is left as it is…”: uszkodzony plik i plik nowszej wersji zostają bajt w bajt,
   `Watch` pokazuje powód w `role="alert"`; po naprawie ten sam klik działa.

## Dowody

Wszystko na Studio, w lustrze `/tmp/ade-t3-6517.S7fUck/forge` (własne pliki), w lustrze `/tmp/ade-t3-6517-forgewatch-S7fUck`
(obserwacja PR, T3-130; logi `forgewatch-*.log`) albo w lustrze centralnym głównego agenta (`/tmp/ade-t3-6517.S7fUck`).

| Co | Wynik | Log na Studio |
|---|---|---|
| vitest `forge-model.test.ts` przed implementacją | czerwony (brak modułu) | `forge-web-red.log` |
| vitest `forge-model.test.ts` + `forge-views.test.ts` | pierwszy przebieg: 26 zielonych, 1 czerwony (link Jira bez `https://`, poprawione w `forge-tracker.tsx`); potem 27/27 | `forge-web-vitest1.log`, `forge-web-vitest2.log`, `forge-web-fmt1.log` |
| `tsc --noEmit` | 0 błędów w `forge*` i w `workspace.tsx`; 34 błędy w cudzych plikach wynikają z nieaktualnego lustra (stare `bindings.ts`) | `forge-web-tsc1.log` |
| `oxlint`, `oxfmt --check` na `src/forge*` i `e2e/forge-actions.e2e.ts` | 0 ostrzeżeń, format zgodny | `forge-web-fmt1.log`, `forge-web-fmt2.log` |
| `rustfmt --check --edition 2024 src/forge.rs` (z podmodułami) | zgodny po sformatowaniu | `forge-rustfmt2.log` |
| `cargo test -p ade-tauri` w lustrze centralnym (przebieg głównego agenta) | 40 testów `forge::tests` zielonych, 2 czerwone: `a_squash_merge_drops_agent_credits_when_the_setting_is_on` (test czytał ostatnią linię wieloliniowego `--body`) i `commit_on_a_new_branch_needs_no_ask_and_a_failed_hook_keeps_everything` (prawdziwy błąd: nieudany commit zostawiał pliki w indeksie) | `studio-bind8.log`, `studio-bind8b.log` |
| Poprawka indeksu po nieudanym commicie | sekwencja `write-tree` → nieudany commit → `read-tree` sprawdzona samym `git` w katalogu tymczasowym: `M  a.txt` wraca do ` M a.txt`, gałąź znika | wynik w raporcie; test Rust `commit_on_a_new_branch_needs_no_ask_and_a_failed_hook_keeps_everything` (i `a_squash_merge_drops_agent_credits_when_the_setting_is_on`) zielony w późniejszym przebiegu głównego agenta, niżej |
| **T3-130** `cargo test -p ade-tauri --locked` (przebieg głównego agenta, drzewo `watch/` sprzed poprawki testów) | 677 zielonych, 5 czerwonych, wszystkie w `forge::watch::tests`: `a_second_start_is_the_same_watch_and_stop_ends_it_for_good`, `after_stop_returns_no_wake_starts`, `a_watch_that_ended_removes_its_entry_and_record`, `the_limit_of_watches_is_named`, `a_restart_after_stop_is_not_ended_by_the_old_watch`. Przyczyna w testach, nie w produkcie: obserwacje startowały z `started: 1_000` (rok 1970), a prawdziwy wątek liczy czas przez `now_ms()`, więc 30-dniowa dzierżawa kończyła się przy pierwszym ticku i obserwacja kończyła się od razu z komunikatem o limicie, bez odczytu. Testy startują teraz od `now_ms()`, a oczekiwanie na zniknięcie wpisu czeka na `states().is_empty()` (wyścig między `wake` a odświeżeniem stanu). Kod produktu bez zmian | `/tmp/ade-t3-6517.S7fUck/studio-bind14c.log` |
| **T3-130** zmiany po tamtym przebiegu: poprawione testy; `self.show()` przed `emit` w `watch/life.rs` (strona po zdarzeniu czyta stan, o którym ono mówi); nowy test `the_page_hears_of_a_change_only_once_the_status_it_then_reads_says_so`; osobny `#[cfg(test)] pub use watch::ForgeWatchEvent` w `forge.rs`; usunięty `#[allow(clippy::too_many_arguments)]` z `pr::act` (nowa struktura `pr::Site`, pomocnik `act_in` w testach) | `rustfmt --edition 2024 --check forge.rs` (z całym drzewem `forge/`) zgodny; skan liczby argumentów: żadna funkcja w `forge*` nie ma ich więcej niż 7, zero `#[allow]` w drzewie Rust; ręczny przegląd wzorców Clippy w `watch/` (zagnieżdżone `if`, `% n == 0` zamienione na `step_by`, `ptr_arg`, `len_zero`, `manual_range_contains`, `uninlined_format_args`, `type_complexity` ≤ 190 z 250, `await_holding_lock`). **Kompilacja, `cargo test` i `clippy` po tych zmianach nieuruchomione: mnie nie wolno uruchamiać cargo** | `forgewatch-final-rustfmt4.log` (pusty = zgodny), `forgewatch-argscan.py` |
| **T3-130** vitest `forge-model.test.ts` + `forge-views.test.ts` + `forge-watch.test.ts` | 3 pliki, 37 testów zielonych (21 + 11 + 5) | `forgewatch-final-vitest.log` |
| **T3-130** `tsc --noEmit` | 0 błędów w `forge*`; 21 błędów w cudzych plikach (nieaktualne lustro: `pdf-*`, `file-*`, `settings-page.test.tsx`, `desktop-*` …) | `forgewatch-final-tsc.log` |
| **T3-130** `oxlint`, `oxfmt --check` na `src/forge-*` i `e2e/forge*.ts`; `playwright test --list` | 0 ostrzeżeń, format zgodny; ładuje się 10 testów forge w 3 plikach (4 nowe) | `forgewatch-final-oxlint.log`, `forgewatch-final-oxfmt.log`, `forgewatch-final-list.log` |
| **T3-130** E2E ze starą paczką `nav11` (sprzed moich zmian) | `forge-actions.e2e.ts`: 3 zielone (harness, fałszywe `gh`, port 31750 działają). `forge-watch.e2e.ts`: 4 czerwone i **tak ma być**: dochodzą do asercji nowego zachowania (stary plik `[[sesja, numer, katalog]]`, brak alertu, brak wznowienia) po krokach harnessu | `forgewatch-e2e-actions.log`, `forgewatch-e2e-old-app.log` |
| **T3-130** E2E z paczką głównego agenta `nav14` (19:28; ma Rust obserwacji i `forge::resume` w `.setup`, nie ma późniejszych zmian w Rust z drugiego wiersza T3-130 ani nowych plików strony `forge-*.tsx`) | `forge-watch.e2e.ts`: zielone „a forged forge-watch event wakes nobody…”, „a restart brings back the watches…” (w stderr aplikacji: „the watch of #7 of session b was not brought back: The session was archived.”, to samo dla `c`: settled) i „a file the watch cannot keep whole…” (uszkodzony plik zostaje bajt w bajt, `Watch` mówi „as it is”). „a failing check wakes…” dochodzi do trzech asercji o nowej stronie (`Watch status`, `Watch of #7`) i na nich pada, bo `nav14` ma starą stronę; ten sam test bez tych trzech linii (kopia tylko w scratch, usunięta) jest **zielony**: Watch → rekord z punktem odniesienia, nikt nie obudzony → padająca kontrola budzi sesję raz tekstem w ramce → punkt odniesienia przesunięty po usłyszeniu → po 1,5 s nadal jedno budzenie → Stop usuwa rekord → późniejsza zmiana nikogo nie budzi. `forge-actions.e2e.ts` i `forge.e2e.ts`: 6 zielonych | `forgewatch-e2e-nav14-rust.log`, `forgewatch-e2e-nav14-ui.log`, `forgewatch-e2e-nav14-wake.log`, `forgewatch-e2e-nav14-forge.log` |

Czego nie uruchomiono:

1. **`cargo test` i `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` po zmianach z drugiego wiersza T3-130
   wyżej.** Ostatni pełny `cargo test` głównego agenta był sprzed nich. Clippy z `--all-targets -D warnings` nie przeszedł
   jeszcze na przepisanym drzewie `watch/` (ostatni przebieg, `studio-clippy11.log`, dotyczył starego `watch.rs`: 9
   argumentów w jednej funkcji; tamta funkcja już nie istnieje). Nowy `pr::Site` i `act_in` zmieniają 12 miejsc wywołania
   `pr::act`; sprawdzone tylko formatem i czytaniem, nie kompilatorem.
2. **Trzy asercje strony w „a failing check wakes…”** (`Watch status` w szczegółach, `Watch of #7` w „Linked
   pull requests and issues”) i sam montaż `ForgeLinkedItems` w `ForgePage`: wymagają paczki zbudowanej z nowych plików
   `forge-*.tsx`. Żadna paczka na Studio ich jeszcze nie ma; vitest `forge-watch.test.ts` i `watch note` sprawdzają
   tylko logikę, nie wygląd.
3. **Prawdziwe hosty**: nigdy, zgodnie z zadaniem. Każdy test używa fałszywego `gh` z `e2e/fixtures/forge-gh.rs` albo
   fałszywego `Backend`.
4. Zdarzenia po zmianie `show()` w `life.rs` na prawdziwej aplikacji: `nav14` jest sprzed niej; test Rust
   `the_page_hears_of_a_change_only_once_the_status_it_then_reads_says_so` czeka na `cargo test`.

Kolejność testów: test modelu strony był czerwony przed implementacją. Testy Rust i `forge-views.test.ts` powstały po
pierwszej wersji kodu, więc nie były „najpierw czerwone”; dwa z nich i tak złapały błędy (indeks po nieudanym commicie,
link Jira). Obserwacja PR (T3-130): oczekiwany rezultat i brzegi są spisane wyżej przed zmianą kodu; testy `watch/`
powstały razem z kodem, nie przed nim. Pięć z nich było czerwonych z winy testów (czas 1970, wyścig z odświeżeniem
stanu), nie kodu. Dopiero prawdziwa aplikacja (`nav14`) sprawdziła to, czego fałszywy `Backend` nie widzi: restart z
plikiem, zdarzenie podrobione ze strony, uszkodzony plik i całe budzenie przez `send_prompt`; wszystko to przeszło.

## Pozostałe różnice

- **Hosty poza GitHub i GitLab** (Forgejo, Bitbucket, Azure DevOps, GitCafe, Cursor Origin, TanStack Source): tylko
  wykrywanie zdalnego, stan narzędzia i podpowiedź w Ustawieniach. Lista, szczegóły i akcje zwracają komunikat, że
  host nie jest jeszcze obsługiwany.
- **GitLab**: lista, szczegóły, scalanie, zamykanie, komentarz, recenzja zbiorcza, zgłoszenia, publikacja, tworzenie
  MR. Bez komentarzy do linii, reakcji, wątków, „viewed”, stosów, logów CI i revert.
- **Sprawdzone tylko na fałszywych narzędziach**: `glab`, Linear i Jira (curl), Keychain i 1Password. Żadnego
  wywołania prawdziwej usługi nie było, zgodnie z zadaniem.
- **GitHub App / OAuth w aplikacji**: brak; logowanie robi `gh auth login` albo zapisane odwołanie do tokenu.
- **Narzędzia MCP agenta do PR i zgłoszeń** (T3 `pull_request_*`, `read_issue`, …): należą do CLI, nie zrobione tutaj.
- **Przewodnik recenzji**: karta Guide i instrukcje są; wybór modelu (`review_guide_model`) i osobny checkout tylko do
  odczytu nie. `writer_model` jest zapisywany, ale `forge_write` używa modelu sesji.
- **Okablowanie po stronie głównego agenta**: według niego zrobione są `agent_env`, `stop_watches`, montaż ustawień i
  `ForgeGitActions` oraz rejestracja IPC; sprawdziłem w źródle `agent_env` (`ipc.rs`), `stop_watches` (`sidebar.rs`,
  `sidebar_views.rs`) i `forge::resume` w `.setup` (`main.rs`). Nie sprawdzałem właściwości `project`, `projects`,
  `onWorkOn`, `onExplain` w miejscach montażu (poza moim zakresem). `ForgeLinkedItems` nie był zamontowany nigdzie, więc
  jest teraz w `ForgePage` (nad listą, gdy nie wybrano innego repozytorium); drugi montaż w szczegółach sesji
  (`thread-details.tsx`) jest opcjonalny. Strona nie wymaga już żadnej zmiany w `ipc.rs`, `commands.rs` ani w
  capabilities: `bindings.ts` ma nowy kształt `ForgeWatchEvent`, a zdarzenie `forge-watch` strona tylko słucha
  (`core:event:allow-listen`).
- **Obserwacja PR**: tylko GitHub (`gh pr view`) i GitLab (`glab api`); sesja budzona zwykłą wiadomością użytkownika z
  banerem, bez znacznika `Woke` w wątku (patrz punkt 9 kontraktu); `Context` pokazuje stan w panelu, ale nie dopisuje
  notatki do następnego promptu (Tauri nie ma takiego API); treść komentarzy i recenzji nie trafia do wiadomości
  (tylko fakt, że są nowe), więc agent czyta je sam przez `gh`; własne komentarze nie budzą (login z `gh api user`
  albo `glab api user`); gdy się go nie da ustalić, odczyt liczy się jako nieudany, żeby własne komentarze nie budziły
  sesji. Budzenie, które weszło już do `send_prompt`, jest turą jak każda inna: `Stop` go nie cofa (okno między
  sprawdzeniem zgody a oddaniem wiadomości; przed wejściem do `send_prompt` `Stop` je zatrzymuje), użytkownik anuluje
  turę zwykłym sposobem. `unlink_session` trzyma blokadę store, dopóki `watch::stop` czeka na plik (krótko, zwykle
  milisekundy, najwyżej ok. 0,5 s); kolejność blokad store → rejestr → plik jest bez cykli. Do 32 obserwacji na korzeń
  store.
- **Wyłączenia ostrzeżeń**: w Rust (`forge.rs`, `forge/**`) nie ma żadnego `#[allow]`. W `forge-git-actions.tsx` jest
  jedno `eslint-disable-next-line react-hooks/exhaustive-deps` (efekt „raz, gdy wiersz się pojawi”), jak w innych plikach
  strony; nie ruszałem go, bo należy do T3-125, nie do obserwacji.
- **Lista z innego projektu** (`projects`): tylko lista i otwarcie na hoście albo „Work on PR”; szczegóły i akcje są
  dla repozytorium sesji. Linki między repozytoriami nie są obsługiwane.
- **Zamknięcie wielu wierszy**: jedno pytanie na stronie, ale Rust potwierdza każdy wiersz własnym tokenem; wiersz,
  którego nie udało się zamknąć, jest wymieniony z powodem, pozostałe zostają zamknięte.
- **Konta per właściciel i repozytorium** edytuje się jako linie `host/owner = login`, nie listą z wyborem.
- **Jira**: „Internal note” ustawia właściwość `sd.public.comment`; na projekcie bez Service Management komentarz jest
  zwykłym komentarzem. Nowe zgłoszenie ma typ `Task`.
