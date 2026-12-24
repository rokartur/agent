# Procesy, gniazda i kolor akcentu systemu

Paczka ADE działała na Mac Studio (macOS ARM64), a w CI na macOS, Ubuntu 24.04 i Windows Server 2025. Wcześniej kod Windows zbudowano krzyżowo dla `x86_64-pc-windows-gnu` i uruchomiono w Wine 10.0, który nie obsługuje gniazd AF_UNIX.

## OPS-17

Wiersz: OPS-17
Data: 2026-12-24
Rewizja: 0e5d347d w CI na trzech systemach, 1bd2e805 w CI na Windows Server 2025 (testy okna). Na Studio `df31be98`, ADE 0.1.138, Agent CLI 0.1.159. Paczka `Agent.app` zbudowana jako debug z podpisem lokalnym. SHA-256 programu ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, programu CLI `757af4e429572fc863d896a3f190af51fdf610f66af71dd1d20894f1dae88b56`. Paczka porównawcza sprzed poprawek zamykania: `330191cd`, ADE `634d3a066dd4d286cf8914b812671768786f938f880176f1edc8ddf5e9e80e13`.
Test: `bunx playwright test os-layer.e2e.ts background.e2e.ts app.e2e.ts terminal-activity.e2e.ts teardown.e2e.ts` w paczce, `windows::tests`, `local_socket::tests` i `accent::tests` w `ade-core`, `local_socket::tests` w `cli`.
Wynik: wszystko przeszło na macOS, Linuksie i Windows, poza błędem dla folderu bez nazwy 8.3. Ten sprawdzono dotąd tylko na folderze, którego nie ma, a test na istniejącym czeka na CI (niżej).

| Test | macOS | Ubuntu | Windows |
|---|---|---|---|
| „OPS-17: quitting the app ends an agent and the process it started” | przeszedł | przeszedł | przeszedł |
| „OPS-17: killing the app ends an agent and the process it started” | pominięty, tylko dla Windows | pominięty, tylko dla Windows | przeszedł |
| „OPS-17: the sockets of a home with a long path still take a status” | przeszedł | przeszedł | przeszedł |
| „a quit during a running turn leaves it cut off: the next start resumes it, or says that the app closed (OPS-05, OPS-17)” | przeszedł | przeszedł | przeszedł |
| „CLI-13: status follows the working directory, including nested worktrees” | przeszedł | przeszedł | przeszedł |
| „the page takes the system's appearance with @rokartur/ui's fonts and the OS accent” | przeszedł | przeszedł z kolorem zapasowym | przeszedł |

Testy okna: macOS i Ubuntu w `tauri.yml` 51427270660, Windows w 51465713445. Trzy próby z `os-layer.e2e.ts` przeszły na Windows także po trzy razy w `win-check` 51414115048.

Testy Rust na `windows-latest`: `closing_the_job_handle_ends_the_child_and_the_process_it_started`, `a_stopped_agent_ends_with_the_processes_it_started`, `the_accent_is_the_color_of_the_registry`, `a_path_past_the_limit_is_reached_through_its_folders_short_name` i `clones_of_both_ends_carry_lines_each_way` przeszły w `ade.yml` 51427270668. Dwa ostatnie przeszły też dla kopii w `cli` w `cli.yml` 51427270678.

Zamknięcie uchwytu Job Object:

- W Wine `closing_the_job_handle_ends_the_child_and_the_process_it_started` przeszedł. Proces potomny uruchomił `ping`. Po zamknięciu uchwytu oba procesy znikły. Zadanie bez limitu `KILL_ON_JOB_CLOSE` zostawiło oba, jak ma to robić polecenie projektu.
- W paczce na macOS agent, który ignoruje koniec wejścia, i jego proces potomny działały dalej po zwykłym zamknięciu ADE. Próba w paczce sprzed poprawki to pokazała (15 s, oba żywe). ADE wysyła teraz przy zamykaniu SIGTERM do grup procesów agentów na macOS i Linuksie, czeka do 300 ms i wysyła SIGKILL. Na Windows robi to Job Object. W próbie agent i jego proces ignorują też SIGTERM. Wersja z samym SIGTERM (`330191cd`) zostawiała agenta przy życiu, obecna kończy oba procesy. Trzy powtórzenia przeszły.
- Pierwsza wersja tej poprawki psuła zamknięcie w trakcie tury: koniec agenta trafiał do dziennika sesji jako `error` i `turn_end` z powodem `error`. Próba `a quit during a running turn leaves it cut off…` z `background.e2e.ts` pokazała to w paczce `330191cd`. Teraz po rozpoczęciu zamykania ADE nie zapisuje już nic od agenta. Tura zostaje otwarta. Przy włączonym `resume_on_start` następny start ją wznawia. Przy wyłączonym nie wysyła niczego, a po następnej wiadomości przerwana tura ma opis `Interrupted: the app closed during this turn`. Trzy powtórzenia przeszły.
- Do tej następnej wiadomości nagłówek przerwanej tury pokazuje `Working for …`, choć nic nie działa. To sposób pokazywania otwartej tury z dziennika, niezależny od tej zmiany. Nie zmieniono go tutaj.

Gniazda:

- Na Windows ścieżka gniazda dłuższa niż 107 bajtów kończyła się błędem. W przebiegu `tauri.yml` 51186238166 z tego powodu nie działało gniazdo `agent app` w każdym domu testowym. Kod używa teraz krótkiej nazwy 8.3 folderu. W Wine długa ścieżka przeszła przez ten krok i zatrzymała się dopiero na braku AF_UNIX (błąd 10047).
- Folder bez nazwy 8.3 daje błąd z pełną ścieżką i limitem 107 bajtów. `a_path_past_the_limit_is_reached_through_its_folders_short_name` sprawdza ten błąd tylko dla usuniętego folderu. Nowy test `a_folder_without_a_short_name_gives_the_limit`, w `ade-core` i `cli`, zabiera nazwę 8.3 istniejącemu folderowi przez `fsutil file setshortname`. Taki folder wygląda jak na dysku bez nazw 8.3. Na Studio test przeszedł tylko `cargo xwin clippy` dla `x86_64-pc-windows-msvc`. Na Windows nie był jeszcze uruchomiony.
- W paczce na macOS `agent status` dotarł przez `ade.sock` w katalogu domowym z długą ścieżką i spacjami, a wiersz sesji pokazał tekst.
- W tym samym przebiegu na Windows, na commicie `d5e2b573` sprzed zmian, przeszedł `CLI-13` z `terminal-activity.e2e.ts`. To połączenie CLI z `ade.sock` przez AF_UNIX w paczce.

Kolor akcentu:

- W Wine wartość `0xffd47800` w rejestrze i kolor zwrócony przez kod są zgodne. Brak wartości daje brak koloru.
- Próba okna na Windows porównuje teraz kolor z rejestrem. Wcześniej przechodziła też przy pustej wartości. Na macOS okno ma kolor `#rrggbb` inny niż zapasowy kolor dla Linuksa.
- Na Linuksie kolor podaje portal ustawień. Pulpit w CI go nie ma, więc test okna widzi tam tylko kolor zapasowy. `the_accent_is_the_color_of_the_settings_portal` w `ade/core/src/accent.rs` uruchamia własną szynę D-Bus i własny portal. Dla kanałów `0 0.47 0.831` kod zwrócił `#0078d4`, a dla `-1 -1 -1`, czyli braku akcentu, nic. Test przeszedł 24 grudnia na Studio w kontenerze Debian 13 ARM64 (`rust:1-trixie`, dbus 1.16.6), w małym pakiecie z tym samym plikiem i ashpd 0.14.3. CI nie uruchamia testów `ade-core` na Linuksie.

Symulowane: agent testowy z `os-layer.e2e.ts`, wbudowany agent testowy ADE w `background.e2e.ts` i portal ustawień na Linuksie. ADE, CLI, gniazda i procesy były prawdziwe.

Nie sprawdzono:

- `a_folder_without_a_short_name_gives_the_limit` na Windows (`ade.yml` i `cli.yml`).
- Windows 10. Od wersji 1803 ma gniazda AF_UNIX, ale CI ma tylko Windows Server 2025.
