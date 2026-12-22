# Układ klonów i zamknięcie sesji w trakcie przygotowania checkoutu

Wiersze: PRJ-03, PRJ-10

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, LinkedApp559.app z SHA-256 ade-tauri `fffc82874d9d9c2602c59d9822383388874da6ae7f3cdd1d757582da30fcfca7`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj11.log` (add-project, sidebar, workspaces i worktrees). Przebieg przed poprawką `diff17/pj6old.log`. Model ścieżek w `diff17/unitpj8.log`, Rust w `projectcheck559.log` i `speechcheck559-core.log`. Dodatkowe próby wysyłki i wyboru hosta opisano w prj17.md i offers17.md.

Wynik: 11/11 E2E w 1,4 min, 29/29 w modelu ścieżek. Wszystkie repozytoria i procesy testowe działały pod tymczasowym HOME. Nie używano usług zewnętrznych.

1. PRJ-03. Z ustawieniami addProjectBaseDirectory równym src oraz ghqCloneLayout włączonym paleta otwierała ~/src/, a adres URL prowadził do ~/src/github.com/octo/demo. Sprawdzono rzeczywisty plik README i rejestr projektu. Rutyny Rust w project_sources::clone::tests sprawdziły odmowę SSH, ponowienie przez HTTPS oraz drogę odwrotną po nieudanym uwierzytelnieniu GitHub. Próby okna objęły katalog zajęty plikami, anulowanie, błąd, ponowienie, restart. Wcześniejszy pj1.log obejmuje też prompt oczekujący na zakończenie klonowania.
2. PRJ-10. Do chwili poprawki po zamknięciu sesji czekającej na przygotowanie katalogu startował niepotrzebny drugi proces. Po zmianie zapisano tylko start oryginalnego procesu. Agent zamkniętej sesji pozostał wyłączony mimo późniejszego sukcesu skryptu. Powtórzenie identyfikatora zostało odrzucone, Git nadal widział dwa checkouty, główny i jeden dodatkowy. Test ze spowolnionym przygotowaniem pokazał aktywną kartę postępu, a anulowanie działającego zadania przerwało skrypt i usunęło tworzone zasoby. Test Rust a_job_streams_steps_then_ready_then_the_output_and_logs_the_command_and_the_exit_code zweryfikował kolejność, treść obu strumieni oraz tryb 0600.
