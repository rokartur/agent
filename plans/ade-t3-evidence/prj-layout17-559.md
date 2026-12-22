# Zgody na układ worktree i uruchamianie poleceń projektu

Wiersze: PRJ-16

PRJ-17 pozostaje otwarte do sprawdzenia pozostałych sposobów uruchamiania.

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, TaskFolders.ts. Studio na macOS, Layout559.app z SHA-256 ade-tauri `d152795b253e77e3bfa37ef053c0fa389a0cd7feddcfb134cf17e17c69856814`.

Test: Playwright ade/web/e2e/worktrees.e2e.ts 3/3, /tmp/ade-622-47a0/diff17/pj30.log. Rust projectTests559-core.log 321 zaliczonych, 6 pominiętych, 129 poza filtrem.

Wynik: potwierdzono polecenia projektu w aplikacji na Studio i w rdzeniu.

1. Zgody na create i remove zależą od ścieżki projektu, operacji i dokładnego tekstu. Zmiana końcowej spacji zablokowała wykonanie, a cofnięcie zgody na tworzenie pozostawiło osobną zgodę na usuwanie. Testy objęły także zwykły setup ADE. W rdzeniu sprawdzono odmowę przy worktreeLayoutCommands ustawionym na false.
2. Bez zatwierdzenia nie ruszył ani sam job, ani start_in_worktree. Lista sesji nie zmieniła się. Polecenie dostało katalog projektu i zmienne T3_PROJECT_ROOT, T3_WORKTREE_ROOT, T3_WORKTREE_PROJECT_PATH, T3_WORKTREE_REPOSITORIES, T3_WORKTREE_BASE i T3_WORKTREE_BRANCH. Usunięcie zatrzymało się przed uruchomieniem niezatwierdzonego polecenia remove.
3. Rust sprawdził założenie dwóch worktree jedną komendą, walidację gałęzi i bazy, wycofanie nowego checkoutu po kodzie 9 oraz odmowę przy klonie. Obcy klon pozostał na dysku do ręcznej oceny. Limit 600 sekund i anulowanie grupy procesów sprawdzono w kodzie. Nie czekano dziesięciu minut w teście. Brak osobnego testu wywołania przez telefon, harmonogram lub agenta oraz testu Windows.
