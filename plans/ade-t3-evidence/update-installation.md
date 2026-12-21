# T3-159 / §8 Instalacja i aktualizacja: poprawki aktualizacji i testy na paczce, dowody

Dwie rundy. Runda 2 (niżej, pierwsza) poprawia kod produkcyjny według ustaleń 1 i 2 rundy 1 i sprawdza go na paczce
nav17. Runda 1 (dalej) to testy na paczce i ustalenia poprzedniego agenta, zostawione jako historia; w miejscach już
nieaktualnych jest dopisek.

## Runda 2: poprawki produkcyjne (wyścig odpowiedzi, narzędzia systemowe)

Zakres zmian, wyłącznie: `ade/tauri/src/updates.rs`, `ade/tauri/src/updates/{cli,feed,install,stage,state,tests}.rs`,
nowy `ade/tauri/src/updates/tools.rs`, `ade/web/src/update-{bindings,ipc,model,pill,settings}.ts(x)` z testami
`update-model.test.ts` i `update-pill.test.tsx`, `ade/web/e2e/updates.e2e.ts`, `ade/scripts/test-updates.sh` i ten
plik. Bez commitów, `git add`, publikacji i podagentów. Kontrola podpisu bez zmian: macOS nadal wymaga
`anchor apple generic` + Developer ID `N529W98U62` + identyfikatora, Linux i Windows klucza Ed25519 wydania. Żaden test
nie został wyłączony ani osłabiony; `parity.md` nieruszany.

Środowisko: Studio (`ssh studio`), macOS 27.3, `RUSTUP_TOOLCHAIN=1.100.1`, `CARGO_BUILD_JOBS=2`, Bun 1.5.0,
`ADE_UPDATES_OPENSSL=/opt/homebrew/bin/openssl`. Katalog `W=/tmp/ade-t3-6517-updates-fix-S7fUck`:

- `W/src`: kopia mirrora `/tmp/ade-t3-6517.S7fUck/src` bez `.git`, `target`, `node_modules`; `ade/target/debug` i
  `ade/web/node_modules` sklonowane (`cp -cR`, z dowiązaniami). Mirror zmieniał się w trakcie pracy (264 pliki spoza
  zakresu, m.in. `ade/Cargo.lock`, `ade/tauri/Cargo.toml` z `rustls`), więc kopię odświeżyłem z mirrora (`rsync -a
  --delete`) i nałożyłem moje pliki. Formatowanie rustfmt w `updates.rs` i `updates/tools.rs` zrobiłem po tym
  odświeżeniu; przed budową nav17 orkiestrator przeniósł je do mirrora. Teraz wszystkie 20 plików w zakresie mają ten
  sam sha256 w mirrorze, w `W/src` i lokalnie. Mirrora nie edytowałem.
- Każde polecenie z `TMPDIR=W/t`; skrypty z `HOME=W/home`.

### 1. Stare odpowiedzi nadpisujące nowszy stan (ustalenie 1 rundy 1): naprawione

Przyczyna: polecenie zwraca stan, a wątek kroku w tym czasie emituje zdarzenia. Odpowiedź IPC i zdarzenie idą różnymi
drogami, więc starsza odpowiedź mogła dojść po nowszym zdarzeniu i je cofnąć. Dotyczyło to każdego polecenia
zwracającego stan (`update_download`, `update_cancel`, `update_check`, `update_set_channel`, `update_confirm_launch`,
`update_cli_start`, `update_cli_cancel`) i pierwszego odczytu (`update_state`, `update_cli_state`).

Naprawa:

- **Licznik `revision`** w `UpdateState` (`ade/tauri/src/updates/state.rs:100`) i `CliUpdate`
  (`ade/tauri/src/updates/cli.rs:45`). Każda zmiana w Rust zwiększa go o 1 pod tym samym muteksem, w jednym miejscu:
  `Updater::set` (`ade/tauri/src/updates.rs:207`) i `Job::change` (`cli.rs`). Strona trzyma stan o najwyższej
  rewizji: `newer()` (`ade/web/src/update-model.ts:39`) w jednym hooku `useLatest`
  (`ade/web/src/update-ipc.ts:42`), wspólnym dla zdarzeń, pierwszego odczytu i odpowiedzi poleceń (`apply`). Pierwszy
  odczyt idzie po rejestracji nasłuchu, więc żadna zmiana nie wpada między nie. `update-bindings.ts` wygenerowane
  testem `update_bindings_match_the_rust_types` (`UPDATE_BINDINGS=1`): `revision: number` w obu typach.
- **Pobranie zajmuje slot synchronicznie.** `update_download` (`updates.rs:488`) woła `begin_download`
  (`updates.rs:286`): gotowość, oferta, slot, pod slotem sprawdzenie już pobranej wersji, `on_download_start`. Dopiero
  potem wątek `fetch` (`updates.rs:299`) prowadzi pobranie i trzyma slot do końca (`BusyGuard` jest teraz
  własnościowy, `updates.rs:447`). Odpowiedź to stan „downloading” tego pobrania albo powód odmowy („Agent is busy
  with the update (…)…”, „No update is offered yet…”), nie migawka sprzed startu. Gdy wątek się nie uruchomi, stan
  dostaje błąd pobrania zamiast utknąć w „downloading”.
- **Start CLI nie blokuje wątku głównego.** Synchroniczne `update_cli_start` czekało dotąd na `agent --version` (do
  10 s) w wątku głównym i pod blokadą zadania. Teraz `CliJob::start` (`cli.rs:157`) od razu zwraca „running”, a wersję
  i `agent update` uruchamia wątek zadania (`CliJob::run`, `cli.rs:186`). Stop w tym czasie
  (`Process::Starting(rewizja)`, `cli.rs:126`) sprawia, że aktualizacja w ogóle się nie uruchomi; rewizja startu
  odróżnia go od późniejszego. Odpowiedź startu idzie też jako zdarzenie `update-cli` (`updates.rs:543`).
- **Stop CLI** (`cli.rs:289`, `stop_tree` `cli.rs:312`) zabija grupę procesów systemowym `kill -KILL -- -pgid`
  (Windows: `taskkill /T /F` z System32), a gdy to zawiedzie, `Child::kill`. Wyjścia czeka się najwyżej 5 s po
  zakończeniu procesu (`READERS_AFTER_EXIT`), więc potomek trzymający potoki nie zostawi stanu „running” na zawsze.
- **`update_confirm_launch`** (`updates.rs:474`) działa poza wątkiem głównym (`blocking`), bo usuwa całą kopię
  poprzedniej wersji.
- **Przyciski czekają na odpowiedź.** Pigułka: `pending` (`ade/web/src/update-pill.tsx:40`) wyłącza Download, Try
  again, Cancel, Later i Restart now do odpowiedzi polecenia. Instalacja po odliczaniu rusza raz (`restarting`,
  `update-pill.tsx:42`), a odliczanie staje, gdy pobranej wersji już nie ma (`update-pill.tsx:55`). About: `Working
  {app, cli}` (`ade/web/src/update-settings.tsx:25`). Check for updates i Switch czekają na swoje polecenie, Update
  CLI i Stop na swoje, a Stop nie czeka na sprawdzenie aplikacji.

### 2. Narzędzia systemowe niezależnie od PATH (ustalenie 2 rundy 1): naprawione

- Nowy moduł `ade/tauri/src/updates/tools.rs`. `tool(name)` (`tools.rs:45`) bierze program tylko po ścieżce
  bezwzględnej, nigdy przez wyszukiwanie w PATH: macOS i Linux pierwszy z `/usr/bin`, `/bin`; Windows
  `%SystemRoot%\System32`. Na Uniksie dodatkowo `system_owned` (`tools.rs:62`): plik, cel jego dowiązania i każdy
  katalog nad nimi muszą należeć do roota i nie mieć zapisu dla grupy ani innych. Inaczej odmowa „Agent did not run
  …, because others than root may change …”. Brak programu: „Agent found no {name} of the system in /usr/bin or /bin,
  so it did not take this step of the update. Agent keeps running this version; …”.
- `Tool::sealed()` (`tools.rs:34`) na macOS i Linuksie: `env_clear()`, `PATH=/usr/bin:/bin`, `LC_ALL=C`. Tak biegną
  wszystkie kontrole i rozpakowanie (`stage::run`, `ade/tauri/src/updates/stage.rs:162`) oraz `kill`/`taskkill` Stop.
  **Nowe ustalenie tej rundy:** samo PATH nie wystarcza, bo zmienne środowiska zmieniają wynik narzędzi kontroli. Sonda
  na Studio: z `ZIPINFO=-2` długi listing `zipinfo` to same nazwy, bez typu `l`, po którym `extract`
  (`stage.rs:98`) rozpoznaje dowiązanie. Na Linuksie podobnie działają `TAR_OPTIONS` i `GZIP` dla GNU tar.
- Programy według systemu:
  - macOS: `zipinfo`, `ditto`, `codesign`, `plutil` (kontrola), `curl` (sprawdzenie, pobranie), `sh`, `sleep`, `open`
    (restart), `kill` (Stop CLI);
  - Linux: `tar` (oraz `gzip`, które `tar` uruchamia z zamkniętym PATH), `curl`, `sh`, `sleep`, `kill`;
  - Windows: `tar.exe`, `taskkill.exe`, `WindowsPowerShell\v1.0\powershell.exe` z System32.
- `curl` (`ade/tauri/src/updates/feed.rs:114`, `:201`) zachowuje środowisko Agenta, żeby działało proxy użytkownika,
  ale pierwszym argumentem jest `-q`: `~/.curlrc` nie jest czytany, więc plik użytkownika nie wyłączy sprawdzania TLS
  (`-k`) ani nie doda opcji. O zaufaniu nadal decyduje podpis sprawdzany po pobraniu.
- Restart (`ade/tauri/src/updates/install.rs:162`, `:169`, `:178`): `sh`, `sleep`, `open` i PowerShell po ścieżkach
  bezwzględnych. Restart celowo dziedziczy środowisko Agenta (`Tool::command`), bo nowa wersja ma ruszyć z tym samym
  `HOME` i `PATH`; nie jest to decyzja o zaufaniu.

### Testy dodane lub zmienione

Rust (`cargo test -p ade-tauri --locked updates::`):

- `updates::tools::tests::each_program_is_the_systems_by_its_absolute_path`: każdy program platformy ma ścieżkę
  `/usr/bin/…` lub `/bin/…` i to ją uruchamia `Command`; brakujący program daje komunikat „found no … of the system”.
- `updates::tools::tests::a_program_others_than_root_may_change_is_not_run`: podłożony `codesign` w katalogu
  tymczasowym użytkownika jest odrzucony.
- `updates::tools::tests::a_sealed_program_sees_the_system_path_and_nothing_of_the_users_environment`: `sh -c` w
  trybie sealed widzi `PATH=/usr/bin:/bin`, `LC_ALL=C` i brak `HOME`.
- `updates::cli::tests::unix::a_cli_update_runs_reports_and_ends_with_the_new_version`: odpowiedź startu przychodzi
  przed `agent --version` (rewizja 1, brak `version_before`), rewizje rosną ściśle, ostatnie zdarzenie to stan
  końcowy, kolejny start liczy dalej.
- `updates::cli::tests::unix::a_stop_while_the_version_is_read_keeps_the_update_from_starting` (nowy): CLI odpowiada
  na `--version` po 2 s. Start wraca w < 1 s, Stop daje „cancelled” z wyższą rewizją. Po 3 s aktualizacja się nie
  uruchomiła (brak `updated`, wersja 0.1.149), stan bez zmian, żadnego zdarzenia.
- `updates::tests::macos::a_download_answers_with_its_start_and_one_more_with_the_step_that_runs` (nowy):
  `begin_download` zwraca „downloading” z rewizją +1; drugie pobranie i sprawdzenie dostają „Agent is busy with the
  update (downloading). Wait for it to finish, or cancel it.”; ucięte pobranie kończy się `available`/`download` z
  wyższą rewizją, obok kopii nic nie zostaje, po zwolnieniu slotu pobranie znów rusza.
- `updates::tests::macos::a_signed_newer_release_downloads_installs_and_restarts_with_the_old_version_aside`: każde
  zdarzenie ma rewizję o 1 wyższą od poprzedniego, ostatnie równa się odpowiedzi.
- `a_new_channel_is_saved_for_the_cli_and_checked_at_once`, `a_build_outside_a_package_stays_disabled_and_says_why`:
  rewizja rośnie przy zmianie kanału; stan początkowy ma rewizję 0.

Web (vitest):

- `update-model.test.ts`, „answers and events that cross on their way”: odpowiedź startu pobrania po zdarzeniu błędu
  nie ukrywa błędu (trzy kolejności), odpowiedź Cancel po zatrzymaniu, pierwszy odczyt po zdarzeniu, odpowiedzi startu
  i Stop CLI po stanie końcowym, ta sama rewizja zostawia obiekt (bez ponownego renderu).
- `update-pill.test.tsx`: przycisk polecenia w toku ma atrybut `disabled` (Download, Cancel, Later, Restart now);
  About: trwające sprawdzenie wyłącza „Check for updates”, ale nie „Stop”.

E2E (`ade/web/e2e/updates.e2e.ts`), każda akcja przyciskiem:

- Test 1 (zmieniony): sprawdzenie przyciskiem „Check for updates” w About (pomocnik `checkFromAbout`: zamyka
  popover, otwiera About, klika, czeka na „Agent X is available.”, zamyka Settings przyciskiem „Done”, bo Settings
  zasłania pasek boczny; Escape tylko w buildzie bez tego przycisku), pobranie przyciskiem „Download” w pigułce. Po
  kliknięciu: błąd uciętego pobrania widać, przycisk znów jest aktywny (odpowiedź dotarła), a błąd nadal widać i
  pigułka mówi „Update”. Odmowa podpisu też przyciskiem; brak przycisku „Restart”; „Try again” pobiera i odrzuca
  ponownie (rewizja rośnie). `invoke` służy tylko do odczytu stanu i do `update_install` po odmowie, bo takiego
  przycisku nie ma.
- Nowy „an update runs the system's own tools, whatever a folder early on PATH holds” (macOS, Linux): na początku
  PATH aplikacji szpiedzy `codesign` (zwraca 0), `ditto`, `plutil`, `zipinfo` (macOS) albo `tar`, `gzip` (Linux).
  Oczekiwane: „Refused the update, its signature is not Agent's”, brak wywołań szpiegów, kopia bez zmian. Przed
  poprawką taki `codesign` dawał „downloaded” (runda 1, ustalenie 2).
- Nowy „a link in the archive is refused before it is unpacked, whatever ZIPINFO asks of the listing” (macOS):
  paczka z dowiązaniem `Agent.app/Contents/escape -> /tmp`, aplikacja z `ZIPINFO=-2`. Oczekiwane: „Refused the update,
  its archive reaches outside its folder.”. Przed poprawką listing bez typu przepuściłby dowiązanie do `ditto`, a odmowa
  przyszłaby dopiero od `codesign`.
- Nowy „Stop ends agent update and what it started before it changes anything, and the installed CLI stays” (wszystkie
  systemy): dubel Node w trybie `slow` uruchamia proces pomocniczy, wypisuje „Download v0.1.2” i czeka 60 s. Przycisk
  „Stop”: komunikat zatrzymania, oba PID-y znikają, brak pliku `updated`, `update_cli_state` = `cancelled`.

`test-updates.sh`: krok `web` uruchamia też `oxlint` i `oxfmt --check` na plikach aktualizacji.

### Wyniki rundy 2 (Studio)

| Kontrola | Wynik |
|---|---|
| `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked updates::` (kopia sprzed odświeżenia) | 49 passed, 0 failed; `update-bindings.ts` wróciło do repo |
| `cargo test -p ade-tauri --locked updates::` (kopia odświeżona z mirrora) | 49 passed, 0 failed (3,0 s) |
| `cargo fmt --check -p ade-tauri` | 0 różnic w `updates.rs` i `updates/`; 120 zastanych w innych plikach `ade/tauri/src` |
| `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` | 0 uwag w `updates.rs` i `updates/`. Na kopii odświeżonej kod 101 wyłącznie przez cudzy kod w toku w `ade/tauri/src/linked_hosts*` (nieużywany import `Linked` w `linked_hosts.rs:49`, 7× `dead_code`, `clippy::enum_variant_names` w `linked_hosts/access.rs:19`); z `-A dead_code -A unused_imports -A clippy::enum_variant_names` kod 0. Wcześniej, na kopii sprzed odświeżenia: jedyna uwaga `clippy::join_absolute_paths` w starej wersji `ade/tauri/src/os.rs:141` (w obecnym mirrorze jej nie ma); z `-A clippy::join-absolute-paths` kod 0 |
| `ADE_UPDATES_STEPS="signer web" test-updates.sh` | Kod 0: signer 27 testów OK (23,4 s); vitest 2 pliki, 21 testów; oxlint 0 ostrzeżeń, 0 błędów; oxfmt OK |
| `bunx tsc --noEmit -p .` | 0 błędów w plikach aktualizacji i `e2e/updates.e2e.ts`; 19 zastanych w innych (`e2e/serve-fresh.e2e.ts` 16, `src/file-remote-drafts.test.ts` 2, `src/tab-content.tsx` 1) |
| `shellcheck` 0.12.0 i `bash -n` na `test-updates.sh` | OK |
| E2E `updates.e2e.ts` na paczce nav17 orkiestratora | 10/10 w `test-updates.sh`; w powtórzeniach 20/20 (test 1), 20/20 (Stop) i 50/50 (cały plik ×5). Szczegóły niżej |

### E2E na paczce nav17: akcje przyciskami, osobne profile, porty 33310–33369

Paczka orkiestratora `/tmp/ade-t3-6517.S7fUck/nav17/dist/tauri/Agent.app`: 0.1.138, `com.rokartur.agent`, podpis ad
hoc, `ade-tauri` sha256 `2db82e87…cc22`. Przechodzi `codesign --verify --deep --strict` i spełnia swoje DR. Zbudowana z
końcowych wersji tej rundy: sha256 wszystkich 20 plików w zakresie z `nav17/sources` zgadza się z repo lokalnym.
Binarka zawiera nowe teksty („Agent found no”, „others than root may change”, „Agent could not start the download”) i
nazwy wątków `ade-update-download`, `ade-cli-update`.

Uruchomienie: moja kopia testów `W/src/ade/web` (`e2e/app.ts` i `playwright.config.ts` z tym samym sha256 co w
mirrorze), `HOME=W/home`, `TMPDIR=W/t`, `ADE_E2E_PORT=33310`. Każdy test ma nowy dom `W/t/ade-t3-e2e-*` z własnym
profilem CEF, a plik działa na własnej kopii instalacji (`cp -c -R`), nie na nav17. Uruchomienia biorą porty od 33312,
jeden na nowy dom: 10 na cały plik (po jednym na test; wersję kopii macOS czyta z `Info.plist`, bez uruchomienia), więc
×5 kończy na 33361. Każde wywołanie osobno, z `--max-failures=1`. `ADE_AGENT_CLI` z wiadomości orkiestratora było
ustawione, ale `updates.e2e.ts` go nie czyta: testy CLI podkładają własny dubel `agent` na PATH. Skrypt
`W/e2e-nav17.sh`, logi `W/e2e-nav17-{all,download,stop,suite5}.log` i `W/e2e-nav17-{download,stop,suite5}.full.log`.

| Przebieg | Wynik |
|---|---|
| `ADE_UPDATES_STEPS=e2e scripts/test-updates.sh …/nav17/dist/tauri/Agent.app --max-failures=1` | Kod 0. 10/10 (55,9 s); „ok the built app is as it went in”, „ok nothing new beside the built app” |
| Test 1 (sprawdzenie, pobranie, odmowa i „Try again” przyciskami), `--repeat-each=20` | 20/20 (3,9 min); na starej paczce ✘ w 1. powtórzeniu |
| „Stop ends agent update …”, `--repeat-each=20` | 20/20 (2,7 min) |
| Cały plik, `--repeat-each=5` | 50/50 (4,1 min), każdy z 10 testów 5 razy |
| Po każdym przebiegu | Brak procesów z `W` i nasłuchu na 33310–33369; w `W/t` brak `ade-t3-updates-*` i domów `ade-t3-e2e-*`; nav17 bez zmian (sha256 `ade-tauri` i `Info.plist`, obok tylko `ADE-macos-arm64.zip` i `Agent.app`) |

- Narzędzia na paczce: `tool()` znajduje na macOS 27.3 `codesign`, `curl`, `ditto`, `open`, `plutil`, `zipinfo` w
  `/usr/bin`, a `kill`, `sh`, `sleep` w `/bin`. Test 10 („put back on its fourth start”) przechodzi przez prawdziwe
  `restart_after_exit`, czyli nową `relaunch_command` (`install.rs:162`) z `/bin/sh`, `/bin/sleep` i `/usr/bin/open`:
  atrapa poprzedniej wersji wystartowała (znacznik `started`).
- Ślady poza `W`, jak w rundzie 1: `open -n` z testu 10 rejestruje atrapę `com.rokartur.agent.e2e-previous` w bazie
  Launch Services użytkownika Studio (jej ścieżka po teście nie istnieje), a AppKit pisze
  `com.rokartur.agent.savedState` w `DARWIN_USER_TEMP_DIR`.
- Poza zakresem: w 16 z 20 uruchomień testu 1 w powtórzeniach CEF wypisuje `ERROR:base/mac/process_requirement.cc:159
  Unable to derive validation category for current process. Signature validation of current process failed …
  (-67030)` (`security error -67030`: „invalid Info.plist (plist or signature have been modified)”). To komunikat
  samego CEF o bieżącym procesie, nie kontrola aktualizacji, która woła `/usr/bin/codesign`. Pojawia się też na paczce
  rundy 1 (`W/e2e-old-2.log`, `W/e2e-old-4.log`) i w cudzych przebiegach e2e przeglądarki na nav15 i nav16. Na wyniki
  nie wpływa; przyczyny nie badałem.

### Próba negatywna: nowe testy e2e na paczce sprzed poprawek

Paczka rundy 1 (`/tmp/ade-t3-6517-updates-gates-S7fUck/app/Agent.app`, 0.1.138, kod sprzed rundy 2), tylko do
odczytu: e2e robi jej kopię w `W/t`. `ADE_E2E_PORT=33310`, każdy test w osobnym wywołaniu z `--max-failures=1`, więc
każde wywołanie zaczyna od portu 33312. Skrypt: `W/e2e-old.sh`, logi `W/e2e-old-{2,3,4}.log`.

| Test (nowa wersja) | Wynik na starej paczce | Na nav17 (runda 2) | Co to pokazuje |
|---|---|---|---|
| „an update runs the system's own tools, whatever a folder early on PATH holds” | ✘ po 36,8 s: pigułka „Restart” zamiast „Refused” | ✓ 4,1 s; 5/5 w ×5 | Szpieg `codesign` z PATH (zwraca 0) przepuścił niepodpisaną paczkę jako gotową do instalacji. Test wykrywa lukę z ustalenia 2 |
| „a link in the archive is refused before it is unpacked, whatever ZIPINFO asks of the listing” | ✘ po 10,1 s: odmowa „Refused the update, its signature is not Agent's (codesign failed: …/.Agent-update-0.1.139/Agent.app: a sealed resource is missing or invalid)” zamiast „…its archive reaches outside its folder.” | ✓ 4,6 s; 5/5 w ×5 | Z `ZIPINFO=-2` kontrola archiwum nie widziała dowiązania i `ditto` je rozpakował; zatrzymał je dopiero `codesign` |
| „a download cut short or a release signed by another key …” (pobranie przyciskiem), `--repeat-each=20` | ✘ w 1. powtórzeniu (13,1 s), 19 nie uruchomionych: panel „Agent 0.1.139 is available / You have 0.1.138.”, bez komunikatu „The download has … bytes …” | ✓ 20/20 (3,9 min) | Starsza odpowiedź `update_download` przykryła błąd ze zdarzenia (ustalenie 1). Test wykrywa wyścig przez prawdziwy przycisk |
| „Stop ends agent update and what it started …” | ✓ (5,7 s) | ✓ 20/20 (2,7 min) | Stary kod też zabijał grupę procesów (`kill` z PATH). Ten test pokrywa przycisk Stop i zakończenie potomków, ale nie jest testem regresji |

Po próbach: brak procesów z `W`, w `W/t` brak katalogów `ade-t3-updates-*` i domów `ade-t3-e2e-*`, obok paczki rundy 1
tylko `Agent.app`.

### Luki i ryzyka rundy 2

- **Windows nie był kompilowany ani uruchamiany.** Bloki `cfg(windows)` (`relaunch_command`, `extract`) kompiluje
  tylko Windows; `stop_tree` i `tool` używają `cfg!`, więc ich gałęzie Windows kompilują się też na macOS. `tool()`
  bierze `SystemRoot` ze środowiska procesu. Pewniejsze byłoby `GetSystemDirectoryW`, ale wymaga `windows-sys` w
  `ade/tauri/Cargo.toml` (poza zakresem). Skrypt PowerShell restartu woła polecenia (`Move-Item`, `Start-Process`,
  `Wait-Process`, …) bez nazwy modułu, więc moduł w `PSModulePath` użytkownika mógłby je przesłonić. Robi to ten sam
  użytkownik, który może zapisać instalację, więc nie ma przekroczenia uprawnień. Utwardzenie
  (`Microsoft.PowerShell.Management\Move-Item` itd.) zostawiam do zrobienia razem z testem na Windows.
- **Linux:** `curl`, `tar`, `sh`, `sleep` i `kill` muszą leżeć w `/usr/bin` lub `/bin` i należeć do roota. System z
  `curl` tylko poza nimi (snap, `~/.local/bin`) nie sprawdzi aktualizacji i powie, czego brakuje. Na Linuksie nic nie
  było uruchamiane; pokaże to CI.
- **`kill -0` w skrypcie restartu** to wbudowane polecenie `sh` i dziedziczy środowisko Agenta (np. funkcje
  eksportowane przez bash). Wpływa tylko na moment restartu, w procesie tego samego użytkownika, nie na zaufanie.
- **E2E tylko na macOS arm64 i paczce ad hoc.** Ścieżka pozytywna z Developer ID (pobranie z poprawnym podpisem,
  instalacja, restart do nowej wersji) nadal nie ma e2e, jak w rundzie 1 („Ograniczenia”). Pokrywa ją test
  jednostkowy `a_signed_newer_release_downloads_installs_and_restarts_with_the_old_version_aside`, a restart do
  wersji przywróconej test 10 e2e.
- **Poza zakresem, tylko raport:**
  - CI uruchamia testy Rust `ade-tauri` tylko na Linuksie (`.github/workflows/tauri.yml`), więc `tools.rs` na macOS i
    Windows oraz gałęzie `cfg(windows)` nie biegną w CI (ustalenie 3 rundy 1, bez zmian).
  - Komentarz `ade/tauri/src/main.rs:172` o środowisku `open` jest nieścisły (ustalenie 4 rundy 1, bez zmian).
  - Inne uruchomienia programów po nazwie z PATH, niezwiązane z zaufaniem aktualizacji:
    `ade/tauri/src/diagnostics/http.rs:195`, `:434` (`curl`), `ade/tauri/src/external_mcp/webhooks.rs:104` (`curl`),
    `ade/tauri/src/thread.rs:272` i `ade/tauri/src/media.rs:503` (`open -R`), `ade/tauri/src/media/record.rs:121`,
    `:213` (`kill`).

## Runda 1: testy na paczce (poprzedni agent)

Zakres: wyłącznie `ade/web/e2e/updates.e2e.ts`, `ade/scripts/test-updates.sh` i ten plik. Kod produkcyjny, CI i
reszta repozytorium bez zmian; bez commitów. Wersje końcowe: `updates.e2e.ts` sha256 `682a4d11…e680`,
`test-updates.sh` sha256 `ce6c3bb3…9f99`.

Środowisko: Mac Studio (`ssh studio`), macOS 27.3, Node 26.15.1 (Homebrew), Bun 1.5.0, Python 3.15.3 (Homebrew) i
3.9.6 (`/usr/bin`), OpenSSL 4.1.1, ShellCheck 0.12.0. Wszystko w `/tmp/ade-t3-6517-updates-gates-S7fUck` (`W`):

- `W/src/ade/web`: klon APFS `/tmp/ade-t3-6517.S7fUck/src/ade/web` (bez `tmp/` i `test-results/`) z moim
  `updates.e2e.ts`. `app.ts`, `app-cdp.ts`, `playwright.config.ts` i pliki `update-*` źródła miały te same sha256 co
  lokalne. W kopii `app.ts` zmieniłem dwie linie: domyślny port `9333` → `32240` (uruchomienia z `ADE_E2E_PORT=32240`
  zajmują 32240–32303: 32240 aplikacja workera, 32241 start bez CDP w teście 7, 32242–32303 uruchomienia testów) i
  zapasowy katalog domów `/tmp` → `W/t`. Każde polecenie biegło z `HOME=W/home`, `TMPDIR=W/t`.
- `W/src/ade/scripts/{sign-tauri-update.py, sign-tauri-update_test.py, package-tauri.sh, size.sh, test-updates.sh}`
  i `W/src/ade/tauri/src/updates/manifest.rs`: kopie z lokalnego repo, sha256 zgodne.
- `W/app/Agent.app`: klon APFS `/tmp/ade-t3-6517.S7fUck/nav13/dist/tauri/Agent.app` (0.1.138, `com.rokartur.agent`,
  podpis ad hoc, 346 MB). Po każdym przebiegu sha256 `ade-tauri` i `Info.plist` bez zmian, obok tylko `Agent.app`.

### Co było źle w poprzednich testach i co zmieniłem

| Problem | Skutek | Teraz |
|---|---|---|
| `installedVersion()` czytał poza macOS nieistniejący `VERSION` i dawał `0.0.0` | Na podpisanej paczce Linux/Windows (każde wydanie) padały testy 1, 4, 5: blokada wydania | `versionOnDisk()`: macOS `CFBundleShortVersionString` z `Info.plist`, Linux/Windows `version` z `update-manifest`. Bez manifestu (budowy PR) wersję podaje raz uruchomiona aplikacja (`invoke("version")`). Test 1 porównuje trzy źródła |
| Kopia poprzedniej wersji zawsze `.Agent-previous.app` | Niezgodne z `install::backup_path` na Linux/Windows | `backup()`: `.Agent-previous.app` tylko na macOS, inaczej `.Agent-previous`; `failed()`: `.Agent-failed-<wersja>` |
| Testy działały na `ADE_APP` z `dist/tauri` i pisały obok niej | Ślady obok paczki pod testem | Każdy przebieg pliku robi prywatną kopię instalacji w `mkdtemp`: macOS `cp -c -R`, Windows twarde dowiązania lub kopia, Linux katalog z dowiązaniami symbolicznymi do wszystkiego poza binarką. `chrome-sandbox` zostaje więc setuid root, a `/proc/self/exe` wskazuje kopię. `afterAll` zatrzymuje procesy z tego katalogu i go usuwa |
| Odmowa pomijana na Windows (fałszywe wydanie tylko `.tar.gz`) i na każdej niepodpisanej paczce Lin/Win (stan `disabled`) | Poza macOS test odmowy na budowach PR nie biegł, a na Windows nie biegł wcale | Kopia Lin/Win bez manifestu dostaje dwa pliki zastępcze (`update-manifest`, 64-bajtowy `.sig`). `stage::installation` sprawdza tylko ich obecność. Zaufanie bez zmian: klucz i wymaganie są wkompilowane. Pomijanie zostaje tylko na systemie bez paczki wydania (np. macOS x64), z powodem |
| Fałszywe wydanie macOS z identyfikatorem `com.rokartur.ade` | Odmowa wynikała z identyfikatora, nie z braku Developer ID | Identyfikator z `Info.plist` kopii. Pakiet podpisany ad hoc musi przejść `codesign --verify --deep --strict -R=identifier …`, więc brakuje mu tylko Developer ID |
| Paczka Lin/Win testu odmowy | — | Pełny manifest (sha256 i rozmiar każdego pliku, `target`, `version`), podpisany świeżym kluczem Ed25519; test sprawdza, że podpis jest poprawny dla tego klucza. Windows: zip z `%SystemRoot%\System32\tar.exe -a -c -f`, czyli tym narzędziem, którym Agent rozpakowuje. Linux: `tar -czf` |
| Test błędu `agent update` pomijany na Windows (dubel w sh) | Brak pokrycia na Windows | Dubel z Node na wszystkich systemach: binarka Node pod nazwą `agent`/`agent.exe` (Unix: dowiązanie, bo Homebrew ładuje `@rpath/libnode`; Windows: kopia) plus `NODE_OPTIONS=--require "<run>/stand-in.cjs"`. `agent update` pisze „Cannot reach GitHub to check for updates.” i kończy kodem 1. `agent --version` obsługuje sam Node, przed preloadem, więc Agent nie zna wersji CLI. Test sukcesu wymaga `agent --version` = „agent X” i zostaje w sh, pomijany na Windows z powodem |
| `PATH` łączony `:` | Zły separator na Windows | `path.delimiter` |

Nowy test 7 zastępuje ręczny krok 3 dawnego `test-updates.sh`. Działa na prawdziwej binarce, na wszystkich systemach
(szczegóły niżej).

`test-updates.sh`:

- Kroki `rust` / `signer` / `web` / `e2e` wybiera `ADE_UPDATES_STEPS` (domyślnie wszystkie).
- `rust`: `cargo test -p ade-tauri --locked updates::` z `ADE_UPDATES_PYTHON` (domyślnie `python3`) zamiast
  nieaktualnego `ADE_UPDATES_OPENSSL`.
- `signer`: osobno `ADE_UPDATES_OPENSSL=… python -I sign-tauri-update_test.py`. Ustawione `ADE_UPDATES_OPENSSL`
  powoduje błąd zamiast pominięcia, gdy brakuje OpenSSL.
- `e2e`: przyjmuje `Agent.app` albo plik wykonywalny. Sprawdza na końcu, że zbudowana aplikacja wyszła taka, jak
  weszła (sha256 binarki i `Info.plist`/`update-manifest`) i że obok niej nic nie przybyło.
- Bez sztywnego macOS-only. Logi trafiają do `${TMPDIR:-/tmp}/ade-t3-6517-updates-run.XXXXXX`.
- `check` bez `eval`.

### Testy w `e2e/updates.e2e.ts`

1. **Odmowa.**
   - Wydanie z zawyżonym rozmiarem: „The download has N bytes, the release declares M. It was removed; try again.”,
     stan `available`/`download`.
   - Wydanie podpisane innym kluczem (macOS: ad hoc): pigułka „Refused”, panel „Refused the update, its signature is
     not Agent's”, stan `[error, true, verify]`, komunikat „It was deleted; Agent X keeps running.”.
   - Obok kopii nic nie zostaje, odcisk kopii jest bez zmian, `update_install` odrzuca: „No update is downloaded yet.”.
2. **About.** Wersja, nieudane sprawdzenie z treścią błędu, przełączenie kanału zapisane dla CLI (klucze nieznane
   Agentowi zachowane, tryb 0600), Cancel nic nie zmienia.
3. **„Update CLI”, błąd (wszystkie systemy).** Kod wyjścia, ostatnia linia, „The installed CLI stays as it was”,
   `update_cli_state` = `[failed, 1, <ścieżka dubla>]`, dokładnie jedno `agent update`.
4. **„Update CLI”, sukces (Unix).** Wyjście i wersja przed i po.
5. **Potwierdzenie startu po aktualizacji.** Kopia poprzedniej wersji i rekord znikają, komunikat „Agent updated from
   0.0.1 to X. Your sessions and settings came along.”, sesja i ustawienia na miejscu.
6. **Komunikaty jednorazowe.** „Restored” (z usunięciem `.Agent-failed-9.9.9`) oraz „Not updated” (z usunięciem tego,
   co leży na ścieżce kopii). Kolejny start nic nie pokazuje.
7. **Powrót na czwartym starcie (nowy).**
   - Przygotowanie: dane (`settings.json` z nieznanym kluczem i sesja w `index.log`). Pierwszy start przez CDP zapisuje
     coś w `localStorage` profilu CEF. Na ścieżce kopii zapasowej leży atrapa poprzedniej wersji, a rekord ma
     `{from: X, target: X, launches: 3}`.
   - Czwarty start prawdziwej binarki odbywa się bez CDP (`--remote-debugging-port` tylko dla stderr). Binarka wypisuje
     „ade: version X did not start after its update; starting the previous version from …” i kończy kodem 0, zanim
     otworzy magazyn i CEF.
   - Prawdziwe `restore`/`swap` przenosi kopię do `.Agent-failed-X`, a atrapę na jej miejsce. Rekord:
     `{rolled_back: true, launches: 4}`.
   - Prawdziwy `restart_after_exit` uruchamia to, co wróciło. macOS: `open -n` przez Launch Services. Linux: `sh` +
     `exec`. Windows: PowerShell z odroczoną zamianą i `Start-Process` (atrapa to kopia Node rozpoznawana po pliku
     `previous-version`). Atrapa zapisuje znacznik `started`.
   - Po starcie atrapy `index.log` jest bajt w bajt ten sam, a `settings.json` bez zmian.
   - Kopię przywracam ręcznie (atrapa nie jest prawdziwą wersją). Wtedy prawdziwa aplikacja czyta rekord i pokazuje
     „Restored” z komunikatem „Agent X did not start after the update, so Agent put X back. Your sessions and settings
     stay as they were.”. Rekord znika, a sesja, ustawienia i `localStorage` profilu są na miejscu.

W teście 1 pierwsze pobranie uruchamia `invoke("update_download")`, nie przycisk, z powodu błędu z ustalenia 1 niżej.
Drugie pobranie (odmowa) idzie przyciskiem. (Runda 2: oba pobrania i sprawdzenia idą przyciskami, patrz wyżej.)

### Wyniki (Studio, kopia paczki 0.1.138)

| Kontrola | Wynik |
|---|---|
| `bunx oxfmt --check e2e/updates.e2e.ts` | OK. Formatowanie wykonane na Studio, plik wrócił do repo |
| `bunx oxlint e2e/updates.e2e.ts` | 0 ostrzeżeń, 0 błędów (96 reguł) |
| `bunx tsc --noEmit -p .` | 0 błędów w `e2e/`. W migawce źródła 24 zastane błędy w cudzych plikach: `src/composer-{limits,markdown,menu-items,queue,send,stash,tokens,triggers}.test.ts`, `src/file-package.test.ts`, `src/project-settings{-model.test.ts,.test.tsx}`, `src/settings-page.test.tsx` (brakujące moduły z prac w toku) |
| `shellcheck` 0.12.0 i `bash -n` na `test-updates.sh` | OK |
| Playwright `e2e/updates.e2e.ts`, pierwsza wersja | 4 przeszły, 3 padły: `ENOTEMPTY`, bo test sam usuwał dom, do którego CEF jeszcze pisał (teraz domy sprząta `app.ts`); `codesign` odrzucił znacznik w katalogu głównym pakietu; panel zgubił błąd pobrania (ustalenie 1). Wszystkie trzy poprawione |
| Playwright, wersja pośrednia | 7/7 (22,7 s); `--repeat-each=5`: 35/35 (1,8 min) |
| Playwright, wersja końcowa | 7/7 (48,4 s, w `test-updates.sh`); `--repeat-each=5`: 35/35 (2,8 min) |
| `ADE_UPDATES_STEPS="signer web e2e" ADE_E2E_PORT=32240 test-updates.sh W/app/Agent.app` | Kod 0, 94 s. signer: 27 testów OK (35,2 s); web: 2 pliki, 14 testów; e2e: 7/7; „ok the built app is as it went in”, „ok nothing new beside the built app” |
| `ADE_UPDATES_PYTHON=/usr/bin/python3 ADE_UPDATES_STEPS=signer test-updates.sh` | Python 3.9.6: 27 testów OK (25,5 s) |
| `ADE_UPDATES_STEPS=e2e test-updates.sh` bez aplikacji | Kod 2, komunikat użycia |
| Po każdym przebiegu | Brak procesów z `W`, brak katalogów `ade-t3-updates-*` i domów `ade-t3-e2e-*` w `W/t`, paczka bez zmian |

Krok `rust` nie był uruchamiany (zakaz `cargo`). CI uruchamia `cargo test -p ade-tauri --release --locked`, tylko na
Linuksie.

### Ograniczenia

- **Tylko macOS arm64, paczka ad hoc.** Bez Developer ID nie da się przejść ścieżki pozytywnej: pobranie z poprawnym
  podpisem, instalacja (zamiana w przód), restart do nowej wersji. Odmowa na macOS wynika z braku Developer ID, tak jak
  w produkcji.
- **Windows i Linux nie były uruchomione** (brak dostępu), więc testy nie dowodzą zgodności tych systemów. Kod ich
  ścieżek jest napisany, ale żadna z nich nie biegła:
  - zip z `tar.exe -a`;
  - kopia `node.exe` jako `agent.exe` z `NODE_OPTIONS` (założenie: `process.argv0` to pełna ścieżka uruchomienia);
  - restart PowerShell z odroczoną zamianą i `Start-Process` atrapy;
  - kopia instalacji przez twarde dowiązania lub kopię (na runnerze Windows `D:` → `C:\…\Temp`, czyli kopia ok.
    350 MB);
  - Linux: kopia z dowiązaniami do setuid `chrome-sandbox`.

  Pierwszym dowodem będzie przebieg CI na `windows-latest` i `ubuntu-24.04`. Największe ryzyko widzę w teście 7 na
  Windows (`Move-Item`, gdy pomocnicze procesy CEF pierwszego startu jeszcze wychodzą; skrypt ponawia 40 × 500 ms).
- **Brak prawdziwych danych użytkownika.** Profile to nowe domy z zasianymi ustawieniami i indeksem. „Profil” to
  `localStorage` CEF domu testowego.
- **Brak starszego wydania.** Rekordy instalacji odtwarzają stan, jaki zostawia instalacja, ale aktualizacji z
  prawdziwego 0.1.137 nie było.
- **Prawdziwa zamiana z poprawnym podpisem na kluczu testowym jest niemożliwa bez zmiany kontroli produkcyjnej.**
  - macOS wymaga `anchor apple generic` + Developer ID OU `N529W98U62`. Własny CA nigdy nie spełni
    `anchor apple generic`.
  - Linux i Windows sprawdzają wkompilowany `RELEASE_KEY`. Wariant z innym kluczem wymaga osobnej budowy (`cargo`,
    zakazane).
  - Zamiast tego test 7 wykonuje prawdziwą drogę powrotu na prawdziwej binarce. Zamianę w przód (`install`) pokrywają
    tylko testy jednostkowe `install.rs`.
- **Ślady poza `W`.**
  - Test 7 przez `open -n` rejestruje atrapę `com.rokartur.agent.e2e-previous` w bazie Launch Services użytkownika
    Studio. Ścieżka po teście nie istnieje.
  - AppKit pisze `com.rokartur.agent.savedState` w `DARWIN_USER_TEMP_DIR`, jak przy każdym e2e paczki.

### Ustalenia dla orkiestratora (zmiany produkcyjne, nie wprowadzone)

1. **Wyścig w pigułce aktualizacji (potwierdzony; naprawiony w rundzie 2).**
   - Mechanizm: `update_download` (`ade/tauri/src/updates.rs:457`) uruchamia wątek pobierania i od razu zwraca
     `updater.state()`. `UpdatePill.act` (`ade/web/src/update-pill.tsx`) robi `apply(await downloadUpdate())`. Gdy
     pobranie zawiedzie, zanim UI obsłuży odpowiedź, starsza odpowiedź (`available` bez błędu) nadpisuje stan ze
     zdarzenia. Panel znów pokazuje „You have X” i „Download”, a komunikat błędu znika. W produkcji tak kończy się np.
     natychmiastowy błąd `curl` bez sieci.
   - Pomiar (sonda poza repo): przy starcie przyciskiem błąd zniknął w 8 z 20 prób; przy `invoke` (same zdarzenia) w 0
     z 20.
   - Ten sam wzorzec mają `update_cancel` i `update_cli_start`. Ta druga zwraca `running`, choć wątek mógł już
     wyemitować `failed`, więc About może utknąć na „running”. Tego nie zaobserwowałem.
   - Propozycja: licznik `revision` w `UpdateState`/`CliUpdate`, zwiększany przy każdym `set`. UI zachowuje stan z
     najwyższą rewizją, zarówno w nasłuchu, jak i w `apply`. Po poprawce test 1 może kliknąć przycisk.
2. **Weryfikacja aktualizacji zależy od `PATH` (potwierdzone, bezpieczeństwo; naprawione w rundzie 2).**
   - Mechanizm: `stage.rs` uruchamia `codesign`, `plutil`, `zipinfo` i `ditto` po nazwie, na Linuksie także `tar`.
     `main.rs:172–178` przy starcie z Findera/Docka (`cwd == /`) przejmuje `PATH` powłoki logowania.
   - Sonda w izolowanej kopii (zatrzymana na pobraniu, nic nie zainstalowano): ten sam pakiet ad hoc z systemowym
     `PATH` kończy się „Refused the update, its signature is not Agent's”. Z `codesign` zwracającym 0 na początku
     `PATH` jest `downloaded 9.9.9`, ze stagingiem `.Agent-update-9.9.9` gotowym do instalacji.
   - Skutek: proces działający jako użytkownik może podłożyć `codesign` (np. w `/opt/homebrew/bin`, zwykle przed
     `/usr/bin`). Wtedy sam Agent zainstaluje dowolny pakiet z właściwym identyfikatorem, z pominięciem ochrony App
     Management.
   - Propozycja: ścieżki bezwzględne `/usr/bin/codesign`, `/usr/bin/plutil`, `/usr/bin/zipinfo`, `/usr/bin/ditto`;
     na Linuksie `/usr/bin/tar` (Windows już używa `%SystemRoot%\System32\tar.exe`). Do tego test jednostkowy, że
     `run` nie dostaje gołej nazwy.
3. **Luka CI (CI nie zmieniałem).** Testy Rust `ade-tauri` biegną tylko na Linuksie. Gałąź Windows `install.rs`
   (`restore` → odroczona zamiana, `relaunch_command` w PowerShell) i gałąź macOS nie były dotąd wykonywane w CI.
   Test 7 wykona je na wszystkich trzech runnerach. Jeśli padnie na Windows, najpierw sprawdzić skrypt PowerShell oraz
   założenie testu o `process.argv0` atrapy.
4. **Drobne.** Komentarz w `main.rs:172` mówi, że `open` uruchamia aplikację ze środowiskiem launchd. Sonda na macOS
   27.3: aplikacja z `open -n` dostała `HOME` wywołującego i `cwd` `/`. Restart po aktualizacji dziedziczy więc
   środowisko poprzedniego procesu. Nieszkodliwe, ale komentarz jest nieścisły.

### Do sprawdzenia przez orkiestratora

```sh
cd ade
ADE_UPDATES_STEPS=rust scripts/test-updates.sh   # cargo test -p ade-tauri updates:: z ADE_UPDATES_PYTHON (nie uruchamiałem)
scripts/test-updates.sh dist/tauri/Agent.app      # pełny zestaw; ADE_E2E_PORT, gdy 29630–29693 są zajęte
```

W CI e2e biegnie jak dotąd (`ADE_APP=$exe bun run e2e`). Plik sam robi kopię instalacji i nie potrzebuje zmian w
`tauri.yml`.
