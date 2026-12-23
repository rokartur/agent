# Usługa nasłuchu pod prawdziwym systemd

Próby wykonano w jednorazowym kontenerze Ubuntu 24.04 ARM64 na Studio, z systemd 255 jako procesem 1, z polkit, sshd i zwykłym użytkownikiem. Każde polecenie szło przez osobne logowanie `ssh localhost`. Usługi na koncie właściciela Studio nie instalowano. Symulowany był tylko `tailscale`: skrypt w PATH podawał adres `127.0.0.1`.

## CLI-06

Wiersz: CLI-06
Data: 2026-12-23
Rewizja: `d4a21a6d`, Agent CLI 0.1.159. SHA-256: Linux `8e43cfa576b9485823cba26a702a7b72a3d139b9fe5b9a958efdc2762ac52cbe`, macOS `c9a02d4cc886f82c2ecd202bb9ef97abe848949dd9a01ad689abfd4fbe6f33ed`, Windows GNU `c8461420721de226fbe939e0dc85164effe22d0d84c8407f4297e09c3de72a6e`.
Test: `the_real_service_manager_keeps_the_listener_running` (`AGENT_TEST_REAL_SERVICE=1 cargo test --locked --test service -- --ignored`), pozostałe testy `cli/tests/service.rs`, `cli/tests/service_windows.rs`, testy `service::` w programie.
Wynik: Linux przeszedł w całości. Prawdziwego launchd nie uruchomiono, bo Studio to konto właściciela. Na Windows odmowa przeszła w Wine 10.0. Obie części potwierdzi `cli.yml`.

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

Windows w Wine: wszystkie akcje kończą się kodem 1 i tekstem z `agent serve --tailnet`. `serve_tailnet` zostaje wyłączone. `install --on studio` wywołuje `ssh -o BatchMode=yes studio …`, w próbie testowy `ssh`.

Do potwierdzenia w `cli.yml`: `the_real_service_manager_keeps_the_listener_running` na `macos-latest` (launchd) i `ubuntu-latest`, `every_action_is_refused_with_the_command_to_run_instead` oraz `a_mac_or_linux_host_is_still_set_up_over_ssh` na `windows-latest`.
