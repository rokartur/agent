# Sprzątanie worktree po sprawdzeniu kandydatów

Wiersze: PRJ-19

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, StorageSettings.tsx i WorktreesSettings.tsx. Studio macOS, Open559.app SHA-256 ade-tauri `ff9802ec12c8ac152faa0fd1dc4d8c74967e1ceb42347ab094f24dcfc5d7cfcb`.

Test: Playwright ade/web/e2e/worktrees.e2e.ts 3/3 w /tmp/ade-622-47a0/diff17/pj31.log. Rust openTests559.log 933/933 w filtrze, w tym cleanup_is_inherited_disabled_or_custom_and_rejects_bad_days. openTests559-core.log 321 zaliczonych, 6 pominiętych, 129 poza filtrem.

Wynik: W oknie aplikacji potwierdzono wybór zakresu, zapisanie wyłączenia i zniknięcie opcji usuwania. Przez IPC sprawdzono dziedziczenie, pierwszeństwo ustawień projektu, odrzucenie zerowego progu nieaktywności, bezczynność, settle, brak zmian, zamknięty i scalony PR oraz usunięcie ostatniego wątku. Stan PR pochodził z lokalnej atrapy gh. Aktywne i współdzielone katalogi pozostały poza listą kandydatów. Samo ustawienie reguły i przegląd wyników nie usunęły katalogów.

Usuwanie wymaga ręcznego wybrania kandydatów i potwierdzenia. Przed usunięciem aplikacja ponawia kontrolę i chroni także pliki ignorowane. Scenariusz PRJ-20 w tym samym przebiegu sprawdził ponowną kontrolę i ochronę obcych plików.
