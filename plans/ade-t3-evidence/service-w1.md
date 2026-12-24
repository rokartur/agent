# Usługa nasłuchu pod prawdziwym systemd

Próby wykonano w jednorazowym kontenerze Ubuntu 24.04 ARM64 na Studio, z systemd 255 jako procesem 1, z polkit, sshd i zwykłym użytkownikiem. Każde polecenie szło przez osobne logowanie `ssh localhost`. Usługi na koncie właściciela Studio nie instalowano. Symulowany był tylko `tailscale`: skrypt w PATH podawał adres `127.0.0.1`.

## CLI-06

Wiersz: CLI-06
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d`; próby w kontenerze `d4a21a6d`, Agent CLI 0.1.159. SHA-256: Linux `8e43cfa576b9485823cba26a702a7b72a3d139b9fe5b9a958efdc2762ac52cbe`, macOS `c9a02d4cc886f82c2ecd202bb9ef97abe848949dd9a01ad689abfd4fbe6f33ed`, Windows GNU `c8461420721de226fbe939e0dc85164effe22d0d84c8407f4297e09c3de72a6e`.
Test: `the_real_service_manager_keeps_the_listener_running` (`AGENT_TEST_REAL_SERVICE=1 cargo test --locked --test service -- --ignored`), pozostałe testy `cli/tests/service.rs`, `cli/tests/service_windows.rs`, testy `service::` w programie, `environments.e2e.ts` w paczce.
Wynik: przeszło na trzech systemach. Linux: kontener z systemd i `ubuntu-latest`. macOS: prawdziwy launchd na `macos-latest`, a przyciski w Ustawieniach z testowym `launchctl`. Windows: odmowa na `windows-latest`.

Linux, kolejno:

1. Przed instalacją `restart` odpowiada `The service is not installed; run agent service install.`, a nieznany argument daje pełną linię `Usage: …`. Kod wyjścia 1.
2. `install` włącza `serve_tailnet`, zapisuje jednostkę, uruchamia ją i włącza linger. Nasłuch odpowiada na porcie z `tailnet_port`.
3. Proces dostał z `service.env` wartość `two words $HOME` bez rozwijania. Wpisy `PATH`, `HOME` i `AGENT_SERVICE_UNIT` z pliku nie zadziałały. `status` nazywa te trzy wiersze i nie pokazuje wartości.
4. `restart` zmienia PID. Po `kill -9` systemd uruchomił nasłuch ponownie (`NRestarts=1`).
5. Po restarcie kontenera nasłuch działał przed jakimkolwiek logowaniem. Po wyłączeniu linger kończył się z ostatnim wylogowaniem i wracał przy następnym logowaniu. `status` podał wtedy `linger-disabled`.
6. `protect` bez terminala pokazał plan i niczego nie zapisał. `protect --yes` zapisał pliki, a systemd podał `OOMScoreAdjust=-900` dla menedżera użytkownika. `protect --undo --yes` usunął te pliki.
7. `uninstall` zatrzymał nasłuch i usunął jednostkę. Połączenie zostało odrzucone, a `restart` znów odmówił.
8. `install --on localhost` przez prawdziwe ssh zainstalował usługę i odpowiedział `Done on localhost.`. Nieistniejący host dał błąd ssh i kod 1.
9. `root` dostał odmowę.

Poprawka z tej serii: w kontenerze bez polkit `loginctl enable-linger` jest zabronione zwykłemu użytkownikowi. Usługa działała, ale polecenie kończyło się samym błędem `Access denied`. Teraz błąd mówi, że nasłuch jest zainstalowany i działa do ostatniego wylogowania, oraz podaje polecenie do uruchomienia. Kod wyjścia zostaje 1. Sprawdzono to w kontenerze bez polkit i w teście `systemd_lifecycle_uses_the_configured_user_directory_and_reports_health`.

Po poprawkach z `df31be98` powtórzono tę część w nowym kontenerze Ubuntu 24.04 z systemd i bez polkit (CLI dla Linuksa SHA-256 `00868b77cd488af3075ae1d2285acc2862c967514f7276237dc8530679191880`):

1. `install` uruchomił usługę i zakończył się tym błędem, `status` podał `Running` i `linger-disabled`.
2. Root wykonał `loginctl enable-linger u`. Dla zwykłego użytkownika logind nadal odpowiadał `Access denied`, więc ponowny `install` w poprzedniej wersji nie mógł się udać.
3. `install` sprawdza teraz najpierw, czy linger jest włączony. Zakończył się kodem 0, a `status` nie podał problemów. `uninstall` usunął usługę.

Okno dopisywało do tego błędu `The listener was not started`, choć nasłuch działał. Zostało samo `Fix what it names, then retry.`

Ustawienia → Środowiska: `environments.e2e.ts` przeszedł w paczce na macOS (ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, CLI `757af4e429572fc863d896a3f190af51fdf610f66af71dd1d20894f1dae88b56`), 7 prób. Przyciski `Accept sessions…`, `Restart listener…` i `Stop accepting…` uruchomiły prawdziwe `agent service`, prawdziwy nasłuch odpowiadał na porcie i przestał po wyłączeniu. Druga próba skonfigurowała i zatrzymała nasłuch przez prawdziwe ssh na 127.0.0.1. Symulowane były `launchctl` i `tailscale`.

Windows w Wine: wszystkie akcje kończą się kodem 1 i tekstem z `agent serve --tailnet`. `serve_tailnet` zostaje wyłączone. `install --on studio` wywołuje `ssh -o BatchMode=yes studio …`, w próbie testowy `ssh`.

CI, przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`), wszystkie poniższe `ok`:

- `macos-latest` i `ubuntu-latest`: `the_real_service_manager_keeps_the_listener_running` z `AGENT_TEST_REAL_SERVICE=1` instaluje usługę pod prawdziwym launchd i systemd. Sprawdza odmowę `restart` przed instalacją i po odinstalowaniu, `serve_tailnet`, odpowiedź nasłuchu na porcie, wartość `two words $HOME` z `service.env`, chronione `HOME`, `PATH` i `AGENT_SERVICE_UNIT`, nowy PID po `kill -9` i po `restart` oraz koniec nasłuchu po `uninstall`. Testowy jest tylko `tailscale`.
- Oba systemy: `an_unknown_action_prints_the_usage_with_protect`, `the_listener_takes_service_env_only_when_the_service_started_it`. `ubuntu-latest`: `systemd_lifecycle_uses_the_configured_user_directory_and_reports_health` (odmowa `enable-linger`, polecenie z `sudo` i udany ponowny `install`, z testowymi `systemctl` i `loginctl`). `macos-latest`: `the_service_installs_reports_restarts_and_uninstalls_through_launchctl_alone`, `status_names_the_variables_of_service_env_and_never_their_values`, `protect_is_refused_off_linux_and_changes_nothing`, `the_plist_runs_the_listener_at_login_and_keeps_it_alive`.
- `windows-latest`: `every_action_is_refused_with_the_command_to_run_instead` (dziewięć wywołań, także `protect` i nieznany argument) oraz `a_mac_or_linux_host_is_still_set_up_over_ssh` (testowy `ssh`).
- Okno, przebieg `tauri.yml` 51427270660 na `0e5d347d`, macOS: „on a simulated tailnet › this computer accepts sessions only after a confirmed plan, and stops for good when access is taken back” i „… another computer is checked and set up over ssh with its key confirmed, serves sessions over the tailnet, and is stopped again”.

Kod `agent service` od rewizji prób w kontenerze zmienił się tylko o dwie funkcje dla `agent update` (`restart_pending`, `leave_restart_pending`), więc próby `protect`, linger i ponownego logowania nadal go opisują.

Nie sprawdzono: ponownego zalogowania na macOS. Na runnerze launchd wczytał plik z `~/Library/LaunchAgents` od razu po instalacji, a test pliku potwierdza `RunAtLoad`. Prawdziwe wylogowanie i logowanie sprawdzono na Linuksie. Przycisków w oknie na Linuksie nie uruchomiono, bo test okna używa zastępczego `launchctl`.
