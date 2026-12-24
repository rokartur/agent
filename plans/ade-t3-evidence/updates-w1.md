# Aktualizacja wszystkiego naraz, wybór wersji i kanału

Obie sekcje pochodzą z tych samych uruchomień na Studio (macOS 27, ARM64) 2026-12-23.

- Aplikacja: Agent.app 0.1.138, build debug z podpisem ad hoc, plik `ade-tauri` SHA-256 `d00b39f350dc30965d81d6b75279a1947887d2d14cc20d88b03806f67406147d`.
- CLI: agent 0.1.159, build debug, SHA-256 `c49574cce5defd74c0971ccc347594779a88618838355abe1a6f18985d95e416`.
- Domy tymczasowe, bez kont i zainstalowanego Agenta. Testy aktualizacji pracują na kopii pakietu.

Co było symulowane:

- Podpis wydania. Test podaje własny podpis przez `ADE_TEST_UPDATE_SIGNER`: wymaganie codesign dla podpisu ad hoc na macOS, klucz Ed25519 na Windows i Linuksie. Zmienną czyta tylko kod pod `cfg(debug_assertions)`, więc nie ma jej w buildzie wydania. Podpisu Developer ID zespołu nie użyto.
- Nowa wersja aplikacji. To atrapa, która po starcie zostawia plik i kończy pracę.
- Wydania CLI. Serwer na 127.0.0.1 podaje ten sam build z podmienionym numerem wersji (9.1.159 i 0.0.159). Adres zmienia `AGENT_TEST_RELEASES`, także tylko w buildzie debug.
- Odpowiedź 403 z serwera wydań i wstrzymane pobranie. Podaje je ten sam serwer testu.
- Inne komputery. To osobne domy na Studio za prawdziwym `sshd` na 127.0.0.1, z prawdziwymi pytaniami `ssh` o klucz hosta i o hasło klucza prywatnego. `launchctl`, `tailscale` i `npm` to skrypty testu. Procesy nasłuchu są prawdziwe.
- Duże sesje. Plik rzadki 32 GiB i 1 bajt oraz znacznik `~/.agents/store-format` z numerem 0, oba wpisane ręcznie. Żadne wydanie nie zapisało formatu 0, a kod konwersji jeszcze nie istnieje: dzisiejszy format to 1 i jest pierwszy. Testy pokazują więc odmowę i to, że polecenie z terminala instaluje wydanie, a nie samą konwersję.

## OPS-14

Wiersz: OPS-14

Data: 2026-12-23, CI dopisane 2026-12-24

Rewizja: CI `0e5d347d` i `1bd2e805`; próby na Studio `1b16620f` (kod aplikacji i testy okna), `5d5bdaa2` (CLI)

Test: `updates.e2e.ts` w spakowanej aplikacji (`ADE_E2E_PORT=46400 bunx playwright test updates.e2e.ts`); `cargo test -p ade-tauri --locked`; `updates/tests.rs` w kontenerze Linux ARM64 `rscode-linux:45fc5ae43a91`; `environments.e2e.ts`; `provider-maintenance.e2e.ts`; `update-everything.test.ts`.

Wynik: częściowo potwierdzone. updates.e2e.ts 16/16, environments.e2e.ts 7/7, provider-maintenance.e2e.ts 1/1, ade-tauri 1630/1630, vitest 2932 zaliczone i 2 pominięte. Przebieg na Windows i Linuksie przeszedł w CI. Brakuje przebiegu z prawdziwym podpisem Developer ID.

Restart na Windows, 2026-12-23: test `updates::tests::folder::a_signed_release_replaces_the_folder_and_the_restart_starts_it` nie przeszedł na windows-latest i pokazał błąd programu, obecny też na `main`. Skrypt restartu startował z flagą `DETACHED_PROCESS`, a Windows PowerShell bez konsoli kończy się wtedy kodem 0 i niczego nie wykonuje: stara wersja zostawała, a Agent się nie uruchamiał. Sprawdzone tym samym skryptem na windows-latest (przebieg 51356255150): z `DETACHED_PROCESS` 0 podmian w 6 uruchomieniach, z `CREATE_NO_WINDOW` albo bez flag podmiana po około 3 s w 4 z 4. Program używa teraz `CREATE_NO_WINDOW`. Wersje na Windows z tym błędem nie zaktualizują się same do wersji z poprawką.

Kroki i wynik testu `Update everything shows each computer…`:

1. Ustawienia → About → `Update everything…`. Okno pokazuje „Checking for updates…” i po kolei pyta o klucze hostów `alpha` i `beta`.
2. Plan „Update 3 computers?”: ten komputer (`@google/gemini-cli` 1.0.0 → 2.0.0, Agent CLI 0.1.159 → 9.1.159, aplikacja 0.1.138 → 0.1.139 „restarts last”), `alpha` i `beta` (Agent CLI). Lista pominiętych jest pusta. Pod planem lista „What this does” mówi, że npm może uruchomić skrypty instalacyjne, a aktualizacja CLI restartuje nasłuch.
3. `Cancel` niczego nie zmienia: wersje CLI, npm i pakiet zostają te same.
4. `beta` dostaje pobranie z inną sumą SHA-256. Po `Update` okno pokazuje „2 of 3 updated”, przy `beta` powód „does not match its published SHA-256”, a jej CLI zostaje w starej wersji. Pozostałe aktualizacje dochodzą do końca. Aplikacja czeka i nie odlicza restartu.
5. `Try again` powtarza tylko `beta` (npm wywołano raz) i daje „3 of 3 updated”.
6. Odliczanie „Restarting in 5s”, `Later`. Po 6 s działa ta sama wersja, pakiet ma tę samą sumę, a pigułka w pasku pokazuje „Restart”. Jej okienko też ma `Update everything…`; po kliknięciu znika, a okno pokazuje plan z samą aplikacją.

Kroki i wynik testu `Update everything starts nothing once closed…` (klucz `ssh` z hasłem, serwer wydań odmawia hostowi `beta`):

1. `Cancel`, gdy trwa jeszcze pytanie do Tailscale. Po jego odpowiedzi nie powstaje żadne zadanie `ssh`.
2. `Cancel` przy pytaniu o klucz hosta. Zadania się kończą i nie przeszkadzają następnemu sprawdzeniu.
3. Plan „Update 2 computers?”. `beta` jest na liście pominiętych z powodem „Cannot check for updates: GitHub answered 403.”.
4. Aplikacja nie ma aktualizacji, a pigułka w pasku i tak pokazuje „Update” i „Updates are available”, bo sprawdzenie znalazło nowsze CLI. `Update everything…` otwiera okno z tego miejsca.
5. W trakcie aktualizacji `ssh` pyta o hasło klucza. `Hide` jest wtedy wyłączone, a Escape nie zamyka okna. Po odpowiedzi `Hide` chowa okno, a następne pytanie samo je przywraca.
6. „2 of 2 updated”: ten komputer i `alpha` mają nową wersję, `beta` starą. Pigułka znika.

Pozostałe przypadki:

- Uszkodzony `environments.json`: plan obejmuje ten komputer, a lista pominiętych ma wiersz „Other computers” z powodem.
- `Update CLI` i `Update everything…` przy dużych sesjach na tym komputerze: aplikacja uruchamia `agent update --unattended`, pokazuje odmowę i `agent update 9.1.159 --yes` z `Copy command`. Wersja CLI się nie zmienia. Starszy CLI, którego `--help` nie zna tej flagi, dostaje zwykłe `agent update` (test jednostkowy `a_cli_that_can_refuse_large_sessions_is_asked_to_and_an_older_one_is_not`).
- `Check for Updates…`: akcja menu `check-for-updates` otwiera About i sprawdza od razu. Test wywołuje ją komendą `desktop_menu_action`, nie kliknięciem w pasku menu macOS.
- Podpisane wydanie: pobranie nie zmienia instalacji, `Later` zatrzymuje restart, `Restart now` podmienia pakiet, zostawia starą wersję obok i uruchamia nową. Dane i ustawienia zostają.
- Odrzucone i usunięte przed instalacją: podpis innym kluczem, przerwane pobranie, wersja 0.0.1 starsza od bieżącej, pakiet zmieniony po podpisaniu, archiwum z plikiem `../outside.txt` i archiwum z dowiązaniem.
- Linux: `a_signed_release_replaces_the_folder_and_the_restart_starts_it` i `a_changed_foreign_older_or_escaping_package_is_refused_and_removed` przeszły w kontenerze. Skompilowano tam moduł `updates` bez reszty `ade-tauri`, z atrapami `ade_core::policy` i `ade_core::log`. 45 z 46 testów przeszło; nie przeszedł `output_lines_lose_escapes_redraws_and_secrets`, bo atrapa nie usuwa sekretów. Na macOS w pełnym buildzie ten test przechodzi.
- Windows: ten sam wycięty moduł i całe CLI przechodzą `cargo xwin clippy --target x86_64-pc-windows-msvc -- -D warnings`. To kompilacja, nie uruchomienie.

CI:

- Przebieg `tauri.yml` 51427270660 na `0e5d347d`, `cargo test -p ade-tauri --release`: na `windows-latest` i `ubuntu-24.04` `ok` mają `updates::tests::folder::a_signed_release_replaces_the_folder_and_the_restart_starts_it` i `updates::tests::folder::a_changed_foreign_older_or_escaping_package_is_refused_and_removed`. Podpis Ed25519 jest prawdziwy, a klucz testowy. Drugi test odrzuca pakiet zmieniony po podpisie, z obcym kluczem, starszy i z `../outside.txt`. Pierwszy potwierdza na Windows poprawkę z `CREATE_NO_WINDOW`: nowa wersja jest na miejscu, a poprzednia obok.
- Okno na Windows, przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025): „a download cut short or a release signed by another key is removed, and the installed copy stays as it was”, „after an update the window confirms the start…”, „a version put back after failed starts…”, „a version that never opens its window is put back on its fourth start…”. Te same cztery przeszły na macOS i Linuksie w 51427270660.
- „Update everything starts nothing once closed, returns for a question while hidden, and is offered in the sidebar” przeszedł w 51427270660 na macOS.
- CI pomija wszędzie „a signed release waits behind Later…”, „a signed package that is older, changed after signing…” i „Update everything shows each computer…”, bo pakiet CI jest zbudowany jako wydanie i nie przyjmuje testowego podpisu. Ich dowodem jest przebieg na Studio z góry sekcji.

Znalezione i poprawione:

- Okno nie miało uprawnienia do `update_cli_check`, więc CLI tego komputera trafiało na listę pominiętych.
- Schowane okno zostawiało pytanie `ssh` bez odpowiedzi, a zamknięcie w trakcie sprawdzania pozwalało wystartować następnym zadaniom.
- Błąd sprawdzenia na innym komputerze wyglądał w planie jak aktualizacja.
- Okienko pigułki zostawało otwarte pod oknem.

Różnice wobec T3 Code:

- CLI dostawców aktualizują się tylko na tym komputerze.
- Pigułka korzysta z odpowiedzi z ostatniej doby. Agent nie łączy się w tle z innymi komputerami, żeby je odświeżyć.

Pozostaje:

- Instalacja wydania podpisanego Developer ID `N529W98U62` na macOS. Żadne opublikowane wydanie nie ma jeszcze pakietu ADE dla macOS (sprawdzone 2026-12-24 na v0.1.161, gdzie są tylko pliki CLI). `tauri.yml` pomija ten pakiet bez sekretu `DEVELOPER_ID_P12`, a użycie tożsamości z pęku kluczy wymaga zgody właściciela.
- „Update everything” w oknie na Windows i Linuksie. Test innych komputerów używa zastępczego `launchctl`, więc działa tylko na macOS.

## OPS-15

Wiersz: OPS-15

Data: 2026-12-23, CI dopisane 2026-12-24

Rewizja: CI `0e5d347d` i `1bd2e805`; próby na Studio `5d5bdaa2` (CLI), `1b16620f` (okno i testy okna)

Test: `cli/tests/update.rs` (`cargo test --locked --test update`), pełne `cargo test --locked` w `cli/`; `updates.e2e.ts`: `Update agent brings another computer…`, `About shows the version…`, `Update CLI…`, `Stop ends agent update…`.

Wynik: potwierdzone na macOS, a CLI i wybór kanału w oknie także na Linuksie i Windows. Na Studio: cli/tests/update.rs 7/7, całe CLI 1159 testów jednostkowych i 149 integracyjnych, updates.e2e.ts 16/16. 

CI:

- Przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`), `cli/tests/update.rs`: 7/7 na macOS, 6/6 na Linuksie i 6/6 na Windows. Wspólne są `a_named_version_or_channel_is_installed_and_an_older_one_only_with_the_flag`, `a_downgrade_that_cannot_read_the_saved_sessions_is_blocked`, `a_release_from_before_the_check_is_no_downgrade_target`, `a_download_that_is_not_what_was_published_leaves_the_binary`, `a_large_store_that_needs_converting_is_left_for_a_terminal_on_that_computer` i `a_large_store_in_the_format_the_release_reads_updates_unattended`. `a_terminal_is_asked_before_the_listener_restarts` używa terminala i `launchctl`, więc działa tylko na macOS.
- „About shows the version, a failed check with what to do, and a channel switch saved for the CLI” przeszedł na macOS i Linuksie (przebieg `tauri.yml` 51427270660 na `0e5d347d`) i na Windows (przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025)).
- „Update agent brings another computer to the new release, and leaves large sessions for a terminal there” przeszedł na macOS w 51427270660. Na Linuksie i Windows jest pomijany, bo test używa zastępczego `launchctl`.

CLI, prawdziwe procesy i podmiana pliku:

- `agent update --channel pre-release` instaluje 9.1.159. `--check` tylko mówi, że jest dostępna.
- `agent update 0.0.159 --yes` i `--channel latest` odmawiają: „is older than the installed… Pass --allow-downgrade”. Z flagą starsza wersja się instaluje, a CLI mówi, jak na niej zostać.
- Downgrade przy niezgodnym formacie: `~/.agents/store-format` ma 7, starsza wersja czyta format do 1. Odmowa „Nothing was changed.”, plik programu bajt w bajt ten sam, nic nie zostaje obok. Tak samo przy nieczytelnym znaczniku i przy wydaniu sprzed tej kontroli. Znacznik powstaje w pliku tymczasowym i jest podmieniany w całości, więc sesja startująca obok nie czyta go w połowie.
- Pobranie, które przedstawia się inną wersją, nie zastępuje programu.
- Duży magazyn: 32 GiB i 1 bajt sesji ze znacznikiem 0 (opis wyżej). `--unattended` odmawia i podaje `agent update 9.1.159 --yes`; to polecenie potem działa. Ten sam rozmiar w bieżącym formacie aktualizuje się bez odmowy.
- W terminalu CLI pyta o restart nasłuchu. `n` zostawia stary proces i zapamiętuje odłożony restart, `--yes` kończy go bez pytania.

Okno:

- About → kanał: przełączenie wymaga potwierdzenia i zapisuje `update_channel`, wspólny z CLI.
- Ustawienia → Environments → Manage → `Update agent…` (odpowiednik „Update server”). `Check` pokazuje „9.1.159 is available”. Przy dużym magazynie okno podaje odmowę i polecenie z `Copy command`; schowek ma `agent update 9.1.159 --yes`, a wersja hosta się nie zmienia. Polecenie uruchomione na hoście działa. Bez konwersji aktualizacja przez ssh kończy się „Updated from agent 0.1.159 to agent 9.1.159.”, a nasłuch dostaje nowy proces.

Odpowiedniki i decyzje:

- Agent nie ma bazy SQL. Zgodność opisuje numer formatu zapisanych sesji (`STORE_FORMAT`), dziś 1. Odmowę downgrade sprawdzono na znaczniku 7, a odmowę konwersji na znaczniku 0, bo nie ma jeszcze wydania z innym formatem niż 1.
- Aplikacja nigdy nie instaluje starszej wersji. Downgrade jest tylko w CLI i tylko z `--allow-downgrade`.
- `--channel` działa na jedno uruchomienie i nie zmienia ustawienia.
- Bez terminala `agent update` restartuje nasłuch bez `--yes`, jak dotąd. Sesje działają dalej.
