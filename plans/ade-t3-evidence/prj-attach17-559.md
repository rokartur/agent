# Foldery projektu i import przestrzeni VS Code

Wiersze: PRJ-05

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, WorkspaceFolders.ts i ProjectRepositoriesSettings.tsx. Studio na macOS, GrokWindow559.app z SHA-256 ade-tauri `dd87e8e0f245ff3c353f4ec855e6be211ba77d58a63736d60e11d4be177ac941`.

Test: Playwright, ade/web/e2e/projects.e2e.ts, log `/tmp/ade-622-47a0/diff17/pj24.log`. Rust grokTestsB559.log i grokTestsB559-core.log, przed rozszerzeniem ochrony linków.

Wynik: 1/1 w oknie. Rust 926/926 Tauri i 308 zaliczonych, 5 pominiętych w ade-core.

1. Wśród repozytoriów do wyboru znalazło się apps/ui na drugim poziomie. Nie pojawiły się zagnieżdżone na trzecim, ignorowane w t3.json ani powiązany checkout innego repozytorium.
2. Podgląd lokalnego .code-workspace z komentarzem, końcowym przecinkiem, duplikatem, brakującym folderem i obcym checkoutem pokazał dwa obsługiwane foldery. Przed wyborem nie zapisał żadnego rekordu. Test Rust sprawdził też odmowę listy dłuższej niż 128.
3. Dwa nowe obszary dostały osobne checkouty zewnętrznego repozytorium. Edycja pliku w katalogu projektu i w dodatkowym zwykłym katalogu stała się widoczna w drugim obszarze oraz w oryginalnych plikach. Odpięcie usunęło repozytorium z następnego wyboru. Po usunięciu obu obszarów znikły powiązania w Git, przetrwały obcy checkout i zmienione pliki.
