# Ostrzeżenie o obciążeniu przez agenta

Wiersze: BAR-69

Data: 2026-12-22

Rewizja: Studio, podpisany Usage559.app, SHA-256 ade-tauri dd93baa96d426c4125ec0484ea34c07e5d1a6b3ccbfc6fbe60314516a71c7924, oraz późniejszy test sortowania i filtrowania.

Test: Testy Rust linux_agents_own_only_their_own_children_and_tiny_cpu_use_is_not_ranked i ranking_is_stable_at_the_cutoff_and_drops_absent_processes w loginTests559.log (1190/1190 z uruchomionych). Test host_pressure_omits_inactive_private_hidden_or_nonlocal_sessions nie wchodził w filtr tej serii. Uruchomiono go bezpośrednio na tym samym pliku wykonywalnym, wynik 1/1 w bar559/temp/hidden.log. Testy Vitest sidebar-row, Playwright Chromium host-pressure.pw.ts, Playwright CEF thread-process.e2e.ts „BAR-69” i „CHAT-21”, bar559/temp/pressure2.log, 3/3. Na Studio pobrano z odizolowanego kontenera Ubuntu 22.04 rzeczywiste wartości PID, PPid i VmRSS dla dwóch procesów z jednym potomkiem każdy. Funkcja rank wyodrębniona ze źródeł aplikacji na Studio zsumowała dokładnie pamięć każdego drzewa i prawidłowo ustaliła ich kolejność (bar559/temp/pressure-linux/rank.log).

Wynik: Dobór wyklucza sesje ukryte, prywatne, poboczne, archiwalne i zdalne. Przy równych wynikach wyświetla najwyżej trzy sesje w stałej kolejności. Widok wskazuje tylko sesję z rankingu i przekazuje do zatrzymania identyfikator widocznej tury. Test okna uruchomił dwa niezależne procesy ACP. Próba zatrzymania pierwszego z identyfikatorem tury drugiego zakończyła się odmową. Podanie poprawnej wartości zakończyło pierwszy proces. Drugi wciąż działał z tym samym PID i tą samą turą. Test CHAT-21 potwierdził anulowanie okna potwierdzenia, wymuszone zakończenie, wstrzymanie kolejki i zachowanie odpowiedzi.

Zakres: Na macOS komponent ostrzeżenia sprawdzono na kontrolowanej próbce, a okno i oba procesy ACP działały natywnie. Pełną ścieżkę w oknie na Linuksie opisuje sekcja niżej.

## Okno na Linuksie

Ubuntu ARM64 na Studio, Xvfb z Openboxem, SHA-256 pliku wykonywalnego `9254c83e301a29c06b2a52fc03e010fa2d7cfcb2f4e7a390c680931bfb143ff5`. Test „BAR-69: the pressure notice names the heaviest agents and stops only the chosen one” z [thread-process.e2e.ts](../../ade/web/e2e/thread-process.e2e.ts) przeszedł 4/4 (`/tmp/ade-622-47a0/primary559/psiE1.log` i `psiE2.log`).

- Dwa rzeczywiste procesy ACP miały otwarte tury, jeden trzymał dodatkowe 256 MiB pamięci. Ostrzeżenie „Low on memory” wskazało najpierw cięższego agenta (302 MiB), potem lżejszego (46 MiB), a przy obu sesjach pojawiła się ikona.
- „Force stop” w ostrzeżeniu otworzył potwierdzenie z tytułem sesji. Przed potwierdzeniem proces działał, po nim zniknął. Drugi agent zachował PID i otwartą turę.
- Po spadku obciążenia zniknęły ostrzeżenie i ikony.

Poziom PSI był kontrolowany. Test zapisywał plik `memory.pressure` w podstawionym katalogu cgroup kontenera, żeby nie wywoływać braku pamięci na Studio. Procesy, ich pamięć i zatrzymanie są rzeczywiste. Test uruchamia się tylko z `ADE_TEST_PSI=1` w kontenerze z `--cgroupns host` i zapisywalnym `/sys/fs/cgroup`, w innych środowiskach jest pomijany.
