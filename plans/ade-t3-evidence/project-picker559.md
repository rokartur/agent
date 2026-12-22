# Archiwum projektów i wybór ikony

Wiersze: BAR-08, BAR-10

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Podpisana Glyph559.app na Studio, SHA-256 pliku wykonywalnego 7517d4c3b2f1cd0e40e1ac90bab609a6d287e7ca0663d820d53d82e85adf6570.

Test: `bun run e2e e2e/projects.e2e.ts -g 'BAR-08|BAR-10'` w odizolowanych katalogach, `bun run typecheck`, oxlint i Vitest. W core test `project_archive_persists_without_rewriting_threads_or_overrides`.

Wynik: 2/2 E2E w 12,8 s, 2747/2747 Vitest, TypeScript i lint bez błędów. Archiwizacja ukryła projekt w selektorach. Po restarcie można go przywrócić. W obu stanach plik projektu pozostał na dysku, aktywna sesja zachowała stan, a archiwalna pozostała w archiwum. Tak jak w ProjectSettingsPanel i ProjectCommands T3 decyzja o archiwizacji dotyczy projektu. Ponowne dodanie katalogu przywraca nazwę i ustawienia.

Test ikony objął monogram CD, wybór symbolu bota z katalogu Iconly, emoji z łącznikiem, odmowę przy dwóch literach, zachowanie ostatniej ikony przy błędnym obrazie, miniaturę PNG po przeładowaniu i powrót do monogramu. Testy ProjectMark obejmują pojedynczy znak CJK. Ustawienia przechowują identyfikator ikony lub emoji, a w przypadku własnego pliku miniaturę PNG 64 × 64. Pliki użytkownika mają limit 2 MB. Nie kopiujemy zasobów Iconly do repozytorium.
