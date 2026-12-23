# Aktualizacja wszystkiego naraz, wybór wersji i kanału

Obie sekcje pochodzą z tych samych uruchomień na Studio (macOS 27, ARM64) 2026-12-23.

- Aplikacja: Agent.app 0.1.138, build debug z podpisem ad hoc, plik `ade-tauri` SHA-256 `79d4546c57782e8aad59c79f6653a8618a4d0186bb86cd66d97d70095dbd9fb9`.
- CLI: agent 0.1.159, build debug, SHA-256 `ec5e98b21e8b1e63a2551bf191c5b259169ca34fa79ce046d90bf1f8198d6a0d`.
- Domy tymczasowe, bez kont i zainstalowanego Agenta. Testy aktualizacji pracują na kopii pakietu.

Co było symulowane:

- Podpis wydania. Test podaje własny podpis przez `ADE_TEST_UPDATE_SIGNER`: wymaganie codesign dla podpisu ad hoc na macOS, klucz Ed25519 na Windows i Linuksie. Zmienną czyta tylko kod pod `cfg(debug_assertions)`, więc nie ma jej w buildzie wydania. Podpisu Developer ID zespołu nie użyto.
- Nowa wersja aplikacji. To atrapa, która po starcie zostawia plik i kończy pracę.
- Wydania CLI. Serwer na 127.0.0.1 podaje ten sam build z podmienionym numerem wersji (9.1.159 i 0.0.159). Adres zmienia `AGENT_TEST_RELEASES`, także tylko w buildzie debug.
- Inne komputery. To osobne domy na Studio za prawdziwym `sshd` na 127.0.0.1, z prawdziwymi pytaniami `ssh` o klucz. `launchctl`, `tailscale` i `npm` to skrypty testu. Procesy nasłuchu są prawdziwe.

## OPS-14

Wiersz: OPS-14

Data: 2026-12-23

Rewizja: `e00707d9` (kod aplikacji i testy okna), `e3f581ff` (CLI)

Test: `updates.e2e.ts` w spakowanej aplikacji (`ADE_E2E_PORT=46400 bunx playwright test updates.e2e.ts`); `cargo test -p ade-tauri --locked`; `updates/tests.rs` w kontenerze Linux ARM64 `rscode-linux:45fc5ae43a91`; `environments.e2e.ts`; `provider-maintenance.e2e.ts`; `update-everything.test.ts`.

Wynik: częściowo potwierdzone. updates.e2e.ts 14/14, environments.e2e.ts 7/7, provider-maintenance.e2e.ts 1/1, ade-tauri 1628/1628, vitest 2926 zaliczonych i 2 pominięte. Brakuje przebiegu z prawdziwym podpisem Developer ID i przebiegu na Windows.

Kroki i wynik testu `Update everything shows each computer…`:

1. Ustawienia → About → `Update everything…`. Okno pokazuje „Checking for updates…” i po kolei pyta o klucze hostów `alpha` i `beta`.
2. Plan „Update 3 computers?”: ten komputer (`@google/gemini-cli` 1.0.0 → 2.0.0, Agent CLI 0.1.159 → 9.1.159, aplikacja 0.1.138 → 0.1.139 „restarts last”), `alpha` i `beta` (Agent CLI). Lista pominiętych jest pusta.
3. `Cancel` niczego nie zmienia: wersje CLI, npm i pakiet zostają te same.
4. `beta` dostaje pobranie z inną sumą SHA-256. Po `Update` okno pokazuje „2 of 3 updated”, przy `beta` powód „does not match its published SHA-256”, a jej CLI zostaje w starej wersji. Pozostałe aktualizacje dochodzą do końca. Aplikacja czeka i nie odlicza restartu.
5. `Try again` powtarza tylko `beta` (npm wywołano raz) i daje „3 of 3 updated”.
6. Odliczanie „Restarting in 5s”, `Later`. Po 6 s działa ta sama wersja, pakiet ma tę samą sumę, a pigułka w pasku pokazuje „Restart”.

Pozostałe przypadki:

- `Check for Updates…`: akcja menu `check-for-updates` otwiera About i sprawdza od razu. Test wywołuje ją komendą `desktop_menu_action`, nie kliknięciem w pasku menu macOS.
- Podpisane wydanie: pobranie nie zmienia instalacji, `Later` zatrzymuje restart, `Restart now` podmienia pakiet, zostawia starą wersję obok i uruchamia nową. Dane i ustawienia zostają.
- Odrzucone i usunięte przed instalacją: podpis innym kluczem, przerwane pobranie, wersja 0.0.1 starsza od bieżącej, pakiet zmieniony po podpisaniu, archiwum z plikiem `../outside.txt` i archiwum z dowiązaniem.
- Linux: `a_signed_release_replaces_the_folder_and_the_restart_starts_it` i `a_changed_foreign_older_or_escaping_package_is_refused_and_removed` przeszły w kontenerze. Skompilowano tam moduł `updates` bez reszty `ade-tauri`, z atrapami `ade_core::policy` i `ade_core::log`. 44 z 45 testów przeszły; nie przeszedł `output_lines_lose_escapes_redraws_and_secrets`, bo atrapa nie usuwa sekretów. Na macOS w pełnym buildzie ten test przechodzi.
- Windows: ten sam wycięty moduł i całe CLI przechodzą `cargo xwin clippy --target x86_64-pc-windows-msvc -- -D warnings`. To kompilacja, nie uruchomienie.

Znalezione i poprawione w tym przebiegu: okno nie miało uprawnienia do `update_cli_check`, więc CLI tego komputera trafiało na listę pominiętych.

Różnica wobec T3 Code: CLI dostawców aktualizują się tylko na tym komputerze.

Pozostaje:

- Instalacja wydania podpisanego Developer ID `N529W98U62` na macOS. Wymaga tożsamości wydania.
- Uruchomienie testów `updates::` na windows-latest.

## OPS-15

Wiersz: OPS-15

Data: 2026-12-23

Rewizja: `e3f581ff` (CLI), `e00707d9` (okno i testy okna)

Test: `cli/tests/update.rs` (`cargo test --locked --test update`), pełne `cargo test --locked` w `cli/`; `updates.e2e.ts`: `Update agent brings another computer…`, `About shows the version…`, `Update CLI…`, `Stop ends agent update…`.

Wynik: potwierdzone na macOS. cli/tests/update.rs 7/7, całe CLI 1158 testów jednostkowych i 149 integracyjnych, updates.e2e.ts 14/14. Sześć z siedmiu testów update.rs ma jeszcze przejść na windows-latest; siódmy używa terminala i `launchctl`, więc działa tylko na macOS.

CLI, prawdziwe procesy i podmiana pliku:

- `agent update --channel pre-release` instaluje 9.1.159. `--check` tylko mówi, że jest dostępna.
- `agent update 0.0.159 --yes` i `--channel latest` odmawiają: „is older than the installed… Pass --allow-downgrade”. Z flagą starsza wersja się instaluje, a CLI mówi, jak na niej zostać.
- Downgrade przy niezgodnym formacie: `~/.agents/store-format` ma 7, starsza wersja czyta format do 1. Odmowa „Nothing was changed.”, plik programu bajt w bajt ten sam, nic nie zostaje obok. Tak samo przy nieczytelnym znaczniku i przy wydaniu sprzed tej kontroli.
- Pobranie, które przedstawia się inną wersją, nie zastępuje programu.
- Duży magazyn: 32 GiB i 1 bajt sesji (plik rzadki) w formacie do konwersji. `--unattended` odmawia i podaje `agent update 9.1.159 --yes`; to polecenie potem działa. Ten sam rozmiar w bieżącym formacie aktualizuje się bez odmowy.
- W terminalu CLI pyta o restart nasłuchu. `n` zostawia stary proces i zapamiętuje odłożony restart, `--yes` kończy go bez pytania.

Okno:

- About → kanał: przełączenie wymaga potwierdzenia i zapisuje `update_channel`, wspólny z CLI.
- Ustawienia → Environments → Manage → `Update agent…` (odpowiednik „Update server”). `Check` pokazuje „9.1.159 is available”. Przy dużym magazynie okno podaje odmowę i polecenie z `Copy command`; schowek ma `agent update 9.1.159 --yes`, a wersja hosta się nie zmienia. Polecenie uruchomione na hoście działa. Bez konwersji aktualizacja przez ssh kończy się „Updated from agent 0.1.159 to agent 9.1.159.”, a nasłuch dostaje nowy proces.

Odpowiedniki i decyzje:

- Agent nie ma bazy SQL. Zgodność opisuje numer formatu zapisanych sesji (`STORE_FORMAT`), dziś 1. Odmowę sprawdzono na znaczniku 7, bo nie ma jeszcze wydania z nowszym formatem.
- Aplikacja nigdy nie instaluje starszej wersji. Downgrade jest tylko w CLI i tylko z `--allow-downgrade`.
- `--channel` działa na jedno uruchomienie i nie zmienia ustawienia.
- Bez terminala `agent update` restartuje nasłuch bez `--yes`, jak dotąd. Sesje działają dalej.
