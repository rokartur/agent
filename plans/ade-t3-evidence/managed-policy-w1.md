# Polityka zarządzana: źródło, blokady i twarde limity

Odniesienie dla obu wierszy: T3 Code `3f4e5a2`, `docs/user/managed-policy.md`, `apps/server/src/policy/`, `apps/web/src/components/ManagedPolicy.tsx`.

## CFG-22

Wiersz: CFG-22

Data: 2026-12-23, przebiegi CI dopisane 2026-12-24

Rewizja: commity `bf5f549f`, `57a82bbe` i `55765068` na bazie `d5e2b573`. ADE 0.1.138. macOS Studio: podpisana paczka debug z drzewa `d204c23f`, `ade-tauri` SHA-256 `ead2456f49464272537363f54d5918adf40f78cd9d3eb4886c9b06e2cfa39045`. Pierwszy przebieg, sprzed `55765068`, miał paczkę `48c52d278e72304dc6d2f7c01b8b8f52d0c2e80f9d8a4375d922f42d03d83717`. Linux arm64 w kontenerze, tylko sprzed `55765068`: paczka release `ADE-linux-aarch64.tar.gz` SHA-256 `b3bdeed636b143d943077c84b4c6ecae161600d039ad1c200331ff441b47215f`, `ade-tauri` SHA-256 `18fb429e3caebcddf63e3c2446d7e1baa230d25fa532a30395e6aef3a90748a4`.

Wynik: macOS, Linux i Windows przeszły, z plikiem systemowym na każdym z nich i z Rejestrem na Windows. Na macOS w CI przeszedł też odczyt polityki z `/Library/Managed Preferences`, w `tauri.yml` 51495962207 (rewizja a63fd238). Aplikacja czyta politykę z jednego źródła, a odmowa wynikająca z polityki nazywa organizację i podaje `supportUrl`. Zła polityka zatrzymuje start z kodem 1.

Test: Playwright `managed-policy.e2e.ts` (testy 1 i 2) na obu paczkach, `policy::tests` i `policy::managed_tests` w `ade-core`, `managed-policy.test.tsx` w Vitest.

| Wymaganie | Co pokazał przebieg |
|---|---|
| Plik systemowy | W kontenerze paczka release czyta `/etc/agent/policy.json`. `policy show` podaje źródło, „Orchard (https://example.org/help)” i odcisk. Zmienną `ADE_POLICY_FILE` pomija |
| Jedno źródło | Plik razem ze źródłem natywnym to błąd „Choose one source” (`rejects_ambiguous_sources_and_unknown_limits`). Na Windows to samo pokazał e2e z wartością w `HKLM` i plikiem w `C:\ProgramData\Agent` |
| Profil MDM (macOS) | `managed_preferences_accept_only_one_unambiguous_json_document` czyta plik plist z dokumentem JSON i odrzuca zły albo zduplikowany. Odczyt przez aplikację z `/Library/Managed Preferences/com.rokartur.agent.plist` jest w obu testach e2e i przeszedł na macOS w tym samym przebiegu |
| Nazwa organizacji i link | Zablokowany wiersz „Keep awake while agents work” ma „Managed by Orchard.” i link „Get help”. Kliknięcie oddaje systemowi adres `https://example.org/help`. Wiersz bez blokady nic nie dopisuje |
| Blokada pola w obiekcie | Na stronie Notifications zablokowane pole pokazuje „Locked by Orchard (https://example.org/help)”, a adres jest linkiem |
| Blokada w Rust | `set_setting` dla `keep_awake` i `notifications.finished` kończy się błędem z nazwą organizacji. W `settings.json` nie ma `keep_awake` |
| Odmowy dostawców | Instalacja agenta ACP, połączenie ChatGPT oraz aktualizacje OpenCode i fx kończą się tekstem „Orchard (…) manages …”. Tak samo brzmią w kodzie odmowy dla ustawień serwera OpenCode, generatorów tekstu, umiejętności i serwerów MCP agentów, których w paczce nie wywołałem |
| Powód w dzienniku | Zwykły start, bez portu debugowania, zapisuje powód odmowy w `~/.agents/app/ade.log` i na stderr |
| Brzegowy: polityka błędna | Urwany JSON, nieznany limit, nieznane ustawienie, powtórzony klucz w nowym i starym formacie: aplikacja kończy się kodem 1, podaje plik i powód |
| Brzegowy: polityka nieczytelna | Plik z prawami `000` („Permission denied”) i katalog w miejscu pliku także zatrzymują start |
| Bez `desktop` w `clients` | Start kończy się kodem 1 i tekstem „Orchard (…) does not allow the Agent desktop app on this computer.” |

### Poprawki po przeglądzie (`55765068`)

- Kilka odmów nie nazywało nikogo, na przykład „Device policy locks ACP installation.” albo „OpenCode is disabled or managed.”. Teraz nazywają organizację, a wyłączony dostawca ma osobny komunikat.
- Test 2 nie mógł przejść na Windows: polityka w Rejestrze zostawała na ostatnie sprawdzenie, a sprzątanie usuwało ten sam klucz dwa razy i przerywało się na błędzie. Teraz jedno sprzątanie usuwa oba źródła, także w środku testu, i sprawdza, że klucza nie ma.
- Sam znalazłem trzeci błąd. Powód odmowy szedł przez potok dziennika, a proces kończył się, zanim ktoś go odczytał. Na starej paczce w 10 zwykłych startach ze złą polityką powód trafił do dziennika 0 razy, a na stderr 3 razy. Na nowej paczce 20 z 20 w obu miejscach. Wcześniejsze testy tego nie widziały, bo port debugowania wyłącza dziennik.

### Przebiegi w CI

Przebiegi CI. macOS i Linux: `tauri.yml` 51427270660, main `0e5d347d`, paczka release. Windows: 51465713445, gałąź `ade-win-all`, głowa `716dc8eb` z kodem `1bd2e805`. Rust `ade-tauri` na trzech systemach także w 51427270660.

- „a policy names the organization at each lock, and its support page opens in the browser”: przeszedł na macOS (`/Library/Application Support/Agent/policy.json`), Linuksie (`/etc/agent/policy.json`) i Windows (wartość `Policy` w `HKLM\SOFTWARE\Policies\Rokartur\Agent`). Pliki zapisał `sudo`, więc należały do roota.
- „a policy that does not read, or comes from two places, stops the start and says why”: przeszedł na tych samych systemach. Na Windows także zły JSON w Rejestrze i dwa źródła naraz („Choose one source”).
- `policy::managed_tests::a_registry_policy_is_one_unambiguous_json_text`: przeszedł na Windows, `managed_preferences_accept_only_one_unambiguous_json_document` na macOS (`ade.yml` 51427270668).

### Przebiegi

- macOS, paczka debug po poprawkach, port 45200: `managed-policy.e2e.ts` 5 z 5 i `acp-registry.e2e.ts` 2 z 2. `codex-chatgpt`, `opencode-server`, `text-generators`, `fx-acp` i `secret-provider` razem 13 z 13. `external-mcp`, `agent-mcp`, `diagnostics` i `teardown` na porcie 45400 razem 20 z 20.
- Po poprawkach: `cargo test -p ade-tauri --locked` 1643 przeszło. `cargo test -p ade-core --locked`: 548 przeszło, 6 pominiętych, 1 nie. `the_installed_codex_prints_the_committed_schema` porównuje schemat z Codexem na Studio, a ten 2026-12-23 o 02:26 dostał wersję 0.180.0. Ta gałąź nie rusza schematu. Vitest: 2931 przeszło, 2 pominięte. `cargo fmt --check`, clippy z `-D warnings` (też `-p ade-tauri`), oxfmt, typecheck i oxlint bez uwag.

Przed poprawkami:

- macOS, paczka debug, port 45200: `managed-policy.e2e.ts` 5 z 5.
- Linux arm64, paczka release, `GITHUB_ACTIONS=true`, sieć wyłączona: `managed-policy.e2e.ts` 5 z 5. Etap `policy` tego samego kontenera: 9 z 9 kroków, w tym brak polityki, poprawna polityka i pięć odmów startu.
- `cargo test -p ade-core --locked`: 549 przeszło, 6 pominiętych. `cargo test -p ade-tauri --locked`: 1639 przeszło. Vitest: 2931 przeszło, 2 pominięte.
- `cargo fmt --check`, clippy z `-D warnings` (też `-p ade-tauri`), test zgodności bindings, oxfmt, typecheck i oxlint bez uwag.
- Test Rejestru razem z funkcją, którą sprawdza, wycięte do osobnego pakietu: `cargo xwin clippy --tests --target x86_64-pc-windows-msvc -- -D warnings` bez uwag. To kompilacja, nie przebieg. Całego `ade-core` nie da się tak zbudować na Studio, bo `libghostty-vt-sys` nie znajduje nagłówków C dla MSVC.

### Kroki

1. `bun run tauri build --debug --bundles app -- --locked` i `../scripts/sign-tauri.sh` w `ade/web`.
2. `ADE_APP=<paczka>/Contents/MacOS/ade-tauri ADE_E2E_PORT=45200 bunx playwright test managed-policy.e2e.ts`.
3. Linux: skrypt z [linux.md](linux.md), fazy `snapshot web probe build test`. Do kontenera testów doszedł `--tmpfs /etc/agent:uid=1000,gid=1000,mode=755` i `GITHUB_ACTIONS=true`, a `sudo` zastąpił skrypt uruchamiający swoje argumenty.

### Co było symulowane i czego nie sprawdzono

- Na Studio nie powstał żaden plik w katalogu systemowym. Paczka debug na macOS brała politykę z `ADE_POLICY_FILE`. Ta zmienna działa tylko w kompilacji debug.
- Na Studio nie powtórzyłem przebiegu na Linuksie po poprawkach z `55765068`. Zrobiło to CI.
- W kontenerze `/etc/agent` był katalogiem w pamięci, własnością użytkownika testu, a nie roota.
- Nie instalowałem profilu MDM. Odczyt `/Library/Managed Preferences/com.rokartur.agent.plist` pokazuje na razie tylko test jednostkowy na pliku tymczasowym. Od 2026-12-24 oba testy e2e na runnerze macOS zapisują tam binarny plist, taki jak po profilu, i czytają go aplikacją.
- Wartość w Rejestrze zapisał `reg add`, nie GPO. Szablonu ADMX nie importowałem do konsoli GPO.
- Otwarty adres zapisał plik testowy zamiast przeglądarki (`ADE_MEDIA_TOOLS`).

### Różnice względem T3 Code

- Aplikacja uruchomiona z Findera ze złą polityką kończy się bez okna. Powód jest w dzienniku, a na macOS i Linuksie także na stderr.
- Na Windows polityka jest jedną wartością `Policy` z JSON. T3 Code ma też osobne pola szablonu GPO.
- Plik na Windows to `C:\ProgramData\Agent\policy.json`, w T3 Code `C:\Program Files\T3Code\policy.json`.

## CFG-23

Wiersz: CFG-23

Data: 2026-12-23

Rewizja: te same commity i paczki co w [CFG-22](#cfg-22). Testy 3, 4 i 5 przeszły też na paczce po poprawkach.

Wynik: częściowy. Wszystkie limity poza `browserCookieImport` działają po stronie Rust na macOS i Linuksie. Import ciasteczek należy do WEB-07 i na tej gałęzi go nie ma, więc jego limit nie ma czego zatrzymać. Egzekwuje go osobna gałąź `ade-w2-cookies` (`ade/tauri/src/browser/import.rs`, `denied_by`), której tu nie uruchamiałem. Po jej scaleniu trzeba powtórzyć ten wiersz.

Test: Playwright `managed-policy.e2e.ts` (testy 3, 4 i 5) na obu paczkach oraz testy Rust wymienione w tabeli.

| Limit | Co pokazał przebieg |
|---|---|
| `maxRuntimeMode`, start w `full access` | Sesja z zapisanym trybem `full-access` przy limicie `ask` pokazuje błąd „limited to ask”. Agent testowy dostał `session/new`, ale ani trybu `full-access`, ani `session/prompt`. W historii nie ma tury |
| `maxRuntimeMode`, agent w terminalu | Agent, który sam ustawia uprawnienia w swoim terminalu, nie startuje. Program nie został uruchomiony |
| `maxRuntimeMode`, zgoda na plan | Zgoda nie proponuje trybu powyżej limitu, a odpowiedź z takim trybem jest odrzucona (`a_permission_does_not_offer_a_mode_beyond_the_limit`) |
| `maxRuntimeMode`, edycja programu | Zmiana `binaryPath` i `launchArgs` kończy się błędem „limits the permission mode, which locks the program and launch arguments”. Pole „Binary path” jest wyłączone |
| `clients: ["desktop"]` | Włączenie dostępu klientów kończy się błędem, przełącznik jest wyłączony, strona nazywa organizację |
| `clients` z `local-browser` | Adres `127.0.0.1` działa i paruje klienta. Dodanie innego adresu jest odrzucone. Dla każdej kombinacji sprawdza to `a_policy_that_names_one_kind_of_client_refuses_the_other`, a żądania HTTP `a_policy_refuses_every_request_of_the_kind_of_client_it_denies` |
| `webhookTasks` | Włączenie nasłuchu kończy się błędem. Zapisany nasłuch, nowe żądania i zaległe uruchomienia blokuje `managed_webhook_denial_blocks_saved_listener_new_requests_and_pending_launches` |
| `previewTunnel` | Lista jest pusta z powodem „turned preview tunnels off”, choć użytkownik miał je włączone |
| `worktreeLayoutCommands` | Zatwierdzone polecenie `worktreeLayout.create` nie uruchamia się i nie zostawia pliku |
| `linkedEnvironments` | Włączenie kończy się błędem |
| `telemetry` | Tryb zgłoszeń to `off` z powodem „turns telemetry off”, choć w ustawieniach jest włączona |
| `providers.allowedDrivers` | Lista ma tylko `codex`. Profil innego dostawcy i sesja Claude Code są odrzucone |
| `updates.mode: "off"` | Sprawdzenie i zmiana kanału kończą się błędem. Przycisk i lista kanałów są wyłączone, wiersz CLI podaje organizację |
| `updates.allowNightly: false` | Kanał Pre-release jest wyłączony na liście i odrzucony w Rust. Pozostałe kanały działają |
| `updates.feedUrl` | Adres sprawdza `managed_updates_accept_only_a_fixed_https_directory_and_known_modes`, a użycie własnego kanału `managed_feed_uses_the_mirror_even_when_the_index_names_github` |
| `browserCookieImport` | Klucz jest przyjmowany i nic nie robi. Czeka na WEB-07 |

Ustawienia użytkownika zostają w `settings.json`, więc wracają po zdjęciu polityki.

### Przebiegi

- `managed-policy.e2e.ts`: 5 z 5 na macOS i 5 z 5 na Linuksie.
- Sąsiednie zestawy na macOS, port 45400: 142 z 143. Niepowodzenie w `preview-ports.e2e.ts` to stary tekst odmowy w asercji. Po poprawce asercji: `preview-ports.e2e.ts` 2 z 2. W tym samym przebiegu test kopii karty z `browser-tabs.e2e.ts` :199 raz nie zdążył zamknąć aplikacji w 60 s. W przebiegu 142 z 143 na tej samej paczce przeszedł.
- Wcześniejszy, przerwany przeze mnie przebieg całego zestawu objął pliki od `accessibility` do `serve-answer`: 671 przeszło, 10 pominiętych, 10 nie. Dwa z nich to błędy w samym `managed-policy.e2e.ts`, poprawione przed przebiegiem 5 z 5. Sześć to watchdog Chromium przy zamykaniu, opisany w [teardown.md](teardown.md), jeden to test dźwięku karty w `browser-tabs.e2e.ts` (w powtórce przeszedł), a jeden przerwałem.
- Testy Rust, Vitest i lint jak w CFG-22.

### Kroki

Jak w CFG-22.

### Co było symulowane i czego nie sprawdzono

- Agentami były lokalne programy testowe. Nie używałem kont ani płatnych wywołań.
- Własnego adresu aktualizacji nie sprawdzałem w paczce, tylko w teście jednostkowym.
- Linux miał tylko `managed-policy.e2e.ts`. Na Windows test startu w `full access` jest pominięty, bo agenci testowi używają skryptów POSIX. Odmowę sprawdza tam `ipc::state`.

### Różnice względem T3 Code

- `local-browser` oznacza adres pętli zwrotnej tego komputera, więc obejmuje też przekierowanie SSH. `remote` to każdy dodany adres.
- `connect` i `providers.instances` nie istnieją w Agent. Polityka z tymi kluczami zatrzymuje start jak każda z nieznanym kluczem.
