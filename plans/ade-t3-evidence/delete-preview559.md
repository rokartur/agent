# Usuwanie sesji i zarządzanego drzewa roboczego

Wiersze: BAR-43

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio macOS ARM64. Odniesienie ADE delete_on_a_session_in_an_ade_worktree_discards_the_worktree_then_deletes_the_session. SHA-256 ade-tauri CodexHome559.app `d16cf71c9e7882274891d3636890196b8e9ef3c87ae84f562b7fb115a2709817`. Usage559.app SHA-256 ade-tauri `dd93baa96d426c4125ec0484ea34c07e5d1a6b3ccbfc6fbe60314516a71c7924`.

Test: Playwright ade/web/e2e/worktrees.e2e.ts -g BAR-43, 1/1 w 5,6 s na CodexHome559, /tmp/ade-622-47a0/diff17/pj69.log. Końcowy przebieg na Usage559.app obejmował ade/web/e2e/review-actions.e2e.ts, worktrees.e2e.ts, sidebar-rows.e2e.ts, sidebar-t3.e2e.ts i workspaces.e2e.ts z filtrem BAR-42, BAR-43, BAR-20/22, BAR-54, DIFF-15/16 i PRJ-19. Wynik 12/12 w 53,7 s, w tym 4/4 BAR-43 (diff17/pj70.log, pj70.sha). Vitest src/sidebar-*.test.* 127/127 (diff17/bar43Vitest.log), TypeScript bez błędów (diff17/tcBar43final.log).

Wynik: W izolowanym repozytorium utworzono drzewo przez worktree_job_start i drugie poza ADE przez git worktree add. Wybrano dwie sesje. Podgląd wskazał tylko zarządzane drzewo. Po potwierdzeniu zniknęło ono wraz z gałęzią. Git rozpoznał gałąź drugiego checkoutu i potwierdzono zawartość pliku w nim.

Menu Delete pokazało nazwę gałęzi, ścieżkę i listę utraconych zmian, także pliki ignorowane. Anulowanie oraz brak potwierdzenia nie usunęły sesji ani drzewa ze zmianami. Trzy nieaktualne podglądy zostały odrzucone po nadpisaniu pliku nieśledzonego, nadpisaniu pliku ignorowanego i utworzeniu kolejnego pliku. Ponowne zatwierdzenie bieżącej listy usunęło drzewo, gałąź i wątek. Podczas usuwania jednego z dwóch wątków w tym samym katalogu drugi wątek zachował swoje pliki. Odmowa automatycznego usunięcia szkicu po upływie czasu na cofnięcie przywróciła jego widoczność.

Zakres: Podgląd dotyczy lokalnych drzew zarządzanych przez ADE, bez innych właścicieli. Porównanie sprawdza m.in. HEAD, indeks Git, stan i metadane plików (rozmiar i czas modyfikacji). Nie oblicza sum treści prywatnych plików. Zmiany zewnętrzne po ostatecznej kontroli Git nie są objęte transakcją. Wybór kilku drzew nie gwarantuje wycofania już zakończonych operacji Git, jeśli następna zakończy się błędem.
