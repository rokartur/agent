# Odzyskanie katalogu sesji i częściowe pobieranie plików

Wiersze: PRJ-11, PRJ-21

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2 (GitVcsDriverCore). Studio na macOS, CrewApp559.app z SHA-256 ade-tauri `3af22652d2a53b3e543f85030b3c94340123837d3517f23046fe3fc82fc50f44` dla PRJ-21. Dla PRJ-11 oddzielny przebieg ade-core z obsługą worktreeSparsePatternsPath.

Test: W katalogu `/tmp/ade-622-47a0/` na Studio, logi `speechcheck559-core.log`, `crewcheck559.log`, `diff17/pj7.log`, `diff17/pj9.log`. Testy Playwright w `ade/web/e2e/workspaces.e2e.ts` i `worktrees.e2e.ts`. Wybór ścieżki przez kontrolowany wynik selektora CDP. Git i proces agenta testowego działały w jednorazowych folderach.

Wynik: PRJ-11 testy w zestawie 228/228 wykonanych, 4 pominięte. PRJ-21 test Rust w zestawie 507/507 i testy okna 2/2 w 5,7 s oraz 1/1 w 3 s.

1. PRJ-11. Na dysku zbadano plik włączony i wykluczony wzorcem Git bez trybu cone. Po zmianie lokalnej kopii wzorców checkout zachował te z docelowego commitu. Przy nazwie spoza repozytorium lub brakującym pliku nie utworzył gałęzi ani katalogu. Osobne przypadki objęły dotychczasowe ustawienia ADE w trybie cone, wartości recursive, top-level i none oraz ostrzeżenie po błędzie submodułu z zachowaniem drzewa. Testy wykonano na wersji Git dostępnej na Studio.
2. PRJ-21. Po zniknięciu katalogu Check again pokazało utrzymujący się brak, następnie umożliwiło powrót do odtworzonego folderu. Choose folder podmieniło ścieżkę w tym samym rekordzie. W obydwu przypadkach zachowany szkic wysłano w tej samej sesji i otrzymano odpowiedź. Rust odmówił podmiany przy względnej ścieżce, zmianie zapisanej ścieżki i ponownym pojawieniu się pierwotnego folderu. Dodatkowy test zanotował PID agenta działającego w podkatalogu checkoutu i potwierdził zniknięcie procesu po usunięciu worktree.
