# Kontrakty CLI, serwera sesji i edytora

## Zakres sprawdzenia

Przed przebiegiem zakładam, że uruchomienia z potoku, edytora, terminala i okna korzystają z tych samych uprawnień, narzędzi i dzienników. Sprawdzam osobno treść obu strumieni i kod wyjścia, kolejność i adresata ramek, zapis na dysku, zachowanie po przerwaniu procesu oraz ponowne dołączenie bieżącego i starszego klienta. Błąd nie może rozpocząć fikcyjnej tury. Oczekuję, że aktywna sesja przekaże dołączającemu klientowi aktualny rozmiar kontekstu i znany koszt również po zmianie modelu lub ponownym wczytaniu z dysku. Wyłącznie rzeczywiste testy protokołu mogą zamknąć przypadki protokolarne. Zrzuty, porównania widoków, podpisane wydania oraz platformy wymagające oddzielnej maszyny pozostają osobnymi warunkami.

Przypadki używają binarki z drzewem testowym, lokalnych projektów Git, tymczasowych katalogów domowych, serwera modelu na interfejsie pętli zwrotnej i sztucznych danych. Nie instalują usługi systemowej na komputerze użytkownika, nie przeprowadzają aktualizacji ani nie logują do prywatnych kont.

## Odtworzenie na Studio

Próby wykonano 20 grudnia 2026 na Mac Studio z macOS 27.3 arm64, w kopii zmian roboczych z rewizji `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af`. Terminal i procesy sterowane przez testy dostają własny HOME. Dane dostawców pochodzą z atrap na interfejsie lokalnym. Uruchomienia deweloperskie nie mają `AGENT_RELEASE`. Ustawiono Rust 1.100.1, `CARGO_BUILD_JOBS=2` i `RUST_TEST_THREADS=2`. Poniższe polecenia należy uruchamiać na Studio w odrębnym katalogu, po ustawieniu testowego HOME oraz katalogów narzędzi Cargo i Rustup.

```sh
cd cli
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
cargo test --locked --test acp serve::
/opt/homebrew/bin/python3 -B -u ../plans/ade-t3-evidence/cli-pty.py target/debug/agent
cd ..
/opt/homebrew/bin/python3 -B ade/scripts/parity.py --capture --bin cli/target/debug/agent --scratch "$scratch"
```

Ostatnie polecenie wymaga osobnego `$scratch`, w którym może usunąć własne katalogi `home-cli`, `home-tui` i `work`. Do odczytu ekranu użyto tmux 3.8a rozpakowanego w katalogu próby. Przechwycone `cli-help.md` i `cli-tui.md` potwierdzają stan odniesienia CLI. W tabeli zachowań każdy wiersz ma osobny test działania. Wiersze z wynikiem częściowym wymagają opisanych dodatkowych prób.

| Artefakt lub przebieg | Wynik | SHA-256 |
|---|---|---|
| `cli/target/debug/agent` | 0.1.142 dla arm64, przebieg 14 | `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` |
| Spis źródeł CLI | 181 plików | `565b06c441d50479cec33ce854e6cc63f1109812d16ca420ecf9d9a48b822abc` |
| `full-14.log` | Format i Clippy zakończyły się kodem 0. W testach 931 jednostkowych i 85 integracyjnych zaliczonych, 4 standardowo pominięte | `986db0d093cdde111406dc3bcbd02ad58d0c1aa87462e056f83fdf7228a932fb` |
| `serve-14.log` | Ponowne 46 z 46 testów serwera | `2274410d68a4dfec5ff2edb51b8b5d3d89b54d8d32e347fc17227348f1ae16ed` |
| `cli-pty.py` | 6 z 6 prób na tej samej binarce w `pty-10.log` | `410a406c7341174de6da9ac10dea314e1422dc06ffc0ee9484d3ab0c614c206e` |
| `pty-10.log` | Wynik sześciu prób skryptu `cli-pty.py` | `4ae92fa228ca32e80d6a55716ef643f255db00fcbd24bb3b5f1bbae3e4ba5a7e` |
| `studio-core10c.log` | ADE Core 0.1.138, 21 z 21 testów adaptera attach. W całym przebiegu 375 zaliczonych, 6 pominiętych i 1 nieudany poza adapterem | `cad3f3b97ad88c3d63135e283dc3748fe3c8ca79db7a0353cab4d00b479a395b` |
| `studio-core10d.log` | Powtórzenie ADE Core 0.1.138. Wszystkie 21 testów adaptera attach przeszły. Cały zestaw zakończył się wynikiem 376 zaliczonych, 6 pominiętych i 0 nieudanych | `676415d56ac2b56c270f33ffc68bc2f4dbdf9ed9e0a314d573ecae16a10a809d` |
| `ade_core-9f6e985b2a99fcd8` | Program testowy Rust ADE Core w katalogu kompilacji | `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` |
| `nav9/dist/tauri/ADE-macos-arm64.zip` | Pakiet odniesienia ADE 0.1.138 | `6757f9a1ef9de3f992c9107bb94eca377771f843a7020940d71213e129e4d002` |
| `nav9/dist/tauri/Agent.app/Contents/MacOS/ade-tauri` | Plik wykonywalny tego pakietu | `4cd94c77921a8b0e8aef506ec8753cd2e673dc7482f6be517727cf5a6a25e63a` |

Kolejne próby wykonano na tej samej maszynie 20 grudnia. Przebieg 24 objął prywatne rozmowy, przekazywanie autora zmian w pliku i odzyskanie rozmowy po restarcie. Przebieg 28 powtórzył te testy i dodał obsługę listy sesji, pustych rozmów docelowych i rozpoznawania odpowiedzi panelu. Przebieg 33 dodał sprawdzenie uprawnień po ponownym uruchomieniu, źródła poświadczeń aktualizatora, zapisy ze skryptów i cel w trakcie tury. Przebieg 39 powtórzył zestaw z przesyłaniem wątków, odczytem poprzedniej rozmowy, zgodami na zapis pliku na hoście oraz załącznikami w odpowiedzi na pytanie. Kontrole formatowania i Clippy zakończyły się kodem 0. Zrzuty tekstowe `cli-help.md` oraz `cli-tui.md` podają własne sumy kontrolne.

| Przebieg | Artefakt lub wynik | SHA-256 |
|---|---|---|
| 24 | 181 plików źródłowych | `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224` |
| 24 | CLI 0.1.142 | `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` |
| 24 | Program testów jednostkowych | `1a45d95a4bdd15e86a5c83d2818ec7787891c3d56d197d1e128ce9ca5518fa5e` |
| 24 | Program testów integracyjnych ACP i serwera | `396d0b7eac2439bad64f9ea8beb01076ce8f148a707ab98163c2c05a5b0024cc` |
| 24 | `full-24.log` obejmuje 936 zaliczonych testów jednostkowych, 4 pominięte i 94 zaliczone integracyjne | `e471be45f8512b06ced7de2ca11f5d5d861280807c1ea5b08884e8660a98769b` |
| 24 | `serve-24.log` potwierdza 54 z 54 przy powtórzeniu | `506ee6a76769407b1c1d3802356aa9a1b1580172c20f828230a707a452da2d9e` |
| 28 | 181 plików źródłowych | `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc` |
| 28 | CLI 0.1.142 | `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` |
| 28 | Program testów jednostkowych | `85cc21ea5fd0a39032f8715e495ede4fd2ac12af6c503003dc331247e852bb0f` |
| 28 | Program testów integracyjnych ACP i serwera | `d3a232369d46b8f95647c7ae4a62fdbdeca0d820d28e91d4a10c96756e9ba079` |
| 28 | `full-28.log` obejmuje 936 zaliczonych testów jednostkowych, 4 pominięte i 97 zaliczonych integracyjnych | `a0d7fa24eef466b9eef0507053f061bf7882aff34f0a755ea43077d4ed99f4b0` |
| 28 | `serve-28.log` potwierdza 57 z 57 przy powtórzeniu | `606b3826a7141f43385c3ce4af323f5dc4c7d8c0ec210cf432f2be77d6168c8f` |
| 28 | `pty-11.log` obejmuje 6 z 6 prób terminala, w tym 59,2 s oczekiwania na zamknięcie bezczynnego procesu | `a3dcb06372505df29ecb00243f24f5035b887f638ef4e67660e7c57bdb648f1f` |
| 28 | `window-meta28.log` potwierdza 30 z 30 testów w grupach `Protocols`, `Commands`, `LiveCaptures` oraz `Units` skryptu `parity_test.py` | `4e0edcbb8c14bfd8471ef170446ec6ad3f47f6f505339df0e4ccb6d389806c53` |
| 33 | 181 plików źródłowych | `b1bdac99a83663050fe7fb1c10b58722b4b9b681b58698a831832384bdd0ff90` |
| 33 | CLI 0.1.142 | `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e` |
| 33 | Program testów jednostkowych | `8f85e08b06c660d329280022eb954ccbcc6a7ccb084192797081ff6529448533` |
| 33 | Program testów integracyjnych ACP i serwera | `8183fc427ae3f2f399d0c384584bdb7e2f6cbb52db6c0f3fcb795257091c2e48` |
| 33 | `full-33.log` obejmuje 937 zaliczonych testów jednostkowych, 4 pominięte i 100 zaliczonych integracyjnych | `64a15bba15c44ad309b0b94e5f6e3cfb8513c177d651d06f6aa8175b5c7a7d21` |
| 33 | `serve-33.log` potwierdza 60 z 60 przy powtórzeniu | `f036b99a37711b2194f57b10cce0897e532512d643fb8b7d13aa2caebd6d75eb` |
| 33 | `pty-12.log` potwierdza 6 z 6 prób terminala, w tym 59,3 s oczekiwania na zamknięcie bezczynnego procesu | `df5f6cc0f3ebb6099ff73e7c5d076e59d83f531caaea96f04f292b107d23bfac` |
| 36b | 195 plików źródłowych | `f86124074659202afa1e4b5f674fffa77e642911aa67a375047bd1041f8b2379` |
| 36b | CLI 0.1.142 | `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a` |
| 36b | Program testów jednostkowych | `92e73bfd13c5f42a96c321da3a790acc9a05b11098553658e0ef22108e92ea86` |
| 36b | Program testów integracyjnych ACP i serwera | `8d4cdbab8af7caf6d18c6423cae885600b760dd379a56c077ee0c8b4450ba558` |
| 36b | Program testów usługi | `af333f3e9d2b2a0fafd2e1bc3296ee6f915703fde6da41b95cafb65251396eff` |
| 36b | `full-36b.log` po formacie i Clippy. Zaliczone 971 jednostkowych, 112 integracyjnych i 6 testów usługi. Cztery standardowo pomijane | `55d85ca6abde9433b0752e54257b2e86afe4e0be34b695b55377a09737593ae0` |
| 36b | `serve-36b.log` potwierdza 72 z 72 przy powtórzeniu | `307f1cb84d21b6fa0064ad88f073d53543c1f39c48a3659a578d38697cbbb85d` |
| 39 | 201 plików źródłowych | `d8798a35138ebfaca906fa921cc78ef5c49b5876a92f7969a3415d5c0bca4bd7` |
| 39 | CLI 0.1.142 | `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` |
| 39 | Program testów jednostkowych | `db494122841c53be921a01151a03e23c8f9108641df54fe7b155bd2a5a1d675e` |
| 39 | Program testów integracyjnych ACP i serwera | `c25ec3329b684e1db66549eb1616128b0ab09d84545591ceaa93b7714c0fc100` |
| 39 | Program testów usługi | `af333f3e9d2b2a0fafd2e1bc3296ee6f915703fde6da41b95cafb65251396eff` |
| 39 | `full-39.log` po formacie i Clippy. Zaliczone 988 jednostkowych, 121 integracyjnych i 6 testów usługi. Cztery standardowo pomijane | `b91292bfb3cff5f9f65353a7f414cb6bff04011202bf5baa5c5430c3fa0415b0` |
| 39 | `serve-39.log` potwierdza 81 z 81 przy powtórzeniu | `880d19a31043187cd2ea20a02ca8470fdb65c0c6276865eb42d10dcf256543b2` |
| 39b | `contracts-mutations39b.log` w kopii po odtworzeniu bloków `--summary` i `--counts`. Kontrola `--full` bez błędów oraz 31 z 31 testów `Protocols LiveCaptures Commands Units` | `12c470d9d8df5a04f2841bcd6dabb00eab3383bc829ab651379cd7462c8fa86c` |
| 41 | 203 pliki źródłowe CLI | `c6ae1b3559dec9a201aa21d4840ac30f9a4f98cc199244081daa3d8de73a93a5` |
| 41 | CLI 0.1.142, testy okna używają jego kopii `agent-p41c` | `2cd6840ec0266976eca14ae81fea207629255eed4e152b5d9cdb6cf92eab8789` |
| 41 | Program testów jednostkowych | `1414e687c685c48c465dd165dbd4af7feeeff8c9e291b4510e38431cbaa7223d` |
| 41 | Program testów ACP i serwera sesji | `1297a31999ee972413b758ee15ad7c2981b46e3d9e922d50682b947a3d8e5175` |
| 41 | Program testów usługi | `af333f3e9d2b2a0fafd2e1bc3296ee6f915703fde6da41b95cafb65251396eff` |
| 41 | `fmt-41.log` bez różnic, kod 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` |
| 41 | `clippy-41.log`, kod 0 przy `--all-targets --locked -- -D warnings` | `dacdadbad275278aedcda72c003f544704160aeaf6cb7d9f27c3b9f7f77a281d` |
| 41 | `full-41.log` obejmuje 989 zaliczonych jednostkowych, 124 integracyjne i 6 testów usługi. Cztery standardowo pomijane | `5688d9efb969a896709015cba4e25c77de1d082916c9c7b0faecf4ec9dd10293` |
| 41 | `serve-41.log` potwierdza 84 z 84 przy powtórzeniu | `18b36f8eeaed50360c36d88aae43ee71b7349225b1c8589beec6ef6aab0d45ba` |
| 41 | `fullcore41b.log` dla ADE Core 0.1.138, 407 zaliczonych i 6 pominiętych z `--features specta` po ustawieniu lokalnej tożsamości Git w środowisku testów | `ab3c1a405689d2efb7d651ff1e3da13547e937adecfeddd0c92de9d79edba11c` |
| 41 | `clippycore41.log` dla ADE Core z `--features specta --all-targets --locked -- -D warnings` | `f7eea99294ddd4a0e3965ff3b3d0188b728b5b7167947f8a4a4456b61d27775b` |
| 41 | Program testów ADE Core | `96269e2d8837d65b8eba5b2cea0b59d5a1d5b3dbacb369aaf509959b0d2d7fd0` |

Spis źródeł to posortowane według ścieżki pliki `Cargo.toml`, `Cargo.lock`, `src/**` i `tests/**` względem `cli/`, bez `.DS_Store`. Każdy wiersz zawiera szesnastkowy SHA-256 treści, dwie spacje, ścieżkę i LF. Podana suma obejmuje tę listę. Stałe nazwy testów poniżej odpowiadają funkcjom w `cli/tests/acp.rs`, `cli/tests/serve/`, modułach testowych w `cli/src/` oraz w `ade/core/src/agents/attach.rs`. Powtórzenie konkretnego testu wymaga podania nazwy jako filtra `cargo test --locked` w katalogu właściwej paczki. Testy z adaptera uruchomiono w zestawie `ade-core` w osobnej kopii na Studio. W pierwszej próbie 10c jedyny nieudany test dotyczył blokady harmonogramu w `wake::tests::a_busy_schedule_file_does_not_consume_a_run_or_lose_future_fields_on_retry`.

Logi CLI w chwili próby znajdowały się w `/tmp/ade-t3-6517.S7fUck/agent-cli/logs`, a log rdzenia i pakiet w `/tmp/ade-t3-6517.S7fUck`. Są to katalogi tymczasowe. Trwały zapis zawiera wynik, wartości oczekiwane i kroki testów. Pominięte próby CLI wymagają kont dla ewaluacji modelu i recenzenta oraz modeli Whisper dla wideo i głosu. Żaden wynik poniżej nie korzysta z tych prób. Nazwa i skrót paczki okna wskazują punkt odniesienia. Testy protokołu korzystają bezpośrednio z CLI i adaptera Rust i nie rozstrzygają wyglądu gotowego interfejsu.

## CLI-01

**Terminal i serwer**

Wiersze: CLI-01, CLI-02, CLI-05, FLG-07

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `piped_prompts_model_aliases_and_json_usage_keep_their_public_format`

Kroki: Uruchomić CLI pod PTY 160×50 w tymczasowym projekcie. Przekazać tekst po `--`, odłączyć terminal, przyłączyć go po prefiksie, zamknąć sesję i powtórzyć przyłączenie z pliku. Z `-r` wybrać tę samą rozmowę. Uruchomić dwa serwery bez terminali, zakończyć wybrany między wyświetleniem listy a Enter. Sprawdzić tę samą listę i flagi przy potoku oraz błędnych kombinacjach.

Wynik: Serwer dostał dokładnie `--help as text` w katalogu projektu. W potoku tekst i stdin rozdzielają dwie nowe linie. Terminal rozróżnił przypadki braku TTY, nadmiarowego argumentu i zakończonego procesu. Karta sesji zachowała `started_by` i `title`, terminal pokazał notatkę `--placed` oraz brak `--missing-cwd`. Minutowy limit zakończył proces po około minucie, ponowny `attach` odzyskał odpowiedź z dysku. Proces z limitem 0 pozostawał czynny. Niedozwolone połączenia `serve` i `-r` z trybami nieinteraktywnymi kończyły się walidacją przed startem.

## CLI-16

**Parser i modele**

Wiersze: CLI-16, FLG-01, FLG-02, FLG-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `both_effort_flags_apply_the_selected_level_to_the_request`, `piped_prompts_model_aliases_and_json_usage_keep_their_public_format`, `a_window_session_round_trips_through_print_json_and_headless_without_changing_their_output`

Kroki: Porównać `-h` z `--help` i sprawdzić `--version`, błędną flagę, brak wartości oraz nieobsługiwany poziom. Wysłać żądania z obiema nazwami flagi i siedmioma poziomami. Zbadać odpowiedź JSON po odczycie pliku i po odmowie modelu.

Wynik: Pomoc zawiera działy Commands, Flags i Examples, a wersja zwraca `agent 0.1.142`. Sukces, błąd wykonania i walidacji mają odpowiednio kody 0, 1 i 2. Próby starych nazw puli wskazały przemapowane identyfikatory Claude, Codex i Grok. Oba warianty wysiłku obsłużyły off, minimal, low, medium, high, xhigh i max. Dla wymuszonego modelu po dwóch turach i jednym wywołaniu Read jeden obiekt JSON zawierał id pliku, model, 200 tokenów wejścia, 20 wyjścia, oba pola cache równe 0 i `Read.`. Przy odmowie pozostał obiekt `error` i kod 1.

## CLI-10

**Recenzent i uprawnienia**

Wiersze: CLI-10, FLG-03, FLG-11

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `print_permissions_and_auto_reviews_control_the_real_tool`, `failed_print_leaves_only_a_header_and_no_visible_thread`, `the_reviewer_scores_saved_cases_and_reports_bad_input_before_contacting_the_model`, `decide_keeps_the_permission_order`, `fetching_urls_needs_permission`, `subagents_need_permission`, `check_permission_asks_once_per_grant_and_a_closed_reply_denies`

Kroki: Przeprowadzić jeden zapis pliku i komendę Bash w katalogu testu z każdym trybem. Porównać stderr, stdout i system plików. Powtórzyć `-p` bez konta, z dziennikiem i bez niego. Podać recenzentowi dwa syntetyczne przypadki o przeciwnych oczekiwaniach, pusty plik i błędne `--runs`.

Wynik: W `--ask` operacje wymagające zgody odrzucono, a `--accept-edits` dopuścił zapis bez zgody na Bash. Aliasy pełnego dostępu uruchomiły komendę w projekcie. W `--auto` zaakceptowana operacja wykonała się, a zbyt długi opis spowodował odmowę. Postęp i decyzje trafiły na stderr. Bez modelu kod 1 i `No provider listed any model.` poprzedzały koniec procesu. Pozostawiony nagłówek nie pojawił się w `connect --sessions`, a `--no-session` nie utworzył pliku. Recenzent trafił jeden z dwóch przypadków po trzech domyślnych i po dwóch jawnie wybranych powtórzeniach. Pusty plik i `--runs 0` odrzucono.

## FLG-05

**Tryby potomne**

Wiersze: FLG-05, FLG-12, FLG-13, FLG-14, FLG-15, FLG-16

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `subagent_stdin_tools_and_outbox_follow_the_headless_protocol`, `explore_and_web_children_have_different_tools_and_a_script_makes_no_model_request`, `the_tool_allowlist_reaches_every_noninteractive_provider_request`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`

Kroki: Porównać narzędzia w żądaniach odbieranych przez lokalną atrapę dostawcy. Podać wierszowe wejście JSON `--headless --parent`, puste wejście oraz tekst spoza JSON. Uruchomić skrypt zwracający stały napis i ograniczyć zestaw narzędzi `--tools` we wszystkich dozwolonych trybach.

Wynik: Sekwencja `session → tool → message → usage → done` zawierała ścieżkę dziennika, wiadomość do `main`, czas i sumy tokenów. Błędne wejście dało komunikat błędu, a narzędzie wymagające zgody nie stworzyło pliku. Zwykły subagent nie dostał narzędzi delegacji, pytań, sieci, planu ani worktree. Eksploracja widziała tylko Grep i Read bez instrukcji stylu. Wariant web dostał WebFetch, natywny web_search i GetSearchContent. Skrypt zwrócił `script answer` bez dalszego żądania do dostawcy. Ograniczony zestaw trafił do żądań ACP, print, JSON i headless. Niedozwolone kombinacje zwróciły kod 2.

## FLG-06

**Dane sesji**

Wiersze: FLG-06, FLG-09, FLG-10, JRN-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `continue_is_local_to_the_directory_and_resume_accepts_a_unique_prefix`, `extra_directories_and_picker_settings_are_saved_per_session`, `restarting_uses_the_current_catalog_and_explicit_flags_and_never_raises_permissions`, `no_session_never_saves_window_or_terminal_input_to_history`, `failed_print_leaves_only_a_header_and_no_visible_thread`

Kroki: Utworzyć rozmowy w dwóch katalogach, kontynuować przez `-c`, wznowić po prefiksie i sprawdzić identyfikatory. Przekazać dwa katalogi, zmodyfikować listę przez `/workspace`, zmienić model, wysiłek i tryb. Ponowić po restarcie i ze zmienionym katalogiem modeli. W osobnym uruchomieniu `--no-session` sprawdzić polecenia zależne od pliku.

Wynik: Kontynuacja wróciła do ostatniej rozmowy właściwego katalogu. Zapisane opcje i dodatkowe katalogi zostały odczytane. Jawne flagi zachowały pierwszeństwo, brakujący model nie został wymuszony, a odczyt nie podniósł uprawnień. W trybie prywatnym `/session` zgłosiło brak zapisu. Kopiowanie ścieżki i przeniesienie odmówione. Terminal i okno nie dopisały historii.

### Prywatne połączenie, potomkowie i załączniki

Wiersz: FLG-10

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `private_clones_and_resets_stay_in_memory_on_every_client_and_reconnect`, `private_sessions_keep_child_tasks_and_attachments_out_of_saved_threads`, `no_session_never_saves_window_or_terminal_input_to_history`

Kroki: Rozpocząć `serve --no-session`, połączyć dwa okna i klienta starszego protokołu, anulować i następnie potwierdzić `/clone` i `/clear`. Po zmianie identyfikatora wrócić do procesu i porównać historię z wejściem dostawcy. W oddzielnej sesji wysłać kontekst, dokument oraz obraz i uruchomić subagenta, spróbować go wznowić i przenieść całą rozmowę przez `/move`. Sprawdzić zawartość plików w testowym `.agents`.

Wynik: `private:true` poprzedzało odtwarzanie. Po `/clone` rozmowa zachowała treść pod nowym ID. `/clear` zmieniło ID i wyczyściło kontekst, a anulowanie pozostawiło rozmowę. W oknie pojawiały się nazwy obu plików. Model rodzica otrzymał pełne dane, model potomka otrzymał własne zlecenie bez załączników. Subagent startował bez zapisu, próba wznowienia podała ten powód. `/move` odmówiło przeniesienia. Test regresji przed zmianą wykrywał możliwość odzyskania dziecka z dysku. Po zmianie nie było zapisanego wątku ani prywatnych danych w plikach kontrolowanych przez test.

### Domyślne ustawienia i pusty wątek docelowy

Wiersze: FLG-06, JRN-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` (CLI)

Test: `clear_uses_the_terminal_defaults_in_both_saved_and_private_threads_but_clone_preserves_overrides`, `a_host_launches_and_stops_sessions_and_runs_a_private_subagent`, `failed_print_leaves_only_a_header_and_no_visible_thread`

Kroki: W katalogu z domyślnym `claude-sonnet-9` i wysiłkiem `medium` wybrać `claude-haiku-9` i `low`. Potwierdzić `/clone` i `/clear` dla rozmowy zapisanej i prywatnej. Przed wysłaniem pierwszej wiadomości ponownie pobrać `agent connect --sessions`, zweryfikować katalog i wznowić wskazany wątek. Na hoście odtworzyć indeks wersji 5 z wpisami pustych rozmów i niezmienionym czasem oraz rozmiarem plików.

Wynik: Przed poprawką nowa rozmowa zachowywała model źródłowy, później ginęła na etapie wyszukiwania. Po poprawce `/clear` używa wartości domyślnych, a kopia i źródło zachowują własne. Tryb `ask` i plik ustawień nie uległy zmianie. Indeks wersji 6 odróżnia zatwierdzony cel `window_target` o zerowej liczbie tur od niedokończonej próby. Host udostępnił wyłącznie zatwierdzony cel oknu, zwykła lista i `Session::info` nie pokazały pustych wątków.

## CLI-06

**Usługi i wydania**

Wiersze: CLI-06, CLI-08

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `the_plist_runs_the_listener_at_login_and_keeps_it_alive`, `the_unit_quotes_its_paths_and_spares_the_sessions_on_restart`, `the_remote_install_runs_the_hosts_agent_in_its_login_shell_and_refuses_an_old_release`, `a_download_that_differs_from_the_published_sum_is_refused`, `channel_picks_the_newest_release_it_follows`, `a_start_checks_at_most_once_a_day_per_channel`

Kroki: Na danych testowych sprawdzić generowane definicje usług, polecenie instalatora, wybór wersji, czas ponownego sprawdzenia i błędną sumę. Wywołać `service invalid`, `update now` i `update` w kompilacji deweloperskiej.

Wynik: Częściowy. Zweryfikowano odmowy oraz tworzenie konfiguracji i wybór wersji. Build bez `AGENT_RELEASE` poprawnie odmówił samoaktualizacji. Do zamknięcia potrzebne są instalacja i cykl życia usługi w odizolowanych systemach, próba Windows, autoryzowany kanał wydania, potwierdzenie podpisu. Obsługę szkiców i kolejność źródeł poświadczeń potwierdzono osobno w ENV-07. Próby nie zmieniały instalacji na Studio ani prywatnych kont.

### CLI-06. Opcje ochrony i środowisko usługi

Wiersz: CLI-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. SHA-256 spisu 194 plików źródłowych w przebiegu 35 to `cd0257c6ad32268ae2232af52b8e43f38cf253bdd2fb004d96316bd91812583b`.

Wersja: CLI 0.1.142 dla arm64, Mac Studio z macOS 27.3. Wersja okna odniesienia 0.1.138.

SHA-256: `4b74f1677803be25fdde85a790a9160ee8172fb221c5c3d61b34f0c7b3eb342c` (CLI), `324625c4fa6de6c1290f3dfb609dcba9740c857a3473ef6ed21f856caca158f9` (log `help-protect35.log`), `1824563470f35de935db3ffba5a03e35db8d209f2ac05163d2478317df45ff69` (log `help-protect-reg35b.log`).

Test: `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `service::`, `CommandLine` w `ade/scripts/parity_test.py`.

Kroki: W testowym HOME uruchomić `cargo test --locked --test acp -- serve::cli::help_validation_and_runtime_failures_have_distinct_status_and_streams` oraz `cargo test --locked --bin agent -- service::`. Użyć polecenia przechwytywania z sekcji „Odtworzenie na Studio”, następnie z katalogu repozytorium wywołać `python3 ade/scripts/parity_test.py CommandLine`. Testy uruchamiają atrapę narzędzi systemowych z prywatną kopią katalogu instalacji. Oddzielny test wstawia testową flagę do kopii parsera `protect::flags`.

Wynik: Wcześniejsza pomoc pomijała `service protect [--undo] [--yes]` oraz `~/.agents/service.env`. Przed zmianą ekstraktor nie wykrywał dodatkowej flagi w zagnieżdżonym module. Po poprawce zaliczono test walidacji, wszystkie 21 testów usługi i wszystkie 6 testów grupy `CommandLine`. Próby obejmują odmowę nieznanej i powtórzonej flagi, ochronę nazw `HOME`, `PATH` i `AGENT_SERVICE_UNIT`, brak wartości w ostrzeżeniach, zapowiedź zapisów przed zgodą, odmowę zgody administratora oraz usuwanie tylko własnych ustawień. Na macOS rzeczywiste `agent service protect` kończy się odmową z wyjaśnieniem wymagania Linux i systemd. Weryfikacja rzeczywistej instalacji systemowej i porównania okna pozostaje oddzielna.

## ENV-07

**Sprawdzanie wydania z poświadczeniem i bez niego**

Wiersz: ENV-07

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `b1bdac99a83663050fe7fb1c10b58722b4b9b681b58698a831832384bdd0ff90`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e` (CLI)

Test: `release_checks_pick_the_first_available_credential_and_never_select_a_draft`, `channel_picks_the_newest_release_it_follows`

Kroki: Uruchomić `cargo test --locked --bin agent -- update::tests::` w `cli/` na Studio. Osiem procesów z wyczyszczonym środowiskiem i prywatnym katalogiem domowym wysyła żądania do własnego serwera HTTP na `127.0.0.1`. Na PATH jest wyłącznie testowy program `gh`, a w wariancie bez programu także on jest usunięty. Sprawdzić kolejność fikcyjnych danych, wartości puste, samą białą spację, kod błędu programu wypisującego tekst oraz całkowity brak poświadczeń. Odpowiedź zawiera szkic `v9.0.0` i publiczne wydanie `v0.1.1`. W kolejnych próbach zwrócić HTTP 401 i 403.

Wynik: Nadeszła najpierw wartość `GH_TOKEN`, przy jej braku wartość `GITHUB_TOKEN`, a po pominięciu obu poprawny wynik `gh auth token`. Programu pomocniczego nie wywołano, gdy wystarczyły zmienne. Pusta odpowiedź, jego niepowodzenie albo brak programu dały żądanie bez `Authorization`. Szkic został pominięty. HTTP 401 i 403 zwróciły numer statusu bez treści odpowiedzi i bez poświadczenia. Po każdej próbie plik ustawień z listą zaufanych projektów pozostał identyczny. Test obejmuje pobieranie informacji o wydaniu, bez pobierania paczki, użycia prywatnego konta ani zmiany instalacji.

## CLI-09

**Sprawdzenie kont przez proces CLI**

Wiersz: CLI-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `doctor_checks_just_the_selected_accounts_and_counts_failures`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`

Kroki: Wykonać `agent doctor` bez konfiguracji, z błędnym dostawcą, następnie z dwoma syntetycznymi kontami kierowanymi na usługę testową w pętli zwrotnej. Podać `--provider anthropic`, powtórzyć bez filtra, a w nowym profilu danych podstawić testowe konto subskrypcyjne. Sprawdzić zawartość obu strumieni, kod procesu oraz brak wartości sekretów.

Wynik: Częściowy. Przed pierwszym logowaniem CLI zwróciło `No saved account. Use /login.`. Dla nieznanego wyboru zwróciło składnię `agent doctor [--provider …]`. Filtr wskazał tylko poprawne konto Anthropic. Bez filtra proces podał na stdout `OK   anthropic` i `FAIL openrouter`, a na stderr `1 of 2 accounts failed.` i zakończył się z kodem 1. Subskrypcja otrzymała `5h 26%, 7d 91%` z kodem 0. Żaden wynik nie zawierał testowego klucza. Próby dotyczą samego CLI. Diagnostyka bazy w oknie i porównanie procedury naprawy z T3 Code pozostają do potwierdzenia w OPS-06.

## CLI-12

**Gniazdo aplikacji**

Wiersze: CLI-12, CLI-13, CLI-14, CLI-15

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `activity_and_status_reach_only_the_selected_window_socket`, `messages_tasks_and_gates_reach_the_peer_with_their_original_dependencies`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `outside_ade_the_hook_does_nothing`

Kroki: Podłączyć syntetyczne gniazda w tymczasowym HOME. Odebrać zgłoszenia hooków, statusu, wiadomości, zadania z zależnościami oraz pytania gate. Powtórzyć bez adresata i z błędną składnią.

Wynik: Częściowy. Sprawdzono rzeczywiste wejścia CLI, protokół na gniazdach i komunikaty błędów. Do zamknięcia potrzebne są obserwacja wskaźników aktywności, przyciętego statusu w wierszach okna, wiadomości oznaczonej jako pochodząca od innego agenta i kolejności pracy załogi po odpowiedzi użytkownika.

## SES-03

**Strumień sesji**

Wiersze: SES-03, SES-04, SES-05, SES-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `a_hello_of_another_protocol_is_refused_with_both_versions`, `a_new_window_gets_the_history_as_a_replay_and_then_each_event`, `a_window_that_reconnects_mid_turn_gets_every_event_once`, `a_killed_turn_preserves_previous_tool_results_and_a_subsequent_model_error_is_reported`, `steering_does_not_create_a_phantom_turn_or_change_the_queued_prompt_on_restart`, `user_messages_show_names_not_file_contents_or_context_live_and_after_a_process_restart`, `rejected_prompts_are_private_and_never_steer_or_steal_a_terminal_draft`

Kroki: Połączyć starsze `events` i bieżące okno z jednym serwerem, dołączyć terminal. Porównać numery sekwencji przy urwaniu połączenia i powrocie z poprzednim numerem, a później z odmiennym PID. Nadać tekst, obraz, plik, wiadomość kolejki i prompt terminala. Wymusić odmowę, anulowanie, brak modelu i błąd dostawcy.

Wynik: Hello poprzedza `session` i historię zamkniętą przez `live`. Niewłaściwa wersja podaje obie wersje, brak rozmiaru bez `events` kończy połączenie. Ten sam proces odesłał brakujące sekwencje po jednej. Inny PID zwrócił pełny zapis. Tekst użytkownika i nazwy załączników odróżniono od kontekstu przekazywanego dostawcy. Prompt zaakceptowany ma pojedynczą parę początku i końca, pole `by` wskazuje okno lub ma wartość null przy terminalu. Błąd modelu został zgłoszony i kolejna wiadomość doszła. Brak modelu, zajęta sesja, `/help`, `!pwd`, pusty lub uszkodzony blok dały prywatny błąd z numerem żądania. Szkic i załącznik terminala pozostały na miejscu.

### Dodatkowa próba prywatnej sesji

Wiersz: SES-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi obejmującymi rozróżnienie sesji prywatnej.

Wersja: CLI 0.1.142 dla arm64

SHA-256: `3eb8ba541a1688bfb70066a6dfbefc4f94f82efcf11cb9a4eaad5fba64efc3e2` (CLI)

Test: `private_clones_and_resets_stay_in_memory_on_every_client_and_reconnect`, `no_session_never_saves_window_or_terminal_input_to_history` oraz trzy testy z `tui::stream::tests`

Kroki: Dołączyć klientów `events` i `session_controls` do procesu `serve --no-session --ask` z podanym tytułem. Zlecić `/clear`, rozpocząć nową rozmowę przed potwierdzeniem, anulować i ponawiać wybór, odtworzyć przed i po `/clone` i `/clear`. Porównać aktywną kartę, pliki zwykłe w testowym `.agents`, listę sesji i żądania syntetycznego modelu.

Wynik: Przed zmianą w pierwszej linii sesji brakowało informacji o prywatności. Po zmianie wszystkie pięć prób przeszło. Znacznik `private: true` poprzedza historię oraz towarzyszy identyfikatorowi po jego zmianie. Lista nie zawiera tytułu prywatnej sesji. Zgoda innego klienta i wygasłe potwierdzenie zostały odrzucone. Kopia zachowuje treść modelu w pamięci, nowa rozmowa zaczyna się bez wcześniejszych wiadomości. W plikach tekstowych profilu nie znaleziono testowej treści ani tytułu. Osobno potwierdzono zapis tylko po jawnym eksporcie do wskazanego pliku Markdown. Próba dotyczy CLI oraz gniazda, bez wniosków o zapisie przez samą aplikację okna.

## SES-07

**Polecenia i opcje**

Wiersze: SES-07, SES-08, SES-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `reloading_a_template_publishes_its_hint_and_runs_it_only_once`, `choices_are_live_private_to_the_session_and_limited_to_offered_values`, `repeated_ids_never_start_another_action_and_private_errors_do_not_broadcast`, `a_managed_window_and_a_legacy_client_share_turns_but_never_control_replies`, `a_permission_picker_rechecks_the_exact_snapshot_from_that_connection`, `window_help_and_shortcuts_share_terminal_entries_even_while_a_turn_runs`

Kroki: Dodać i usunąć szablon i umiejętność, odświeżyć przez `/reload-skills`. Otworzyć `/help` i panele, wysłać nieznaną metodę i powtórzyć id w trakcie pracy. Zmienić model, wysiłek i tryb, w tym plan. Użyć katalogu z kontem i bez konta, ponowić podczas pracy i oczekującej kolejki. Porównać odbiorców odpowiedzi.

Wynik: Polecenia zawierają `exit`, zarejestrowane umiejętności i podpowiedzi szablonów. Po zmianie pozostałe okna z negocjacją otrzymują bieżące migawki bez `seq`. Odpowiedź i błąd wracają wyłącznie do nadawcy, a zajęte id zwraca `That request id is already in use.`. Powrót do sesji nie wykonuje poprzedniej komendy. Model bez dostępnego konta dostawcy nie pojawia się na liście. Niedostępne wartości oraz zmiana z aktywną turą lub kolejką zostały odrzucone. Plik ustawień globalnych pozostał bez zmian. W aktualizacji `_meta.agent.waitCommands` komendy czekające na koniec tury zawierają `rename-title-ai` i dynamiczne szablony oraz umiejętności. Akcje prywatne wtyczek nie trafiają do kolejki. Pusty profil daje w `/help` 64 pozycje, a pięć grup `/hotkeys` zachowuje kolejność i tekst każdego skrótu także w trakcie tury.

## SES-13

**Rozmiar kontekstu**

Wiersz: SES-13

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `usage_follows_the_current_catalog_and_survives_a_cold_replay`, `a_priced_model_reports_the_session_cost_and_the_turn_tokens`, `context_use_title_and_notices_reach_the_editor`

Kroki: Utworzyć turę, zmienić model z oknem 200 000 na wariant z nadpisaniem do 250 000. Zakończyć serwer, zmienić wartość na 300 000 i wrócić z dysku. Pobrać sekwencjonowane `usage_update` po doładowaniu katalogu. Zestawić wariant ze znaną ceną oraz bez niej.

Wynik: Przed poprawką odtworzenie i zmiana modelu pozostawiały nieaktualny rozmiar. Odpowiedzi `size` były kolejno równe 200 000, 250 000 i 300 000. Użycie po wznowieniu to estymata CLI dla wczytanej historii. Znany koszt zachował `amount` 0,375 i `currency` USD. Przy braku ceny `cost` nie występuje. Zmiana katalogu odświeża dane również u odbiorcy `events`. Zakres tego wiersza obejmuje pola i kolejność protokołu.

## JRN-01

**Nagłówek i zapis**

Wiersze: JRN-01, JRN-02

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `subagent_stdin_tools_and_outbox_follow_the_headless_protocol`, `list_reads_again_only_the_session_files_changed_since_the_last_list`, `a_manual_or_generated_title_reaches_connected_windows_the_picker_and_a_restart`, `a_killed_turn_preserves_previous_tool_results_and_a_subsequent_model_error_is_reported`, `a_session_whose_last_line_was_cut_short_loads_without_it`, `a_delayed_title_updates_an_idle_picker_and_never_takes_back_a_manual_name`

Kroki: Odczytać pierwszy wiersz JSONL oraz wpisy rodzica i zmiany tytułu. Sprawdzić `connect --sessions` przy otwartym i zamkniętym pliku. Zatrzymać serwer w trakcie drugiej tury po wysłaniu pytania o zgodę. Po wznowieniu porównać oryginalny prefiks pliku, transkrypt i żądanie wysłane do dostawcy.

Wynik: Nagłówek ma id, katalog, model i czas. Subagent wskazuje rodzica. Tytuł zapisany przez okno, terminal i ponowne generowanie jest taki sam w aktywnej karcie, indeksie i po restarcie. Pierwsza tura pozostawiła cztery wiadomości obejmujące wywołanie Read i jego wynik. Przed zamknięciem na dysku był także nowy prompt i jego wywołanie. Wcześniejsza odpowiedź występuje w odtworzeniu raz, narzędzie bez zgody nie wykonało się. Uszkodzony końcowy wiersz nie usuwa wcześniejszej historii. Gdy odpowiedź o nazwie nadeszła po bezczynności, karta i terminal dostały ten sam tytuł. W drugim przebiegu nazwa nadana między zleceniem a odpowiedzią zachowała pierwszeństwo.

### Blokada przy szybkim wznowieniu

Wiersze: JRN-01, JRN-02

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `an_inherited_descriptor_never_keeps_a_closed_session_locked`, `plugin_events_follow_clear_resume_and_account_replacement_even_when_model_lists_fail`

Kroki: Pozostawić otwarty duplikat deskryptora sesji na czas zmiany wątku. Najpierw porzucić jedną z dwóch referencji do sesji, następnie drugą i wznowić rozmowę przed zamknięciem samego deskryptora. Powtórzyć w TUI z czyszczeniem i przejściem do poprzedniego wątku.

Wynik: Przy równoległym uruchamianiu testów poprzednio pojawiał się osobny identyfikator mimo zamknięcia wątku. Po korekcie aktywna kopia sesji utrzymuje blokadę. Sam odziedziczony deskryptor nie blokuje wznowienia pod tym samym identyfikatorem. Wznowiona rozmowa nadal jest zablokowana dla pozostałych procesów, także po zamknięciu starego deskryptora.

## JRN-03

**Cofanie i kompakcja**

Wiersze: JRN-03, JRN-04, JRN-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `a_managed_window_and_a_legacy_client_share_turns_but_never_control_replies`, `resuming_restores_the_latest_goal_and_plan_and_moving_resets_both_checkpoint_lists`, `resumed_session_drops_rewound_messages_and_their_checkpoints`, `a_resumed_session_can_rewind_to_a_prompt_the_compaction_summarized`, `compacted_history_starts_with_the_summary`, `a_manual_todo_edit_survives_an_immediate_restart_without_adding_a_prompt_to_replay`

Kroki: Zapisać zmianę śledzonego pliku przez Bash i niezależną zmianę ręczną. Cofnąć turę z plikami, porównać dziennik i katalog. Wznowić historię z miejscem cięcia, streszczeniem, celem i trzema wariantami planu. Skopiować sesję podczas zmiany katalogu i ponownie otworzyć. Zmienić zadanie użytkownika i przerwać proces przed kolejnym promptem.

Wynik: Cofnięcie zachowało niezależny plik. Dziennik zawiera `tool_checkpoint` i `rewind`. `checkpoints_reset` wyczyściło listę narzędzi i plików w nowym katalogu, a oryginał zachował oba wpisy. Odtworzono cel z licznikiem, stany drafting, ready z treścią oraz off i status zadania użytkownika. Po kompakcji kontekst zaczyna się streszczeniem, a pełna historia pozwala wrócić do wcześniejszego promptu.

### Cel podczas aktywnej rozmowy

Wiersz: JRN-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `b1bdac99a83663050fe7fb1c10b58722b4b9b681b58698a831832384bdd0ff90`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e` (CLI)

Test: `window_goals_can_change_during_a_turn_and_clear_does_not_reinterpret_a_saved_objective`

Kroki: Ustawić w terminalu dosłowny cel `clear`. Po jego ukończeniu i wznowieniu tego samego ID sprawdzić tekst oraz stan w oknie. W oknie wykonać `/goal clear` i powtórzyć opcje zarządzania bez celu. Podczas otwartego pytania o zgodę ustawić kolejny cel, wstrzymać, wznowić, oznaczyć jako wykonany i usunąć. Ustawić ostatni cel, wznowić go i dopiero wtedy odpowiedzieć na pytanie o zgodę.

Wynik: Tekst zapisanego celu pozostał `clear` również w nowym procesie. Dopiero jawne `/goal clear` z okna usunęło cel. Wcześniejsza wersja rozpoczynała w tym miejscu kolejną turę. Zarządzanie bez celu zwróciło `No goal. Set one with /goal <objective>.` Podczas tury każda zmiana stanu odpowiedziała prywatnie, bez zgłoszenia rozpoczęcia nowej tury. Model otrzymał ostatni aktywny cel, a po jego wykonaniu stan `complete`.

## JRN-07

**Rozliczenie**

Wiersz: JRN-07

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `resumed_session_sums_the_time_and_tokens_spent`, `resumed_session_remembers_the_last_account_per_provider`, `prices_each_request_at_the_rates_of_its_prompt_length`, `usage_follows_the_current_catalog_and_survives_a_cold_replay`

Kroki: Zapisać kilka tur i ponownie otworzyć rozmowę. Zestawić sumy tokenów i czasu z rozliczeniem modelu oraz wybranym kontem.

Wynik: Częściowy. Zweryfikowano naliczanie ceny, sum czasu i tokenów oraz wybór ostatniego konta. Brakuje porównania statystyk w oknie i stopce ze zdarzeniami `tool_time` i `usage`.

## WIRE-01

**Ramy terminala**

Wiersze: WIRE-01, WIRE-02, WIRE-03, WIRE-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `a_hello_of_another_protocol_is_refused_with_both_versions`, `attach_by_prefix_and_reattach_by_pid_relay_the_same_running_session`, `attached_terminals_share_the_smallest_frame_but_requests_follow_the_typist`, `terminal_events_survive_the_wire`, `unknown_or_malformed_input_is_skipped`, `environment_and_attach_release_only_the_terminal_asking_to_switch`, `back_moves_the_terminal_to_the_session_that_started_this_one`

Kroki: Zarejestrować hello terminala i odpowiedź serwera. Zmierzyć rzeczywistą przerwę między `live` i pingiem oraz odczytać limit ciszy gniazda TCP. Przyłączyć terminale 120×22 i 86×40. Po wpisaniu tekstu porównać klatki, żądanie kopiowania i wynik odłączenia. Wymienić zdarzenia klawiszy, myszy, wklejania, rozmiaru oraz fokusu. Przećwiczyć `switch`, `attach`, `goto` i uszkodzony cel.

Wynik: Protokół 5 przekazał rozmiar, miejsce, wersję, tło i środowisko. Pierwszy ping po 5,0 s, limit odczytu 15 s. Obydwa terminale otrzymały identyczną ramkę 86×22. Kopiowanie trafiło tylko do piszącego, odłączenie zwróciło `exit`, a jedyny pozostały terminal odzyskał 120×22. Nieznany typ pominięto. `switch` oraz `attach` zwalniają jeden terminal, `goto` po przeniesieniu otrzymują wszystkie. Brak celu zwraca `The session sent a goto without a target.`.

### Selektywne zakończenie sesji

Wiersz: WIRE-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` (CLI)

Test: `picker_stops_exactly_one_session_by_id_and_server_while_another_turn_waits`, `picker_never_signals_a_reused_pid_even_when_its_old_socket_is_still_listening`

Kroki: Połączyć się z prywatnym gniazdem pracującego serwera i wysłać `hello.stop_session` z dobrym ID i złym PID, a następnie odwrotnie. Powtórzyć przez `agent connect --stop` z poprawną parą drugiej sesji. Zasymulować także ponowne przydzielenie PID procesowi `sleep` w testowym HOME, z poprawną kartą i gniazdem odpowiadającym jak starszy serwer.

Wynik: Pętla serwera przyjmującego żądanie ponownie sprawdziła oba pola, bez przekazania sygnału wybranemu PID. Po obu odmowach pierwsza sesja miała aktywne pytanie o zgodę. Po zamknięciu drugiej dalej przyjęła odpowiedź, wykonała polecenie i zapisała `after` w testowym repozytorium. Starsza odpowiedź skutkowała błędem o braku rozmiaru terminala. Proces `sleep` pozostał żywy.

## WIRE-05

**Tło i środowisko**

Wiersz: WIRE-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `an_image_survives_the_wire_and_a_broken_one_is_refused`, `forgetting_an_environment_removes_only_it_from_this_computers_settings`, `a_dropped_image_file_travels_with_its_paste`, `colorfgbg_names_a_light_or_dark_background`

Kroki: Porównać hello przy `COLORFGBG=0;15` z odpowiedzią z kontrolującego terminala PTY na OSC 10 i OSC 11. Sprawdzić wklejenie upuszczonego pliku, transport obrazu i usunięcie środowiska.

Wynik: Otrzymano nazwę komputera, dostępne środowiska, listę zapisanych i jasne tło. Przy odpowiedzi PTY z białym kolorem tekstu i czarnym tłem serwer dostał tło ciemne, mimo tego samego `COLORFGBG`. Z ustawień usunięto tylko wybrany wpis. Upuszczony obraz dotarł z wklejeniem, a nieprawidłowy blok odrzucono.

## ENV-02

**Łącza i powiadomienia**

Wiersze: ENV-02, ENV-03, ENV-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `terminal_vars_name_every_variable_read`, `tmux_wraps_the_sequence_in_passthrough`, `rex_gets_the_program_status_record`, `rex_terminal_names_its_session_and_pane`

Kroki: Nadać kontrolowane zmienne terminala i porównać pełny obiekt `env`. Przesłać adres w sesji z `SSH_CONNECTION`, `SSH_TTY` i bez nich. Podłączyć prosty rejestrator zamiast przeglądarki i cmux, zatrzymać jego odpowiedź podczas `clear-status`. Odczytać systemowy prompt otrzymany przez lokalnego dostawcę z ustawionymi `REX_SESSION` i `REX_BLOCK`.

Wynik: Czternaście wskazanych zmiennych dotarło przez `hello.env`. Potwierdzono sekwencje tmux i status Rex, a w żądaniu do modelu nazwy sesji i panelu znalazły się w sekcji `terminal`. Przy obu wariantach SSH lokalne otwieranie nie nastąpiło. Zamiast tego terminal dostał instrukcję kliknięcia. Wybrana binarka z `CMUX_BUNDLED_CLI_PATH` zarejestrowała po kolei Running i Idle. Zawieszony na 45 s proces nie wstrzymał zakończenia sesji dłużej niż około 3 s.

## ENV-01

**Zmienne platformy**

Wiersze: ENV-01, ENV-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `the_unit_quotes_its_paths_and_spares_the_sessions_on_restart`, `reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor`

Kroki: Uruchomić z tymczasowym HOME, ograniczonym PATH, testowym SHELL oraz bez HOME. Potwierdzić zachowanie `/reload` w binarce deweloperskiej i ponowne połączenie z procesem.

Wynik: Częściowy. Sprawdzono lokalizację plików, odmowę przy braku HOME, środowisko terminala, odnowienie połączenia i PID. Osobną próbę panelu bez kolorów i strefy czasu opisuje [FLG-08](#flg-08). Pozostają dobór programów w zależności od systemu, brak PATH, Wayland, XDG i Windows.

## ENV-06

**Przejęcie działających zadań po przeładowaniu CLI**

Wiersz: ENV-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `reload_preserves_a_running_shell_child_schedule_and_their_follow_ups`, `a_handover_is_consumed_once_and_a_broken_one_is_reported_without_losing_the_session`, `reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor`, `a_host_launches_and_stops_sessions_and_runs_a_private_subagent`

Kroki: Uruchomić testowy proces `agent serve --auto` bez `AGENT_RELEASE`, z jawnym `AGENT_USER_DEVICE`. Zlecić działające w tle zadanie Bash, harmonogram i subagenta, którego odpowiedź czeka na sygnał testu. Sprawdzić `/tasks`, potwierdzić `/reload`, wznowić połączenie z tym samym PID, porównać aktywne zadania i anulować harmonogram. Zwolnić odpowiedź subagenta, potem powłokę. W oddzielnych uruchomieniach przekazać przez `AGENT_HANDOVER` dane uszkodzone, nieistniejącą ścieżkę i poprawny plik z oczekującą wiadomością.

Wynik: Przed poprawką nowy proces usuwał własny plik przekazania i `/tasks` pokazywało brak zadań. Po poprawce `bt-1`, `sa-1` i `cr-1` były nadal dostępne, a generacja procesu zmieniła się przy zachowaniu PID i ID sesji. Zapisany harmonogram zawierał oryginalną treść oraz dał się odwołać. Po zwolnieniu obu zadań model otrzymał każdą wiadomość końcową i oba wyniki wróciły do okna. `fixture-device` pojawiło się w treści systemowej rodzica i dziecka. Uszkodzony plik dał diagnostykę `Cannot read what /reload handed over:` i został usunięty. Przy braku pliku proces nie raportował błędu. Wiadomość z poprawnego pliku pojawiła się raz. Próba nie wykonywała instalacji wydania.

### Zasięg zaufania przy restarcie

Wiersz: ENV-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `b1bdac99a83663050fe7fb1c10b58722b4b9b681b58698a831832384bdd0ff90`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e` (CLI)

Test: `reload_preserves_process_trust_without_turning_it_into_saved_project_trust`, `reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor`, `reload_restarts_the_same_session_with_its_model_effort_mode_trust_and_starter`

Kroki: W testowym projekcie z lokalnym szablonem włączyć zgodę `--trust` i potwierdzić `/reload`. Zamknąć proces i wznowić wątek bez flagi. Potwierdzić `/trust`, ponownie uruchomić proces i cofnąć zgodę z drugiego połączenia przed wykonaniem wcześniejszego potwierdzenia. Na końcu powtórzyć cofnięcie zgody w osobnym procesie obsługującym ten sam projekt.

Wynik: Jednorazowa zgoda utrzymała się przez `exec`, nie zapisała się do ustawień i wygasła po uruchomieniu osobnego procesu. `/trust` zapisało katalog i ponownie udostępniło szablon. `/untrust` unieważniło potwierdzenie. Wcześniej drugi proces odtwarzał cofniętą zgodę z pamięci. Po korekcie odczytał aktualny stan, szablon pozostał wyłączony, a nieznane pole ustawień ocalało. Żadna próba nie uruchomiła instalacji wydania ani zapytania do modelu.

## JRN-08

**Oceny recenzenta**

Wiersz: JRN-08

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `malformed_streamed_tool_inputs_and_auto_decisions_retain_the_original_evidence`, `a_review_verdict_is_saved_in_the_session`, `the_reviewer_scores_saved_cases_and_reports_bad_input_before_contacting_the_model`

Kroki: Przesłać uszkodzony fragment `input_json_delta`, potem poprawne wywołanie Bash i kontrolowaną odpowiedź recenzenta. Rozpocząć osobną rozmowę z `/eval-builder reviewer` i wskazać modelowi dziennik testowego uruchomienia do odczytu narzędziem Read.

Wynik: `bad_tool_input` zawiera dokładne uszkodzone wejście i błąd JSON. `review` wskazuje rodzaj czynności, opis z poleceniem, zgodę i powód. W pierwszym żądaniu kreatora zaszyta jest instrukcja odczytania archiwalnych ocen. W następnym model dostał wcześniejszą prośbę użytkownika, poprawny argument Bash i uzasadnienie recenzenta z pliku. Tura zakończyła się normalnie.

## SES-14

**Wskazówka po dołączeniu**

Wiersz: SES-14

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `steering_does_not_create_a_phantom_turn_or_change_the_queued_prompt_on_restart`, `steering_is_visible_once_and_does_not_start_a_new_turn`, `a_repeated_chunk_after_reconnect_is_ignored_but_a_new_replay_can_start_at_zero`

Kroki: W trakcie użycia narzędzia wysłać wskazówkę i wiadomość na następną turę. Sprawdzić drugie połączenie, pierwszą historię po restarcie i drugie doręczenie ramki o tym samym numerze do adaptera ADE.

Wynik: Wskazówka trafiła do właściwego wywołania i do drugiego klienta. `steered` wskazuje jej położenie po odtworzeniu. Powtórzenie nie zmienia liczby tur ani wiadomości. Wysłanie kolejki utworzyło osobną turę z pierwotną treścią.

## SES-19

**Prywatny panel**

Wiersz: SES-19

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows`, `a_plugin_panel_is_returned_only_to_the_local_command_that_requested_it`

Kroki: Podłączyć dwie sesje z `plugin_panels` i jedną bez tej możliwości. Wywołać `/pick`. Przechwycić i powtórzyć wybór w innym oknie i po powrocie, zamknąć panel, odłączyć właściciela z aktywnym kolejnym wyborem. Podać adapterowi lokalną i nielokalną ramkę oraz próbę odtworzenia z `seq`.

Wynik: Treść, opcje i jednorazowe polecenie przyszły tylko w odpowiedzi do właściciela. Wtyczka dostała jeden wybór. Inny klient oraz ponowiona i wygaśnięta decyzja dały błąd. Zamknięcie wydało `plugin_panel: null`. Niezamówiony panel przekazał neutralną informację bez wierszy i akcji. Po powrocie nie ma panelu ani ważnego wyboru. W adapterze ramka nie przechodzi do strumienia sesji i jest pomijana dla zdalnego hosta oraz przy `seq`.

### Identyfikacja komendy otwierającej panel

Wiersz: SES-19

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` (CLI)

Test: `plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows`

Kroki: Dołączyć okno oferujące jednocześnie `session_controls`, `plugin_panels` i `panel_request_ids`, okno ze starszym zestawem oraz obserwatora bez obsługi paneli. Otworzyć panel, wybrać wiersz i jawnie zamknąć okno wtyczki. Powtórzyć otwarcie starszym klientem po odłączeniu pierwszego.

Wynik: Początkowo serwer nie potwierdził `panel_request_ids`. Po zmianie `panel_request` ma identyfikator 1 dla otwarcia, 3 dla zatwierdzenia wyboru i 5 dla zamknięcia. Komunikat bez przypisanego adresata nadal nie zawiera wierszy ani identyfikatora. Starszy klient otrzymał panel bez dodatkowego pola. Treść, wybór i identyfikatory nie weszły do odtwarzania.

## SES-20

**Restart serwera**

Wiersz: SES-20

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `reload_execs_a_local_build_on_the_same_pid_and_invalidates_every_old_cursor`, `an_exec_changes_the_generation_without_changing_the_server_pid`, `a_restart_refuses_stale_settings_and_preserves_a_terminal_draft_during_the_update`

Kroki: Wywołać `/reload` na lokalnej kompilacji deweloperskiej bez `AGENT_RELEASE`. Sprawdzić potwierdzenie, PID, `reloading`, dwie generacje i żądania `resume` z obu stron. W adapterze powtórzyć hello bez generacji.

Wynik: Wariant ze zmienioną konfiguracją i otwartym szkicem został odrzucony. Po świadomym zatwierdzeniu poprawnego żądania proces wykonał exec bez zmiany PID, rozpoczynając nową generację. Poprzedni numer sekwencyjny nie pozwolił pominąć historii. Adapter odsyła znaną generację, po ostrzeżeniu zeruje kursor, przy braku pola zostawia `server` i `seq`. Próba nie instalowała nowej wersji.

## SES-21

**Zmiana identyfikatora**

Wiersz: SES-21

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `handoff_replaces_the_session_and_replays_its_generated_prompt_once`, `a_terminal_fork_keeps_the_earlier_thread_and_updates_the_attached_windows`, `worktrees_keep_the_conversation_and_delete_only_a_rechecked_confirmed_selection`, `only_a_negotiated_server_can_move_a_window_to_a_worktree`, `a_reconnect_between_a_prompt_and_its_turn_start_preserves_the_prompt`, `a_rejected_prompt_can_be_retried_but_a_failed_turn_is_not_resubmitted`, `reconnect_rejects_the_original_id_after_the_server_changed_sessions`, `losing_the_handoff_reply_never_resends_the_command_to_the_new_session`

Kroki: Wywołać `/handoff`, utworzyć kopię przez terminal i przejść do worktree. Przerwać połączenie wokół początku tury i porównać pole `session`, katalog oraz transkrypt po powrocie.

Wynik: Wygenerowany tekst po przekazaniu występuje raz. Kopia zachowuje poprzednią rozmowę i aktualizuje ID na otwartym połączeniu. Katalog zmienia się tylko po negocjacji. Osobna próba po stronie ADE zamyka gniazdo po `session` i `live`, przed potwierdzeniem `/handoff`. Po przyjęciu nowego ID pierwsze polecenie to kolejne jawne `/help` o ID 2. Serwer podający poprzednie ID zostaje odrzucony z jednym komunikatem wyjaśniającym różnicę. Żadna próba nie ponawia zlecenia.

## ACP-01

**Możliwości ACP**

Wiersz: ACP-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `an_editor_negotiates_login_and_capabilities_and_reports_unknown_sessions`

Kroki: Uruchomić `agent acp` przez stdin i stdout z dwiema różnymi deklaracjami obsługi terminala logowania. Porównać całe zestawy możliwości.

Wynik: `initialize` podaje obsługę obrazów, kontekstu osadzonego, HTTP MCP, dodatkowych katalogów oraz wczytania, listowania, wznowienia i zamknięcia rozmów. Audio i SSE są wyłączone. Tylko klient z obsługą terminala logowania dostał metodę `login` z argumentem `--login`.

## CLI-11

**Edytor i rozmowy**

Wiersze: CLI-11, ACP-02

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cli-pty.py`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `an_editor_negotiates_login_and_capabilities_and_reports_unknown_sessions`, `a_closed_session_is_listed_and_loads_with_its_history_replayed`, `a_subagent_gets_the_mcp_servers_of_the_editor`, `two_sessions_run_side_by_side_each_in_its_own_directory`, `a_session_loaded_closed_or_open_keeps_the_editors_directories_and_makes_no_copy`

Kroki: Uruchomić `agent acp --login` w PTY, zamknąć okno wyboru i wypróbować nieprawidłowe zestawy flag. Podłączyć dwóch klientów testowych ACP. Wczytać i wznowić historię. Uruchomić narzędzie z dołączonego serwera MCP. Spróbować nieznanego identyfikatora.

Wynik: Częściowy. Logowanie w PTY pokazało listę `Account (subscription)`. Nieprawidłowe flagi i tekst dały kod 2. Wznowienie przez ACP zachowuje katalogi i historię, a nieznane ID zwraca `INVALID_PARAMS`. Do zamknięcia brakuje porównania interfejsu ustawień z listowaniem, importem oraz wznawianiem sesji agenta zewnętrznego w T3 Code.

## ACP-03

**Zdarzenia ACP**

Wiersz: ACP-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `cancelling_an_open_request_frees_the_editor_to_start_a_session`, `session_cancel_stops_a_running_command_and_ends_the_turn_as_cancelled`, `a_cancel_right_behind_the_prompt_still_cancels_it`, `an_edit_shows_where_it_is_and_its_diff`, `tool_events_become_tool_call_updates`, `todo_calls_send_the_whole_task_list_as_a_plan`, `context_use_title_and_notices_reach_the_editor`, `a_priced_model_reports_the_session_cost_and_the_turn_tokens`, `bash_runs_in_the_editor_terminal_and_the_model_gets_the_same_result`

Kroki: Odczytać `session/update` w trakcie tury i przy zamykaniu narzędzi. Wywołać edycję, Bash terminala, ImageGenerate, zapis zadań i kompakcję. Oddzielnie odwołać żądanie otwarcia w trakcie startu i turę z trwającą komendą Bash oraz anulować zaraz po prompcie.

Wynik: Wyniki zawierają bloki tekstu i myślenia, nazwę, rodzaj i wejście narzędzia, lokalizacje, stan zakończenia, tekst lub diff z obiema wersjami pliku, plan, użycie, koszt znanego modelu oraz komunikaty z poziomem i znacznikiem kompakcji. ImageGenerate nie otrzymuje diffu. Bash oddaje wynik modelowi, bez powielenia w zamkniętym terminalu. `$/cancel_request` przerwało otwieranie z kodem -32800. Kolejne otwarcie zadziałało. `session/cancel` zadziałało także przy natychmiastowym przerwaniu tury.

### Autor zmian w pliku po wznowieniu

Wiersz: ACP-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `disk_edits_keep_their_attribution_on_session_load_without_reopening_the_file`, `file_attribution_survives_an_external_edit_reconnect_and_a_fresh_server_without_file_bodies`, `write_marks_handle_crlf_repeated_ends_and_large_insertions_without_storing_text`

Kroki: Wykonać `Edit` przez edytor ACP na drugim wierszu, zakończyć sesję, usunąć plik i odtworzyć rozmowę. W serwerze okna wykonać poprawny `Write`, następnie błędny zapis do katalogu i ręczną zmianę pliku na dysku. Porównać dane z aktywnego połączenia, następnego okna, zapisanego dziennika i nowego procesu. Odczytać cztery żądania dostawcy.

Wynik: Edytor dostał bieżący diff. Po usunięciu pliku odtworzył sam opis zapisu. Pakiet `tool_call_update._meta.agent.wrote` miał ścieżkę bezwzględną, początek `first=1`, `removed=1`, `added=2` i CRC-32 `[3421780262, 0]` dla wierszy `123456789` i pustego. Każda próba odtworzenia zwróciła jeden zgodny wpis pomimo zewnętrznej edycji. Błędny zapis nie powtórzył wpisu. W żądaniach modelu nie było metadanych. Dziennik nie zawierał pierwotnej ani późniejszej ręcznie zmienionej treści. Po przekroczeniu 65 536 dodanych wierszy licznik pozostał poprawny, lista sum była pusta.

### Zapisy wykonane przez skrypt

Wiersz: ACP-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `b1bdac99a83663050fe7fb1c10b58722b4b9b681b58698a831832384bdd0ff90`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `ae91095e437aff5dedd7c63169063f806e3fd7d57b51e44baa381a3713ac2a1e` (CLI)

Test: `nested_writes_keep_execution_order_after_a_failed_script_and_a_fresh_server`, `disk_edits_keep_their_attribution_on_session_load_without_reopening_the_file`, `file_attribution_survives_an_external_edit_reconnect_and_a_fresh_server_without_file_bodies`

Kroki: Z poziomu `Code` odczytać istniejący plik, dziewięć razy zapisać ten sam nowy plik, zakończyć skrypt błędem. W zarejestrowanych aktualizacjach sprawdzić kolejność wpisów 2–10. Zatrzymać proces, ręcznie zastąpić plik i uruchomić nowy serwer z tym samym identyfikatorem.

Wynik: W pierwszym przebiegu brakowało wszystkich dziewięciu opisów przy wznowieniu. Po korekcie serwer odtworzył każdą parę `tool_call` i `tool_call_update` w kolejności wykonania, pomimo niepowodzenia nadrzędnego `Code`. Każda suma i zakres odpowiadały bieżącej turze. Wejścia odtworzonych wywołań miały ścieżkę bez zawartości pliku. Zastępczy tekst użytkownika pozostał poza strumieniem.

## ACP-04

**Opcje ACP**

Wiersz: ACP-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `the_editor_sets_the_permission_mode_model_and_effort_of_the_next_prompt`, `a_loaded_session_keeps_the_mode_model_and_effort_it_last_ran_with`, `skills_are_slash_commands_that_reach_the_model_expanded`, `an_approved_plan_is_implemented_in_the_same_prompt`, `a_session_gets_a_title_from_its_first_prompt`, `choices_are_live_private_to_the_session_and_limited_to_offered_values`

Kroki: Ustawić model i wysiłek, przejść do planu, zatwierdzić jego wykonanie oraz sprawdzić wczytanie sesji, tytuł i listę komend.

Wynik: Pola opcji, informacja o aktywnym trybie i aktualizacje odpowiadają ustawieniom następnego żądania. Skill trafia do listy, a wysłanie go rozwija treść w żądaniu do lokalnego modelu. Po pierwszej turze tytuł dostał również edytor. Zapisane opcje zostały odtworzone.

## ACP-05

**Zgody i formularze ACP**

Wiersz: ACP-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `an_editor_with_forms_answers_ask_user_question`, `a_rejected_tool_call_ends_the_turn_without_cancelled`, `a_permission_request_names_the_call_and_shows_its_input`

Kroki: Odebrać i rozstrzygnąć żądanie zgody na narzędzie. W osobnej rozmowie przedstawić pytanie i odesłać odpowiedź formularza edytora.

Wynik: `session/request_permission` zachował powiązanie z wywołaniem i argumentami. Edytor mógł odmówić wykonania. Pytanie trafiło do `elicitation/create`, a odpowiedź do kolejnego żądania modelu.

## ACP-06

**Bufory i terminal ACP**

Wiersz: ACP-06

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `an_editor_with_fs_serves_reads_and_takes_edits_of_its_buffers`, `bash_runs_in_the_editor_terminal_and_the_model_gets_the_same_result`, `a_refused_terminal_release_keeps_the_commands_result`

Kroki: Zadeklarować oba interfejsy plikowe i terminal. Podać wersję pliku z bufora różną od tej na dysku. Odebrać edycję i uruchomić Bash, również z odmową zwolnienia terminala.

Wynik: Narzędzia odczytały i zmieniły wersję edytora. Uruchomienie Bash wysłało odwołanie do terminala. Wynik zwrócony modelowi przetrwał również odmowę zwolnienia zasobu.

## NET-01

**Lista i przyłączenie**

Wiersze: NET-01, NET-02

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `a_saved_listing_contains_metadata_and_no_transcript`, `attach_by_prefix_and_reattach_by_pid_relay_the_same_running_session`, `a_listener_lists_sessions_and_refuses_another_protocol_by_version`, `a_listing_says_the_load_and_whether_the_asked_directory_is_here`

Kroki: Połączyć się przez lokalne TCP z testowym nasłuchem i gniazdem sesji. Pobierać listę z katalogiem istniejącym i brakującym, listę zapisaną i odpowiedź dla innego protokołu. Użyć kolejno prefiksu sesji i PID.

Wynik: Otrzymano metadane zapisanych i aktywnych rozmów, obciążenie i informację o katalogu. Treść rozmowy nie trafia do listy zapisów. Odmowa podaje wersje obu stron. Obie drogi przyłączenia przekazały dane tej samej sesji. To sprawdzenie wiadomości wewnętrznego protokołu po zestawieniu połączenia, bez dołączania do prywatnego tailnetu.

## CLI-03

**Wybór hosta i dostęp**

Wiersze: CLI-03, CLI-04, FLG-08

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `help_validation_and_runtime_failures_have_distinct_status_and_streams`, `cli-pty.py`, `the_window_can_list_local_cli_sessions_without_receiving_conversation_contents`, `only_an_untagged_device_of_the_owner_is_admitted`, `only_online_untagged_desktops_of_this_login_are_discovered`, `auto_picks_the_least_loaded_computer_and_local_on_a_tie`

Kroki: Sprawdzić błędne warianty `connect`, wyłączony nasłuch i `--on` w trybie bez terminala, a pod PTY wymusić `--on local`. Sprawdzić odrębne testy selekcji właściciela, urządzeń i obciążenia.

Wynik: Częściowy. Uruchomiono prawdziwą sesję lokalną, sprawdzono odmowę nasłuchu i walidację połączeń oraz selekcję właściciela i komputera na kontrolowanych danych. Wyboru przez `default_environment` i obsługi niedostępnego katalogu dotyczy [FLG-08](#flg-08). Do potwierdzenia pozostają wykrywanie komputerów w prywatnym testowym tailnecie i rzeczywiste połączenie okna przez drugiego hosta.

### Lista sesji, wznowienie i zatrzymanie z okna

Wiersz: CLI-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` (CLI)

Test: `connect_distinguishes_private_start_attach_and_reattach_before_relaying_a_prompt`, `picker_stops_exactly_one_session_by_id_and_server_while_another_turn_waits`, `picker_never_signals_a_reused_pid_even_when_its_old_socket_is_still_listening`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`

Kroki: Podstawić własny program `tailscale` i serwer TCP w testowym HOME. Wywołać `connect --hosts` i `connect --on` kolejno z `--private-cwd`, `--session` bez katalogu, `--server` oraz `--stop <id> --server <pid>`. Starszemu hostowi i odpowiedzi ze zmienionym celem odmówić zaufania. Uruchomić dwie rzeczywiste sesje i w trakcie pytania o zgodę porównać `connect --sessions` przed i po zatrzymaniu drugiej. Odrzucić brak PID, zero, prefiks, zamianę identyfikatorów i błędne kombinacje parametrów.

Wynik: Przekazywanie do hosta nie zamieniło powrotu do działającej sesji w nowy start. `--private-cwd` przekazało `--no-session`. Karta zapisanej rozmowy miała `saved:true`, `turns:1`, `updated` w milisekundach od epoki Unix i PID serwera. Po zamknięciu zniknął wyłącznie PID i zmienił się stan działania. Prywatna rozmowa nie ujawniła nazwy, czasu ani liczby tur. Stary host, zmieniona odpowiedź i błędny wybór dały kod 1. Dopasowanie zwróciło `{"ok":true}`. Zdalny protokół sprawdzono na odseparowanym połączeniu lokalnym. Potwierdzenie prawdziwego drugiego hosta i widoku okna pozostaje oddzielnym warunkiem.

## FLG-08

**Wybór środowiska przez profil i terminal**

Wiersze: FLG-08, CLI-03, CLI-04, ENV-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis 201 plików CLI ma SHA-256 `d8798a35138ebfaca906fa921cc78ef5c49b5876a92f7969a3415d5c0bca4bd7`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` (CLI), `6004e961d92ae9e45f2dcf42712e62418376cb9a067bc32b8351ecacdae3a309` (skrypt), `25df7b3359be7efb1dda431a2729ca2b83642908e53efa97703457a2bbb0f611` (wynik `pty-16.log`).

Test: `cli-pty.py` z próbami `environment_contract` i `host_contract`, `auto_picks_the_least_loaded_computer_and_local_on_a_tie`, `help_validation_and_runtime_failures_have_distinct_status_and_streams`.

Kroki: Uruchomić terminal z testowym `default_environment`, kolejno bez flagi, z `--on auto` i z `--on local`. Sprawdzić zapytania do hosta bez odpowiedniego katalogu. Przy `NO_COLOR=1` sprawdzić kody SGR dla `/effort`, przy `TZ=:Europe/Warsaw` czas odnowienia limitów w `/usage`. Włączyć nasłuch `agent serve --tailnet` z atrapą programu Tailscale na adresie zwrotnym i połączyć się z tego samego adresu. W drugiej próbie, po zamknięciu nasłuchu, użyć odrębnych katalogów HOME. Wybrać komputer przez `--on`, przekazać ramki z terminala przez lokalny serwer testowy do niezależnego procesu `agent serve`. Sprawdzić, po której stronie powstała historia, a po zamknięciu sesji kod wyjścia.

Wynik: Zaliczono wszystkie dziewięć grup skryptu. Bez flagi terminal użył profilu. `auto` pominęło hosta bez katalogu mimo zerowego obciążenia. `local` nie wysłało mu nawet zapytania. Wybór hosta zastąpił ustawienie lokalne, serwer otrzymał katalog i pełne argumenty, a po odpowiedzi modelu tylko jego HOME zawierał historię. Próby Rust objęły wybór przy remisie i różnych obciążeniach, niezgodność `--on` z `acp`, `-p`, `--json`, `--headless`, `--parent` oraz odmowę bez terminala. To potwierdza FLG-08. Panel nie zawierał kolorów, a czas odnowienia wyświetlał Europe/Warsaw. Nasłuch odmówił połączenia z tego samego adresu. Dla CLI-03, CLI-04 i ENV-04 pozostają rzeczywista sieć dwóch urządzeń z oknem oraz systemy z Wayland i systemd.

## NET-03

**Sesje i zadania na hoście**

Wiersze: NET-03, NET-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `a_host_launches_and_stops_sessions_and_runs_a_private_subagent`, `a_message_a_stop_and_a_session_start_from_another_computer_name_their_sender_by_that_computer`, `a_remote_subagent_ends_the_connection_when_it_exits_and_stops_when_the_parent_closes_it`, `connect_distinguishes_private_start_attach_and_reattach_before_relaying_a_prompt`

Kroki: Uruchomić `cargo test --locked` w katalogu `cli/` na Studio. Część hosta przyjmuje żądania `start`, `session`, `private_session`, `subagent`, `message` i `stop` na połączeniach TCP w pętli zwrotnej. Po nadaniu urządzeniu nazwy `laptop` uruchamia właściwy kod serwera i subagenta w oddzielnych procesach na tymczasowym HOME. Sprawdzić katalog i migawkę ustawień, a potem powtórzyć test z nieobecnym katalogiem. Przeczytać nadawcę wiadomości. Uruchomić rozmowę zapisywaną i prywatną. Próbować zatrzymać każdą jako obcy nadawca i ponowić próbę jako inicjator. Odebrać wynik lokalnego skryptu subagenta i w osobnej próbie zamknąć połączenie z działającym dzieckiem.

Wynik: Serwer zwrócił model `fixture/steady` i tryb `ask`. Przy braku katalogu rozpoczął pracę w testowym HOME i odebrał `--missing-cwd` z pierwotną ścieżką. Identyfikator sesji zgadzał się z kartą procesu. Pole właściciela miało postać `laptop:origin`. Obcy identyfikator nie zatrzymał procesu, właściwy zatrzymał. Prywatny start przekazał `--no-session` i nie utworzył pliku rozmowy. Drugi wariant utworzył JSONL. Subagent odczytał nazwę urządzenia i zwrócił `done` z wynikiem `script result`. Zamknięcie połączenia zatrzymało czekające dziecko. Weryfikacja obejmuje protokół po dopuszczeniu połączenia na Studio. Fizyczne połączenie dwóch komputerów przez Tailscale i widok wyboru hosta opisują osobno CLI-03 i CLI-04.

### Sprawdzenie właściciela sesji na docelowym hoście

Wiersz: NET-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `8d47ef96d78ceb4e43a6066b1626a6f1709b71723199713c751a06e1955087dc`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `7f29a79a8109417617ce5d7b069b9792582e98d0c2d371518a5fc384a2f61555` (CLI)

Test: `a_host_launches_and_stops_sessions_and_runs_a_private_subagent`, `connect_distinguishes_private_start_attach_and_reattach_before_relaying_a_prompt`

Kroki: Na kontrolowanym hoście TCP po weryfikacji urządzenia rozpocząć dwa kolejne procesy prywatne. Dla każdego wywołać `stop_session` z bieżącym ID i innym PID, sprawdzić kartę, ponowić z prawidłowym PID. W oddzielnej próbie wysłać odpowiedź starszego serwera lub odpowiedź z podmienionym celem.

Wynik: Złe PID zwróciły błędy. Karty nadal wskazywały te same działające procesy. Zgodne żądania wróciły jako `stopped` z oboma identyfikatorami, a starsza odpowiedź i odpowiedź z pomylonym identyfikatorem nie zatwierdziły zatrzymania. Stare `stop` do zadań zarządzanych wciąż odrzuciło cudzy identyfikator rodzica.

## NET-05

**Zlecenia na innym komputerze**

Wiersz: NET-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `a_start_from_a_directory_missing_here_runs_in_home_and_names_it`, `a_message_a_stop_and_a_session_start_from_another_computer_name_their_sender_by_that_computer`, `a_rename_from_another_computer_names_only_a_saved_session_by_a_plain_id`, `a_remote_subagent_ends_the_connection_when_it_exits_and_stops_when_the_parent_closes_it`, `a_window_reopened_while_a_session_on_another_computer_streams_shows_every_event_once`

Kroki: Na izolowanym nasłuchu sprawdzić tworzenie, przekazywanie wiadomości, zatrzymanie i zmianę nazwy oraz cykl życia subagenta. W adapterze umieścić testowy przekaźnik pomiędzy oknem a serwerem i przerwać połączenie podczas tury.

Wynik: Częściowy. Sprawdzono informację o braku katalogu, źródło wiadomości, rozłączenie i warunki identyfikatora. Przekaźnik testowy zwrócił dalsze fragmenty bez duplikatów. Pozostaje przeniesienie w oknie pełnego projektu z gałęzią, commitami i niezapisanymi zmianami pomiędzy dwoma odrębnymi hostami.

### Ochrona istniejącej rozmowy przy odbiorze

Wiersz: NET-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `31f5b58b363858f62a952b360194d567833eced1d5a2308700754bd935fdb851`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `b67515f17b38452d2a950f48a4356375604a77b85c02188e3d030c13b111b37f` (CLI)

Test: `receiving_a_thread_never_replaces_a_saved_session_or_follows_a_link`, `a_moved_thread_arrives_with_the_same_head_and_status`, `a_branch_with_commits_of_its_own_refuses_the_move`, `a_rebase_in_progress_refuses_the_move`, `a_rename_from_another_computer_names_only_a_saved_session_by_a_plain_id`

Kroki: Na Mac Studio połączyć się przez TCP z testowym nasłuchem na pętli lokalnej. Dostarczyć paczkę z prawidłowym nagłówkiem w ścieżce poprzedniej wersji CLI. Zmienić tytuł przez sieć. Ponowić przesłanie z tym samym identyfikatorem dla każdego wariantu `checkout`. Wysłać błędny nagłówek i podstawić symlink pod ścieżkę docelową. Osobno przenieść paczkę do lokalnego klonu Git ze zmianą staged i unstaged tego samego pliku, nowym plikiem oraz dodatkowym commitem.

Wynik: Przed poprawką ponowny zapis dostał `ok:true` i usuwał późniejszą ręczną nazwę. Po poprawce wszystkie pięć prób przechodzi. `move_in` tworzy plik 0600, `rename` ujawnia nową nazwę w zestawieniu bez treści rozmowy. Powtórzenie zwraca `already here` jeszcze przed wywołaniem Git. Plik, cudzy cel symlinku i rozbieżna gałąź pozostają niezmienione. Tę wersję CLI sprawdzono również przez `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked` (938 testów jednostkowych, 4 standardowo pomijane, 102 integracyjne) i powtórzenie 62/62 `serve::`. Pozostaje osobna próba w oknie połączonym z innym hostem.

### Starszy transport i zatwierdzenie odbioru

Wiersz: NET-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł z przebiegu 36b w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `legacy_copy_leaves_local_configuration_private_and_refuses_credentials`, `a_moved_thread_arrives_with_the_same_head_and_status`, `a_branch_with_commits_of_its_own_refuses_the_move`, `interrupted_handoffs_do_not_publish_and_receipts_belong_only_to_the_sending_device`

Kroki: W repozytorium testowym na Studio wpisać fikcyjny URL z danymi logowania do lokalnego pliku konfiguracyjnego Git. Wstawić nowy plik, `.env.local`, `.npmrc`, plik z rozszerzeniem `.key`, pole konta i ukryty kontekst rozmowy. Przenieść kopię do istniejącego klonu i do pustego katalogu. Powtórzyć pakowanie z fikcyjnym kluczem w pliku nowym, dodanym do indeksu i usuniętym w kolejnym commicie. W drugiej próbie połączyć się z kontrolowanym odbiorcą na pętli lokalnej i przerwać transfer po kilku bajtach.

Wynik: Częściowy. Przed poprawką stary format wysyłał trzy prywatne pliki. Po zmianie oba rodzaje odbiorców odtwarzają widoczny tekst i zwykły nieśledzony plik, a świeże repozytorium nie ma skonfigurowanego zdalnego adresu. Wszystkie trzy odmiany fikcyjnego klucza zatrzymały pakowanie. Ucięty transfer nie udostępnił sesji. Niewłaściwe uprawnienia, dodatkowe katalogi, bloki narzędzi i wykryty sekret w przesyłanej rozmowie powodują odmowę przed publikacją. Nie przeprowadzono w tym teście zdalnego kopiowania przez SSH ani próby między dwoma rzeczywistymi komputerami z uruchomionym oknem.

## HOST-12

Wiersz: HOST-12

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł z przebiegu 36b w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `a_lost_handoff_receipt_is_recovered_after_restart_without_sending_the_conversation_twice`, `interrupted_handoffs_do_not_publish_and_receipts_belong_only_to_the_sending_device`

Kroki: Uruchomić serwer sesji z dwoma oknami protokołu, klientem terminalowym i modelem na pętli lokalnej. Otworzyć potwierdzenie, użyć go z drugiego połączenia, anulować i spróbować potwierdzić ponownie. Wysłać nową wiadomość przed potwierdzeniem kolejnej propozycji. W poprawnej próbie zaakceptować dodanie projektu, odczytać dziennik i pakiet Git na nasłuchu testowym, przerwać połączenie przed odpowiedzią oraz pierwsze połączenie sprawdzające. Ponownie uruchomić serwer źródłowy i odebrać potwierdzenie po identyfikatorze i bilecie.

Wynik: Częściowy. Bilet wygasł po anulowaniu i nowej wiadomości. Użycie z innego połączenia spotkało się z odmową. Pakiet zawierał słowa użytkownika i widoczną odpowiedź, bez ukrytego bloku kontekstu, danych kont i punktów przywracania. Po utracie odpowiedzi serwer odtworzył stan oczekiwania. Po restarcie wysłał tylko zapytanie o potwierdzenie. Drugie okno dostało nowy identyfikator i adres komputera bez biletu. Źródło odmówiło zmian również w terminalu i zachowało poprzedni dziennik. Ta próba dotyczy ręcznej operacji klienta. Menu, paleta, propozycja od modelu i jej anulowanie w oknie wymagają osobnego sprawdzenia.

## HOST-13

Wiersz: HOST-13

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł z przebiegu 36b w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `linked_checkout_keeps_index_worktree_branch_and_binary_data_separate_from_the_main_checkout`, `a_checked_out_branch_stays_put_but_a_divergent_free_branch_prevents_the_move`, `add_project_preserves_both_stages_of_a_separate_subagent_checkout`, `a_pushed_subagent_commit_is_reported_without_creating_a_new_branch`, `lfs_is_transferred_as_pushed_pointers_and_never_as_smudged_or_unpushed_data`, `a_submodule_with_an_lfs_pointer_or_a_local_change_cannot_be_omitted`

Kroki: Utworzyć lokalne repozytoria Git nadawcy i odbiorcy. W osobnym worktree wprowadzić zmiany w indeksie, kolejną treść tego samego pliku i nowy plik binarny. Odtworzyć na wolnej i zajętej gałęzi, sprawdzić rozbieżną gałąź i brakujące repozytorium. Przenieść też zmiany osobnego podagenta, powtórzyć przeniesienie do trzeciego repozytorium oraz ustawić tam gałąź na innym commicie. Sprawdzić zawartość wskaźnika Git LFS ze sztucznymi danymi i lokalnymi referencjami śledzącymi. Osobno zmienić plik w submodule, potem zatwierdzić w nim wskaźnik LFS i gitlink projektu nadrzędnego.

Wynik: Częściowy. Indeks, kopia robocza, plik binarny i niezatwierdzone zmiany podagenta zostały zachowane. Przy zajętej głównej gałęzi powstał worktree z odłączonym HEAD. Rozbieżna wolna gałąź oraz zajęta gałąź podagenta na innym commicie zatrzymały operację. W drugim przeniesieniu CLI zachował identyfikatory commitów podagenta. Dla opublikowanej zmiany raport podał commit. Wskaźnik LFS umożliwił przeniesienie bez danych dużego pliku. Zmodyfikowany submoduł lub zainicjalizowany submoduł z LFS zakończył próbę odmową. Testy nie pobierają plików LFS ani submodułów z sieci. Do sprawdzenia pozostają wybór projektu, aktywna sesja oraz komunikaty okna na różnych komputerach.

## HOST-14

Wiersz: HOST-14

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł z przebiegu 36b w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `49eb969d9432bc2cbb7a64c5eba3718feab43582e2e3dc572c4598628771028a`

Test: `no_project_respects_nested_ignore_rules_and_private_files_without_needing_a_checkout`, `a_bad_scratch_payload_never_writes_a_parent_or_colliding_file`, `scratch_rejects_replaced_roots_links_special_files_and_nested_repositories`, `limited_handoff_survives_restart_and_only_a_trusted_unrestricted_owner_can_lift_it`, `a_pending_or_moved_session_cannot_restore_files_before_the_journal_refuses_a_rewind`

Kroki: W katalogu testowym „No project” przygotować plik binarny, pusty katalog, zagnieżdżone reguły ignorowania oraz prywatne pliki. Osobno spróbować przenieść dowiązania, plik specjalny, repozytorium, kolidujące nazwy, ścieżki wychodzące do rodzica, ponad 10 000 wpisów i plik o rozmiarze 50 MiB, który wraz z nagłówkiem przekracza budżet. Uruchomić ograniczoną sesję z zapisanym wyższym poziomem i flagą pełnego dostępu. Sprawdzić zgodę z różnych połączeń oraz próbę cofnięcia zmian po rozpoczęciu transferu.

Wynik: Częściowy. Zwykłe pliki oraz pusty katalog zostały odtworzone. Reguły ignorowania, pliki prywatne i wyjątkowe ścieżki nie trafiły do celu. Niewłaściwy pakiet został odrzucony bez zapisu. Sesja zachowała górną granicę `ask` po restarcie mimo wyższego ustawienia. Klient zarządzany, starszy i klient w niezaufanym projekcie nie mogli zdjąć ograniczenia. Uprawniony klient po osobnym potwierdzeniu zdjął limit bez automatycznej zmiany trybu. Przed zmianą blokady cofanie zdążyło przywrócić plik mimo odmowy zapisu dziennika. Po zmianie zarówno oczekujący, jak i zakończony transfer pozostawiły plik bez zmian. Wyświetlenie linku i ponowne otwarcie rozmowy w oknie na drugim komputerze pozostają do sprawdzenia.

## CLI-07

**Instalacja rozszerzeń**

Wiersze: CLI-07, PLG-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `plugin_cli_validates_the_manifest_then_copies_updates_lists_and_removes_it`, `plugin_events_use_the_active_session_and_settings_and_waits_are_bounded`, `update_copies_each_plugin_again_from_where_it_was_installed`, `update_takes_a_bundled_plugin_from_main_unless_it_needs_a_newer_agent`, `a_tool_name_over_the_api_limit_keeps_the_plugin_stopped`

Kroki: Uruchomić `agent plugin` na kontrolowanym katalogu i wtyczce wbudowanej. Zmienić źródło, wykonać update, listę i usuwanie. Spróbować niepoprawnego JSON, pustego polecenia, brakującego programu i nowszego `minAgent`.

Wynik: Poprawne polecenia kopiują rozszerzenie z właściwego źródła i usuwają je z testowego HOME. Wtyczka pisze w swoim katalogu. `/plugins` pokazuje numer wersji, opis, `@Fixture` i przyczynę awarii drugiej wtyczki. Błędne polecenia i manifesty zostały odrzucone. Aktualizacja z kontrolowanych danych pominęła wariant wymagający nowszej wersji.

## PLG-02

**Polecenia i narzędzia rozszerzeń**

Wiersze: PLG-02, PLG-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `plugin_cli_validates_the_manifest_then_copies_updates_lists_and_removes_it`, `plugin_events_use_the_active_session_and_settings_and_waits_are_bounded`, `plugin_results_and_history_stay_with_the_requesting_window`, `a_running_plugin_offers_and_answers_its_slash_commands`, `a_plugin_tool_distinguishes_an_abort_from_a_process_exit`, `a_tool_name_over_the_api_limit_keeps_the_plugin_stopped`, `tools_settings_and_panels_reach_the_agent`, `blocks_edits_and_state_changing_commands`

Kroki: Uruchomić procesy wtyczek czytające JSONL, jeden z nieistniejącym programem, drugi zgłaszający komendę i narzędzie bez schematu. Przesłać polecenie bez odpowiedzi i poprawne. W trakcie zgody na narzędzie spróbować uruchomienia komendy. Zasymulować przerwanie i zakończenie procesu oraz weryfikację planu.

Wynik: Lista zawierała tylko działające komendy. Argument `wait` zakończył się po limicie komunikatem `fixture did not answer /statuslog.`. W trakcie tury polecenie okna odmówiono i nie dostał go model. Po zakończeniu nadawca dostał `Reply.`. `fixture__record` miało pusty schemat obiektu. Tryb ask zgłosił zgodę i dopuścił pojedynczą operację. Sprawdzono nazwy manifestu i limit API, blokadę zmian w planie oraz odmienne błędy anulowania i zamknięcia procesu.

## PLG-04

**Ustawienia wtyczek**

Wiersz: PLG-04

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `plugin_cli_validates_the_manifest_then_copies_updates_lists_and_removes_it`, `plugin_events_use_the_active_session_and_settings_and_waits_are_bounded`, `tools_settings_and_panels_reach_the_agent`

Kroki: Ustawić przez `/plugins set` pole logiczne i napis, sprawdzić wejście procesu i zachowanie złego typu oraz odrzucenie uszkodzonej definicji.

Wynik: Częściowy. Wartości `false` i `off` zostały zastąpione przez `true` i `on`. Polecenia, wywołania narzędzi i powiadomienia niosą `context.settings`. [Próba PTY](#plg-09) potwierdziła edycję obu wartości klawiszem Enter w terminalu. Do sprawdzenia pozostaje obsługa w oknie.

## PLG-05

**Źródło konta usagefleet**

Wiersze: PLG-05, PLG-10

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `plugin_cli_validates_the_manifest_then_copies_updates_lists_and_removes_it`, `a_usagefleet_pool_gets_plain_messages_at_its_own_server_and_reports_stacked_windows`, `plugin_results_and_history_stay_with_the_requesting_window`

Kroki: Zainstalować dołączone dane usagefleet w odrębnym HOME. Spróbować błędnego typu i nieistniejącej nazwy. Sprawdzić żądania dostawcy do kontrolowanego odbiorcy i odmowę wpisania prywatnych danych w komendzie okna.

Wynik: Częściowy. Potwierdzono operacje instalatora i wymianę wiadomości w izolowanym teście dostawcy. [Próba PTY](#plg-09) potwierdziła logowanie i zachowanie konta w terminalu. Do sprawdzenia pozostaje obsługa w oknie, które wymaga wpisywania takich danych w interfejsie kont.

## PLG-06

**Zdarzenia wtyczki oraz kontekst konta**

Wiersze: PLG-06, PLG-07

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis źródeł CLI ma SHA-256 `3a90eb8c0cd73d183c165ae214a88d053d4932a810ea7d2298afae902e4f9224`.

Wersja: CLI 0.1.142, macOS 27.3 arm64, Rust 1.100.1

SHA-256: `8625f5d9e7b9d370a58c101379137f0cd7d63a221a202f9cea31d2c31aa4b396` (CLI)

Test: `plugin_events_follow_clear_resume_and_account_replacement_even_when_model_lists_fail`, `plugin_events_use_the_active_session_and_settings_and_waits_are_bounded`, `a_subscription_supplies_both_windows_to_plugins_without_sending_the_credential`, `a_plugin_block_that_moves_the_session_to_the_next_account_tells_the_plugins`, `plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows`, `an_inherited_descriptor_never_keeps_a_closed_session_locked`

Kroki: Uruchomić przez `cargo test --locked` proces wtyczki rejestrujący komunikaty JSONL. Porównać kolejność, identyfikator sesji, ustawienia i klucze kontekstu przed i po narzędziu, przy udanej oraz nieudanej odpowiedzi modelu. Po niedostępności wszystkich katalogów modeli wybrać konto, zastąpić je, wskazać wiersz panelu, wyczyścić sesję i wznowić poprzednią. Osobno zbadać konto z kluczem API oraz subskrypcję ze sztucznymi oknami zużycia.

Wynik: W pierwszej sekwencji wtyczka odebrała kolejno `session_start`, `tool_call`, `tool_result`, dwa `prompt_end`. W narzędziu zgadzały się nazwa, wejście i wynik. Udana tura przekazała `error: null`, a kolejna dokładnie błąd tury. W drugiej sekwencji wystąpiły `session_start`, `account_change`, `account_replace` z oboma ID, `panel_select` z panelem i wierszem oraz `session_start` dla nowej i przywróconej sesji. Dla każdej wiadomości zgadzał się katalog, model i identyfikator sesji. Przy niedostępnym katalogu modeli dostawca, nazwa i ID konta oraz użycie miały wartość null. Dla klucza API tylko ID konta i użycie były null. Subskrypcja przekazała nazwę `fixture`, ID `fixture-account` i po odpowiedzi `fiveHourPct: 26`, `sevenDayPct: 91`, bez tokenów. Dodatkowy test z duplikatem deskryptora odtworzył niezamierzoną zmianę ID przy szybkim wznowieniu. Jawne zwolnienie blokady po zamknięciu ostatniego właściciela usunęło problem, a rzeczywiście otwarta sesja nadal wymusza kopię.

## PLG-08

**Filtrowanie promptu**

Wiersz: PLG-08

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `first_block_refuses_the_prompt_after_earlier_rewrites`, `plugin_results_and_history_stay_with_the_requesting_window`, `plugin_events_use_the_active_session_and_settings_and_waits_are_bounded`, `a_plugin_error_allows_the_prompt_but_an_explicit_block_tries_each_account_only_once`, `a_crashed_plugin_lets_prompts_through_and_reports_why`, `an_account_a_plugin_blocks_until_a_reset_moves_the_session_to_the_next`, `a_plugin_block_that_moves_the_session_to_the_next_account_tells_the_plugins`

Kroki: Wprowadzić reguły przekształcenia, zmiany konta i odmowy. Powtórzyć bez odpowiedzi, z błędem procesu i odpowiedzią JSON-RPC `error`. Dwa tymczasowe konta tego samego dostawcy odroczyć do wskazanej daty i sprawdzić kolejność wpisów.

Wynik: Wcześniejsza transformacja trafia do kolejnego rozszerzenia. Brak uzasadnienia dał `fixture blocked the prompt.`. Brak odpowiedzi w czasie, błąd lub zamknięcie wtyczki pozwoliły kontynuować. Przy odmowie ograniczonej do konta dotarło `account_change`. Po odmowie obu zarejestrowano dokładnie jedną próbę na każde konto, `Budget exhausted.` i brak wywołania modelu.

## PLG-09

**Status i panele wtyczki**

Wiersz: PLG-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `status_and_account_labels_reach_the_ui`, `tools_settings_and_panels_reach_the_agent`, `plugin_panels_are_private_ephemeral_and_never_report_unassigned_rows_to_windows`, `a_crashed_plugin_lets_prompts_through_and_reports_why`

Kroki: Sprawdzić etykiety, stany oraz panel w osobnych klientach i po zakończeniu procesu.

Wynik: Zaliczone w terminalu, przez lokalne połączenie oraz w aplikacji ADE 0.1.138 na Studio. Próby objęły [ustawienia i panele w terminalu](#ustawienia-logowanie-i-panele-w-terminalu), [negocjację uprawnień i filtrowanie](#statusy-wtyczek-w-lokalnym-oknie), [stan w oknie oraz konta o tej samej nazwie](#status-w-oknie-i-konta-o-tej-samej-nazwie) i [zachowanie wtyczki przy konkurencji i awarii](#obcy-panel-i-zakończenie-działania-wtyczki).

### Ustawienia, logowanie i panele w terminalu

Wiersze: PLG-04, PLG-05, PLG-09, PLG-10

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis CLI zgodny z przebiegiem 39. SHA-256 plików w `plugins/usagefleet` wynosi `8379f4dffe53d5b49c6d83c497fea3160c4d3b28682ef486eadd2330ab354ea0` dla `index.ts`, `4c69ffadaff159a07df33e7ff0f61b01b1bf47e94755fa5f28a726e1259b10be` dla `index.test.ts` i `2fd4e0f9af8ddfce493a1ae59b779fc73b249a5ee3fd21ae35563072512a6caf` dla `plugin.json`.

Wersja: CLI 0.1.142, UsageFleet 0.7.0, Bun 1.5.0, macOS 27.3 arm64.

SHA-256: `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` (CLI), `6004e961d92ae9e45f2dcf42712e62418376cb9a067bc32b8351ecacdae3a309` (`cli-pty.py`), `25df7b3359be7efb1dda431a2729ca2b83642908e53efa97703457a2bbb0f611` (`pty-16.log`), `5240e8bdd6a82a4a83a0c5d075c07d9b5fafed8d0801973d0c15f80c70d6175f` (`usagefleet39.log`).

Test: `plugin_contract` w `cli-pty.py`, `usagefleet_updates_the_picked_pool_while_the_model_stays_on_anthropic`, `a_plugins_usagefleet_server_is_saved_as_a_usagefleet_account_with_its_url_and_token` i `bun test index.test.ts` w `plugins/usagefleet` z prywatnym katalogiem domowym.

Kroki: Włączyć testową wtyczkę Orchard i sprawdzić jej status, etykietę w `/account` i odpowiedź na nieznaną metodę. Podczas otwartego `/plugins` zgłosić konkurencyjny panel. Wejść klawiszem Enter do ustawień, przełączyć wartość logiczną i wpisać tekst. Uruchomić komendę wtyczki. Wybrać drugi wiersz przed i po odświeżeniu panelu. Zamknąć panel przez `null`. W `/login` wybrać subskrypcję wtyczki, zaakceptować adres serwera lokalnego i wpisać sztuczną wartość. Zakończyć proces wtyczki kodem 7. Odłożyć katalog wtyczki poza profil i odpalić nowy proces na modelu zapisanego konta UsageFleet.

Wynik: Przeszło dziewięć z dziewięciu grup skryptu, dwa wymienione testy Rust oraz 17 z 17 testów UsageFleet. Etykieta konta `PearLabel` była widoczna. SGR dla `ok`, `warn` i `error` odpowiadały kolejno `#3fdc6a`, `#ffb340` i `#ff5c57`. Nieznana metoda zwróciła błąd `-32601 Method not found` z pierwotnym identyfikatorem. Okno ustawień terminala zachowało pierwszeństwo. Dysk i `context.settings` zawierały `true` oraz `Bartlett`. Oba zdarzenia wyboru miały ID drugiego wiersza. Zamknięcie panelu pozwoliło bez dodatkowego Escape wykonać `/login`. Terminal maskował wpisaną wartość. Po zatrzymaniu pokazał `Exited (exit status: 7): Last fixture line`. Bez wtyczki nowy proces wykonał udaną turę na adresie lokalnej puli z zapisanym kontem. Osobno potwierdzono zachowanie modelu po zmianie wartości, wyświetlanie skrótu i nazwę grupy zależną od ustawienia. Próby nie obejmowały rzeczywistej usługi UsageFleet ani oceny interfejsu ADE.

### Statusy wtyczek w lokalnym oknie

Wiersz: PLG-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Spis CLI zgodny z przebiegiem 41. Spis 53 plików ADE Core względem `ade/`, według reguły z początku dokumentu dla `Cargo.toml`, `Cargo.lock`, `core/Cargo.toml`, `core/src/**` i `core/tests/**`, miał SHA-256 `827570899860699e27918127aa65ed9bb42ab35dbb8747eb65068a10f9d08464` w próbie 41 i `be60cc978d3e1664eb4918319e85e933db7d9f7085998978e56d8af52ed54142` w próbie 42.

Wersja: CLI 0.1.142, ADE Core 0.1.138, Rust 1.100.1, macOS 27.3 arm64.

SHA-256: `2cd6840ec0266976eca14ae81fea207629255eed4e152b5d9cdb6cf92eab8789` (CLI), `e1eec27eb763ed4d7614e3b90581af2eb95ed7621a6e22134a8f4b8dd783848a` (`plugin41-red.log`), `5688d9efb969a896709015cba4e25c77de1d082916c9c7b0faecf4ec9dd10293` (`full-41.log`), `825f6dbba26b665a908d3e2113fe26278427055582ca070cae58052bbe70408c` (program testów ADE Core w próbie 42), `4cd4534574e5c3d2a301d5a59eaf62a046ae62e59805fb8785a56ffc6333af9d` (`statuscore42-red.log`), `4a138cf41176b3cc36e0b0568171d04fe502f9ba71a8d394b5830ebd1d86754b` (`statuscore42a.log`), `3e45baa701b46aee0ad437e6b45c112b12f38e6684d44cfcb3761a9dfcf0232d` (`plugin-scan41-red.log`), `10bdcf3b82d879d785908fe7de91a7f1871053e49b949766c4cbfad59af5c7ec` (`plugin-scan41a.log`).

Test: `serve::status`, `plugin_status_follows_the_current_session_and_transfer_limit_without_replay`, `attach_by_prefix_and_reattach_by_pid_relay_the_same_running_session`, `plugin_status_is_live_and_local_and_never_treated_as_an_acp_transcript_item`, `unsafe_or_malformed_plugin_status_never_reaches_a_window` oraz `Protocols.test_plugin_status_snapshot_fields`.

Kroki: Uruchomić testy serwera po ustawieniu prywatnego HOME. Podłączyć dwóch odbiorców z obsługą statusu i jednego bez tej obsługi. Zlecić wtyczce zmianę, powtórzenie i wyczyszczenie stanu. Sprawdzić kolejność względem odtwarzania historii, zawartość dziennika, wznowienie i wyłączenie po zmianie warunków transferu. Powtórzyć dla rozmowy prywatnej, limitu uprawnień i połączenia przez pośrednika sieciowego. W `ade/core` wykonać `cargo test --offline --locked --features specta -- plugin_status log::`. Podawać nieprawidłowe dane w każdym polu, także w tekście rozdzielonym pomiędzy style. W skrypcie kontrolnym sprawdzić wykrywanie usuniętego pola statusu.

Wynik: Przed zmianą serwer nie oferował statusu, a pośrednik przepuszczał żądanie tej funkcji. Po zmianie tylko uprawnione lokalne okna dostają pojedynczą migawkę po `live` oraz zmiany, w tym pustą listę po wyczyszczeniu. W dzienniku i historii nie ma etykiet. Próba adaptera wykryła przyjęcie krótkiego `api key abc` bez separatora. Po użyciu słownika pól i prefiksów z modułu redakcji zaliczono 12 z 12 testów. Samo zachowanie redakcji logów pozostało takie samo. Skaner po poprawce rozpoznaje pola obiektów budowanych poza ramką wysyłaną do klienta. Wynik pełnego zestawu ADE Core w tabeli dotyczy poprzedniej próby 41. Pierwsze uruchomienie tej próby bez autora Git w pustym HOME zakończyło się trzema błędami w testach historii Git. Powtórzenie z fikcyjną nazwą i adresem wyłącznie w procesie testowym przeszło bez błędów.

### Status w oknie i konta o tej samej nazwie

Wiersz: PLG-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi z przebiegu 41.

Wersja: CLI 0.1.142, ADE 0.1.138, macOS 27.3 arm64.

SHA-256: `2cd6840ec0266976eca14ae81fea207629255eed4e152b5d9cdb6cf92eab8789` (CLI), `54586803c85c739fb834550fd10baa4107775b58000c207155ef10bb8a5bd882` (`nav18`), `23698ad991f406e25568c0e30fa06bb2e5b19ccb6bdeebb185b347ae1d776f01` (pierwszy scenariusz), `e76405ea72bbfc440307da54895c7bcf1654f66cf256aa8656978e8a27593665` (`status-nav18-red2.log`).

Test: `ade/web/e2e/plugin-status.e2e.ts`, w pierwszym przebiegu filtr `-g "renders live plugin status"`.

Kroki: Z katalogu `ade/web` wskazać przez `ADE_AGENT_CLI` i `ADE_APP` testowy CLI i plik wykonywalny paczki. Przy własnych HOME, TMPDIR i porcie CEF wykonać `bun run e2e e2e/plugin-status.e2e.ts --workers=1`. Zlecić zmianę statusu z okna. Porównać terminal i pasek okna, etykiety dwóch kont `Local pool` u różnych dostawców, prywatny panel i jego wybór. Sprawdzić widok po wyczyszczeniu, odłączeniu, wyłączeniu wtyczki oraz w rozmowie prywatnej i po wznowieniu z limitem.

Wynik: Na `nav18` proces wtyczki zwrócił `Applied`, a terminal wyświetlił `Orchard meter`. Test zatrzymał się po 10,3 s na braku elementu `role=status` z nazwą `Plugin status`. Była to próba kontrolna sprzed wdrożenia statusów w interfejsie.

SHA-256: `bf74da8ebcef67ce759ec2dfdf414fd2f8898872334f5a4839e8a063dc68ec5f` (pakiet `nav19/dist/tauri/ADE-macos-arm64.zip`), `23ce6e89a8af8e5e935c53ac92116793ac771181712def286ee4afd243ff8f49` (plik wykonywalny ADE), `f363f39d2a91c3fd601dea3fd2878e1e973012f768418afa6ba4688c493ebf92` (cztery scenariusze), `be956140bd1d42e81a6810b1fcac9b0b99f635e096ab52528608d81e99c0bfe4` (`status-nav19-third.log`), `3eff48af1751634a973c3c2e5d66414248f423badbccc28e5b7c038cfcee5fe3` (spis 10 plików PNG z `shasum -a 256 *png` w katalogu `agent-cli/status-nav19-third-shots` na Studio).

Wynik: W paczce `nav19` przeszły cztery z czterech scenariuszy w 39,4 s. Pierwsze uruchomienia wskazały dwie pomyłki w scenariuszu. Po wybraniu wiersza trzeba zamknąć potwierdzenie „Selection sent.”, a profil przekazany z limitem `ask` odmawia całej komendy `/account` i zachowuje szkic. W teście powtórzono obie akcje z tymi oczekiwaniami.

Porównanie: Terminal zgłosił `Orchard meter`. W ADE na pasku obok tytułu widnieją właściwe wartości 18%, 53% i 95% w trzech odrębnych kolorach. Na zrzutach jasnych i ciemnych przy 1100 × 780 i 720 × 620 px w skali 2 wartości mieszczą się między tytułem a przyciskami. Przy 1100 px sprawdzono też `/account`, Ustawienia → Providers oraz prywatny panel. Dwa konta `Local pool` otrzymały odpowiednio „Pear harvest” i „Apple harvest” zgodnie z dostawcą. Skrót tokenu daje tylko `••••`, treść ukrytego pola wiersza zastępuje napis `[secret]`. To rozszerzenie Agenta wykorzystujące jego protokół wtyczek. Obserwacje dotyczą terminala i ADE, bez wniosków o równoważności pikselowej z innym interfejsem.

Po odłączeniu, wyłączeniu wtyczki i odebraniu pustej migawki znikają wskaźnik i etykiety. Przy powrocie po odłączeniu niezależny odbiorca potwierdził zmianę stanu na serwerze. Wątki prywatny i ponownie otwarty z testowym pokwitowaniem transferu ograniczającym tryb nadal pokazują wskaźnik w terminalu, a do ADE zwracają pustą listę. Sprawdzono historię okna i procesu CLI, rekordy rozmowy, pamięć trwałą przeglądarki, żądania dostawcy, obserwatora bez obsługi statusu i wszystkie zwykłe pliki w testowym `.agents` poza źródłem wtyczki i wejściowym plikiem kont. Nie znaleziono danych kontrolnych.

### Obcy panel i zakończenie działania wtyczki

Wiersz: PLG-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w przebiegu 41. Powtórzenie na tym samym pakiecie `nav19` z rozszerzonym testem okna.

Wersja: CLI 0.1.142, ADE 0.1.138, macOS 27.3 arm64.

SHA-256: `bf74da8ebcef67ce759ec2dfdf414fd2f8898872334f5a4839e8a063dc68ec5f` (pakiet ADE), `23ce6e89a8af8e5e935c53ac92116793ac771181712def286ee4afd243ff8f49` (plik wykonywalny ADE), `2cd6840ec0266976eca14ae81fea207629255eed4e152b5d9cdb6cf92eab8789` (CLI), `30254383fc23b28151808187da86c23129c82ebbe8e01215c3f507075b8f7f96` (test z pięcioma scenariuszami), `17fe86ac6252a8c4596a584c3ba03992298d70bb1ef6c11ea23b1fa300b4bd75` (`status-nav19-fourth.log`), `cd9d13fcfd3f8083ce930af6e079a9af5e7bd22b98c49b189283836eb412ab9f` (spis 10 plików PNG w `status-nav19-fourth-shots.sha256`).

Test: `bun run e2e e2e/plugin-status.e2e.ts --workers=1` w `ade/web`. Zestaw obejmuje też próbę „another client's panel cannot replace /account, and plugin exit retires its live labels”.

Kroki: Zostawić otwarty panel `/account` z widocznymi etykietami w aplikacji. Z drugiego połączenia z tym samym CLI zażądać innego panelu, sprawdzić jego właściciela oraz potwierdzenie zamknięcia przez `null`. Następnie zgłosić nieznaną metodę `ui.unknown`. Odebrać we wtyczce odpowiedź na ten konkretny identyfikator, zapisać dwa różne komunikaty do stderr i zakończyć proces wtyczki kodem 7. Sprawdzić stan kont i wynik `/plugins`.

Wynik: Przeszło pięć z pięciu scenariuszy w 47,5 s. Drugi klient dostał wiersze z własnym numerem żądania i potem jednoznaczne zamknięcie. W oknie pozostał panel kont. Wtyczka odebrała `-32601 Method not found` pod oryginalnym identyfikatorem i zakończyła pracę. W otwartym panelu kont zniknęły obie etykiety, a po zamknięciu nie było już paska statusu. Panel wtyczek wskazał `Exited (exit status: 7): Last fixture line` bez poprzedniego wiersza stderr. Formatowanie i 96 reguł Oxlint dla pliku testu przeszły bez zgłoszeń. Próba obejmowała funkcje okna i procesu CLI. Przy starcie lokalnej paczki CEF raportował błąd weryfikacji podpisu `-67030` i odmowę rozszerzenia piaskownicy. Wynik nie potwierdza podpisu dystrybucyjnego ani notaryzacji.

## EVT-01

**Tekst i komunikaty**

Wiersze: EVT-01, EVT-03

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `a_refused_prompt_ends_as_refusal_and_stays_out_of_the_next_request`, `tool_events_become_tool_call_updates`, `context_use_title_and_notices_reach_the_editor`, `window_help_and_shortcuts_share_terminal_entries_even_while_a_turn_runs`

Kroki: Odebrać strumień, odmówić odpowiedzi i odczytać komunikaty oraz osobną pomoc podczas aktywnej tury.

Wynik: Częściowy. Zdarzenia rozdzielają treść i myślenie. Odmowa i komunikaty przychodzą z właściwym stanem, a prywatna pomoc nie zmienia historii. Brak porównania renderowania Markdown, kodu, linków, wielowierszowych błędów i pouczenia o cofnięciu.

## EVT-02

**Narzędzia i zadania**

Wiersze: EVT-02, EVT-04, EVT-05

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `tool_events_become_tool_call_updates`, `a_script_runs_its_tool_calls_in_order_and_returns_its_value`, `a_repository_outside_trusted_projects_runs_no_hooks_and_counts_them`, `failures_go_back_to_the_model_for_three_rounds`, `edit_hooks_show_a_count_and_their_commands_and_failures_only_when_expanded`, `subagent_stdin_tools_and_outbox_follow_the_headless_protocol`

Kroki: Rozpocząć wywołanie narzędzia wraz z wynikiem zagnieżdżonej operacji. Uruchomić projekt bez zaufania i zgodę na hook w ustawieniach testowych. Przechwycić wpisy zakończenia subagenta.

Wynik: Częściowy. Sprawdzono treść i kolejność operacji oraz brak hooków z niezaufanego katalogu. Błędy hooków trafiają do modelu. Brakuje kontroli czasu i postępu w oknie, zagnieżdżenia kart Code w trakcie tury i po powrocie, otwartego pytania dla hooka oraz wszystkich pól podsumowania pierwszoplanowego subagenta.

## EVT-06

**Wskazówka i wiadomość od innego agenta**

Wiersze: EVT-06, EVT-07

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `steering_does_not_create_a_phantom_turn_or_change_the_queued_prompt_on_restart`, `steering_is_visible_once_and_does_not_start_a_new_turn`, `a_message_reaches_the_other_session_as_a_follow_up_and_idle_notifies_the_sender`, `a_background_bash_call_runs_async_and_its_exit_is_the_late_result_a_wait_receives`

Kroki: Wysłać wskazówkę i późniejszą wiadomość do pracującej sesji, następnie sprawdzić odbiorcę innej sesji i wynik pracy w tle.

Wynik: Częściowy. Potwierdzono położenie wskazówki w strumieniu, wiadomość kontynuacji i późny wynik powłoki. Do sprawdzenia pozostają wiersz nadawcy, rozwijanie Ctrl+O i kolejność wyświetlania odpowiedzi również dla cronów i subagentów.

## EVT-08

**Powiadomienie i strona**

Wiersze: EVT-08, EVT-09

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142, ADE Core 0.1.138

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI), `0ba40c8c864bc934df52c9990c7bf2ae6de14b3878ab17e4f91e2a5512b60aef` (testy rdzenia)

Test: `cli-pty.py`, `a_page_published_with_no_terminal_attached_opens_in_the_next_one_that_attaches`, `a_page_is_a_live_request_not_a_link_from_replayed_or_arbitrary_content`, `the_spinner_follows_running_and_a_new_turn_clears_the_notifications`

Kroki: Przekazać adres testowej strony bez terminala, następnie po dołączeniu. Powtórzyć na PTY przez SSH, lokalnie i z niepoprawnym adresem. Sprawdzić kanał powiadomień terminala.

Wynik: Częściowy. Adres trafił do aktywnego klienta bez odtworzenia w historii. Przy SSH przyszła wskazówka kliknięcia. Sprawdzono atrapę systemowego `open` oraz zmiany stanu cmux. Nie otwierano realnej przeglądarki. Brak porównania treści i adresata rzeczywistego powiadomienia systemowego.

## EVT-10

**Koniec tury i kompakcja**

Wiersze: EVT-10, EVT-11

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `a_priced_model_reports_the_session_cost_and_the_turn_tokens`, `a_nearly_full_context_is_compacted_before_the_next_request`, `context_use_title_and_notices_reach_the_editor`, `a_refused_prompt_ends_as_refusal_and_stays_out_of_the_next_request`, `session_cancel_stops_a_running_command_and_ends_the_turn_as_cancelled`

Kroki: Porównać zdarzenia zużycia, końca tury i zbliżania się do limitu w kontrolowanym modelu.

Wynik: Częściowy. Potwierdzono pola użycia i zdarzenie streszczenia, odmowę i przerwanie. Brak sprawdzenia widocznej stopki, każdej przyczyny zatrzymania, czasu sesji i licznika przed i po kompakcji w oknie.

## EVT-12

**Identyfikator i nazwa**

Wiersze: EVT-12, EVT-13

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `session_actions_create_independent_threads_and_confirmations_belong_to_one_connection`, `worktrees_keep_the_conversation_and_delete_only_a_rechecked_confirmed_selection`, `a_manual_or_generated_title_reaches_connected_windows_the_picker_and_a_restart`, `a_delayed_title_updates_an_idle_picker_and_never_takes_back_a_manual_name`

Kroki: Sprawdzić nowe sesje z `/clear`, `/clone` i importu. Zmienić katalog i odczytać ID. Opóźnić odpowiedź modelu nadającą nazwę i w kolejnej próbie nadać własną w trakcie oczekiwania.

Wynik: Częściowy. Proces, wpis `session_info`, lista `connect --sessions`, terminal i odbiorca aktualizacji uzgodniły tytuł. Nazwa ręczna wygrała z późniejszą odpowiedzią. Przejście do worktree zgłosiło nowy katalog i ID. Brak całościowego porównania wszystkich odpowiadających tym krokom widoków okna.

## EVT-14

**Decyzja recenzenta i obrazy**

Wiersze: EVT-14, EVT-15

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi opisanymi w sekcji „Odtworzenie na Studio”.

Wersja: CLI 0.1.142

SHA-256: `2d4980f2e571250b036e18d93ce11776a4bb27d1cf5a681deb644b364780bf61` (CLI)

Test: `print_permissions_and_auto_reviews_control_the_real_tool`, `malformed_streamed_tool_inputs_and_auto_decisions_retain_the_original_evidence`, `image_slots_put_kept_images_back_under_their_tags`, `image_tags_sit_right_under_their_prompt`, `an_image_in_the_prompt_reaches_the_model_next_to_the_text`, `user_messages_show_names_not_file_contents_or_context_live_and_after_a_process_restart`

Kroki: Porównać decyzję i uzasadnienie operacji oraz nazwy i kolejność obrazów na żywo i po powrocie.

Wynik: Częściowy. Przyjęcie i odmowa sterują faktycznym wywołaniem, a dziennik zachowuje powód. Znaczniki obrazów są pod wiadomością w teście terminala. Protokół przekazuje nazwy, a model dostaje obraz. Pozostaje porównanie końcowych wierszy w oknie, także dla odmowy i kilku wklejeń.
