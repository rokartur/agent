# Usługa nasłuchu: root, linger, menedżer użytkownika i oczekujący restart

Uzupełnia [CLI-06](service-w1.md#cli-06), gdzie są kroki instalacji, `install --on`, `protect` i restart komputera. Task Scheduler jest wyłączony decyzją właściciela z 2026-12-22, a odmowę na Windows opisuje tamta sekcja.

## OPS-01

Wiersz: OPS-01
Data: 2026-12-23
Rewizja: CLI 0.1.160, commit `7cd15edb` na bazie `32d7a042`. Linux ARM64 (kompilacja debug) SHA-256 `97bcaa79b9657ac817b347b8ab0ed942a071508df535e26b3dde2b0a373a42ba`.
Test: `the_real_service_manager_keeps_the_listener_running` w `cli/tests/service.rs` (`AGENT_TEST_REAL_SERVICE=1 … --ignored`), pozostałe testy `cli/tests/service.rs`, testy `service::` programu.
Wynik: Linux przeszedł w całości pod prawdziwym systemd. Prawdziwy launchd przeszedł na jednorazowym komputerze GitHub. Na Studio niczego w launchd nie zmieniano, bo działa tam własna usługa właściciela o tej samej etykiecie.

Linux: jednorazowy kontener Ubuntu 24.04 z systemd 255 jako procesem 1, logind, polkit i sshd. Polecenia szły przez osobne logowania `ssh localhost` zwykłego użytkownika (uid 1000), a stany ustawiał root.

| Stan | Jak powstał | Co podał `agent service status` |
|---|---|---|
| zdrowa usługa | `agent service install` przy wyłączonym linger | `Running, pid 163.`, żadnego problemu. Instalacja sama włączyła linger |
| `linger-disabled` | `loginctl disable-linger` | Tylko `linger-disabled`, z poleceniem `sudo loginctl enable-linger "$(id -un)"` |
| `linger-unavailable` | `systemd-logind` zatrzymany i zamaskowany, linger włączony | Tylko `linger-unavailable`, nasłuch dalej `Running`. Po uruchomieniu logind bez problemów |
| `user-manager-unavailable` | linger włączony, `user@1000` zatrzymany | Tylko `user-manager-unavailable`, plik usługi zostaje |
| bez logowania i bez linger | wszystkie sesje zakończone, `user@1000` zatrzymany | `user-manager-unavailable` i `linger-disabled` |
| `service-stopped`, `service-disabled` | `systemctl --user stop`, potem `disable` | Najpierw samo `service-stopped`, potem oba |
| `restart-pending` | plik `~/.agents/service-restart-pending`, który zostawia aktualizacja z nieudanym restartem | Tylko `restart-pending`. `agent service restart` zmienił PID z 432 na 455 i usunął znacznik |
| root | `sudo` z katalogiem domowym użytkownika | `install`, `restart` i `uninstall` kończą się kodem 1 i tekstem „never as root”, usługa bez zmian. `status` działa i podaje `[root]` |

Po restarcie kontenera nasłuch odpowiadał, zanim ktokolwiek się zalogował. Po `uninstall` połączenie zostało odrzucone.

Test w Rust przeszedł w tym samym kontenerze (1/1, 7,9 s), a pozostałe testy pliku 5/5. Sprawdza instalację, `service.env` z zablokowanymi `PATH`, `HOME` i `AGENT_SERVICE_UNIT`, powrót nasłuchu po `kill -9`, `restart` i `uninstall`. W tej serii doszły do niego odmowa dla roota, brak problemów w `status` oraz `restart-pending`.

macOS: przebieg [51330781851](https://github.com/rokartur/agent/actions/runs/51330781851) na bazie `32d7a042`, zadanie `test (macos-latest)`. Test z poprzedniego akapitu, jeszcze bez trzech dodanych sprawdzeń, przeszedł z prawdziwym `launchctl` w sesji użytkownika. Ten sam przebieg przeszedł na `ubuntu-latest`. Dodane sprawdzenia na macOS wykona następny przebieg `cli.yml`. Wyłączoną usługę i oczekujący restart w launchd pokazuje dotąd test z atrapą (`launchd_status_reports_a_disabled_service_and_a_pending_restart`).

### Co było symulowane

- `tailscale` to skrypt podający adres `127.0.0.1`.
- Znacznik oczekującego restartu utworzyło polecenie `touch`, a nie prawdziwa aktualizacja. Ścieżkę od aktualizacji sprawdza `a_failed_restart_after_an_update_stays_pending_until_one_succeeds`.
