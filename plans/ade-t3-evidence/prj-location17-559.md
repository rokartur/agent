# Zmiana katalogu i wybór bazy worktree

Wiersze: PRJ-07

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, WorktreesSettings.tsx i worktreesDirectory.ts oraz ade/core/src/workspace/plan.rs. Studio na macOS, VoiceKit559.app z SHA-256 ade-tauri `279d40a21056aeca67db931cfb89d920dbffdffd5db6224099c51368f00f70ae`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj23.log`. Testy Rust w deviceTests559-core.log oraz deviceTests559.log przed dodaniem ustawienia defaultThreadEnvMode w wygenerowanym formularzu.

Wynik: 5/5 scenariuszy w oknie wraz z PRJ-09. Rust 306 zaliczonych, 5 pominiętych w ade-core, 873/873 w Tauri.

1. Repozytorium z lokalnym serwerem Git na dysku startowało w trybie local od main. Zmiana defaultThreadEnvMode w t3.json na worktree i włączenie newWorktreesStartFromOrigin dla projektu dały checkout z origin/other wskazanego przez upstream, mimo że main zawierał nowszy lokalny commit. Test w Rust sprawdził też powrót do origin/main i do samej main przy braku zdalnej gałęzi.
2. Ustawienia odrzuciły ścieżkę względną i zmianę lokalizacji przez nadpisanie projektu. Zmiana na urządzeniu objęła tylko następny plan. W previousWorktreesDirectories pozostała poprzednia lokalizacja z odstępem w nazwie.
3. Po restarcie i podłączeniu sesji z poprzedniego katalogu podgląd sprzątania pozwolił wybrać ją, dopóki była czysta. Po edycji README.md review_snapshot wskazał zmieniony plik, sprzątanie odmówiło potwierdzenia, a plik zachował nową treść. Test Rust sprawdził też inwentaryzację i przejęcie niedokończonych checkoutów z wcześniejszej i domyślnej lokalizacji.
