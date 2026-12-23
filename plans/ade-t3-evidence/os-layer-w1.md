# Procesy, gniazda i kolor akcentu systemu

Paczka ADE działała na Mac Studio (macOS ARM64). Kod Windows zbudowano krzyżowo dla `x86_64-pc-windows-gnu` i uruchomiono w Wine 10.0. Wine nie obsługuje gniazd AF_UNIX i nie jest systemem Windows, dlatego wynik potwierdzą `ade.yml`, `cli.yml` i `tauri.yml`.

## OPS-17

Wiersz: OPS-17
Data: 2026-12-23
Rewizja: `df31be98`, ADE 0.1.138, Agent CLI 0.1.159. Paczka `Agent.app` zbudowana jako debug z podpisem lokalnym. SHA-256 programu ADE `d4032f0c2466ae8bde3230af3d0022daa1ddb514a910c070510f3172416dc1b7`, programu CLI `757af4e429572fc863d896a3f190af51fdf610f66af71dd1d20894f1dae88b56`. Paczka porównawcza sprzed poprawek zamykania: `330191cd`, ADE `634d3a066dd4d286cf8914b812671768786f938f880176f1edc8ddf5e9e80e13`.
Test: `bunx playwright test os-layer.e2e.ts background.e2e.ts app.e2e.ts terminal-activity.e2e.ts teardown.e2e.ts` w paczce, `windows::tests`, `local_socket::tests` i `accent::tests` w `ade-core`, `local_socket::tests` w `cli`.
Wynik: macOS przeszedł. Próba z zabitym oknem jest tylko dla Windows i została tam pominięta. Na Windows trzy próby z `os-layer.e2e.ts` przeszły po trzy razy na runnerze GitHub (przebieg `win-check` 51414115048), z zabitym oknem i z gniazdem w długiej ścieżce. Reszta czeka tam na CI.

Zamknięcie uchwytu Job Object:

- W Wine `closing_the_job_handle_ends_the_child_and_the_process_it_started` przeszedł. Proces potomny uruchomił `ping`. Po zamknięciu uchwytu oba procesy znikły. Zadanie bez limitu `KILL_ON_JOB_CLOSE` zostawiło oba, jak ma to robić polecenie projektu.
- W paczce na macOS agent, który ignoruje koniec wejścia, i jego proces potomny działały dalej po zwykłym zamknięciu ADE. Próba w paczce sprzed poprawki to pokazała (15 s, oba żywe). ADE wysyła teraz przy zamykaniu SIGTERM do grup procesów agentów na macOS i Linuksie, czeka do 300 ms i wysyła SIGKILL. Na Windows robi to Job Object. W próbie agent i jego proces ignorują też SIGTERM. Wersja z samym SIGTERM (`330191cd`) zostawiała agenta przy życiu, obecna kończy oba procesy. Trzy powtórzenia przeszły.
- Pierwsza wersja tej poprawki psuła zamknięcie w trakcie tury: koniec agenta trafiał do dziennika sesji jako `error` i `turn_end` z powodem `error`. Próba `a quit during a running turn leaves it cut off…` z `background.e2e.ts` pokazała to w paczce `330191cd`. Teraz po rozpoczęciu zamykania ADE nie zapisuje już nic od agenta. Tura zostaje otwarta. Przy włączonym `resume_on_start` następny start ją wznawia. Przy wyłączonym nie wysyła niczego, a po następnej wiadomości przerwana tura ma opis `Interrupted: the app closed during this turn`. Trzy powtórzenia przeszły.
- Do tej następnej wiadomości nagłówek przerwanej tury pokazuje `Working for …`, choć nic nie działa. To sposób pokazywania otwartej tury z dziennika, niezależny od tej zmiany. Nie zmieniono go tutaj.

Gniazda:

- Na Windows ścieżka gniazda dłuższa niż 107 bajtów kończyła się błędem. W przebiegu `tauri.yml` 51186238166 z tego powodu nie działało gniazdo `agent app` w każdym domu testowym. Kod używa teraz krótkiej nazwy 8.3 folderu. W Wine długa ścieżka przeszła przez ten krok i zatrzymała się dopiero na braku AF_UNIX (błąd 10047).
- Dysk bez nazw 8.3 nadal daje błąd z pełną ścieżką i limitem.
- W paczce na macOS `agent status` dotarł przez `ade.sock` w katalogu domowym z długą ścieżką i spacjami, a wiersz sesji pokazał tekst.
- W tym samym przebiegu na Windows, na commicie `d5e2b573` sprzed zmian, przeszedł `CLI-13` z `terminal-activity.e2e.ts`. To połączenie CLI z `ade.sock` przez AF_UNIX w paczce.

Kolor akcentu:

- W Wine wartość `0xffd47800` w rejestrze i kolor zwrócony przez kod są zgodne. Brak wartości daje brak koloru.
- Próba okna na Windows porównuje teraz kolor z rejestrem. Wcześniej przechodziła też przy pustej wartości. Na macOS okno ma kolor `#rrggbb` inny niż zapasowy kolor dla Linuksa.

Symulowane: agent testowy z `os-layer.e2e.ts` i wbudowany agent testowy ADE w `background.e2e.ts`. ADE, CLI, gniazda i procesy były prawdziwe.

Test na `windows-latest`: `windows::tests`, `local_socket::tests` i `accent::tests` w `ade.yml`, `local_socket::tests` w `cli.yml`, `os-layer.e2e.ts`, `OPS-05, OPS-17` z `background.e2e.ts`, `CLI-13` i próba akcentu z `app.e2e.ts` w `tauri.yml`.
