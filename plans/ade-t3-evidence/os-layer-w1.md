# Procesy, gniazda i kolor akcentu systemu

Paczka ADE działała na Mac Studio (macOS ARM64). Kod Windows zbudowano krzyżowo dla `x86_64-pc-windows-gnu` i uruchomiono w Wine 10.0. Wine nie obsługuje gniazd AF_UNIX i nie jest systemem Windows, dlatego wynik potwierdzą `ade.yml`, `cli.yml` i `tauri.yml`.

## OPS-17

Wiersz: OPS-17
Data: 2026-12-23
Rewizja: `330191cd`, ADE 0.1.138, Agent CLI 0.1.159. Paczka `Agent.app` zbudowana jako debug z podpisem lokalnym. SHA-256 programu ADE `634d3a066dd4d286cf8914b812671768786f938f880176f1edc8ddf5e9e80e13`, programu CLI `c9a02d4cc886f82c2ecd202bb9ef97abe848949dd9a01ad689abfd4fbe6f33ed`.
Test: `bunx playwright test os-layer.e2e.ts app.e2e.ts terminal-activity.e2e.ts` w paczce, `windows::tests`, `local_socket::tests` i `accent::tests` w `ade-core`, `local_socket::tests` w `cli`.
Wynik: macOS przeszedł. Próba z zabitym oknem jest tylko dla Windows i została pominięta. Windows czeka na CI.

Zamknięcie uchwytu Job Object:

- W Wine `closing_the_job_handle_ends_the_child_and_the_process_it_started` przeszedł. Proces potomny uruchomił `ping`. Po zamknięciu uchwytu oba procesy znikły. Zadanie bez limitu `KILL_ON_JOB_CLOSE` zostawiło oba, jak ma to robić polecenie projektu.
- W paczce na macOS agent, który ignoruje koniec wejścia, i jego proces potomny działały dalej po zwykłym zamknięciu ADE. Próba w paczce sprzed poprawki to pokazała (15 s, oba żywe). ADE wysyła teraz przy zamykaniu SIGTERM do grup procesów agentów na macOS i Linuksie. Ta sama próba przechodzi. Na Windows robi to Job Object.

Gniazda:

- Na Windows ścieżka gniazda dłuższa niż 107 bajtów kończyła się błędem. W przebiegu `tauri.yml` 51186238166 z tego powodu nie działało gniazdo `agent app` w każdym domu testowym. Kod używa teraz krótkiej nazwy 8.3 folderu. W Wine długa ścieżka przeszła przez ten krok i zatrzymała się dopiero na braku AF_UNIX (błąd 10047).
- Dysk bez nazw 8.3 nadal daje błąd z pełną ścieżką i limitem.
- W paczce na macOS `agent status` dotarł przez `ade.sock` w katalogu domowym z długą ścieżką i spacjami, a wiersz sesji pokazał tekst.
- W tym samym przebiegu na Windows, na commicie `d5e2b573` sprzed zmian, przeszedł `CLI-13` z `terminal-activity.e2e.ts`. To połączenie CLI z `ade.sock` przez AF_UNIX w paczce.

Kolor akcentu:

- W Wine wartość `0xffd47800` w rejestrze i kolor zwrócony przez kod są zgodne. Brak wartości daje brak koloru.
- Próba okna na Windows porównuje teraz kolor z rejestrem. Wcześniej przechodziła też przy pustej wartości. Na macOS okno ma kolor `#rrggbb` inny niż zapasowy kolor dla Linuksa.

Symulowane: agent testowy z `os-layer.e2e.ts`. ADE, CLI, gniazda i procesy były prawdziwe.

Test na `windows-latest`: `windows::tests`, `local_socket::tests` i `accent::tests` w `ade.yml`, `local_socket::tests` w `cli.yml`, `os-layer.e2e.ts`, `CLI-13` i próba akcentu z `app.e2e.ts` w `tauri.yml`.
