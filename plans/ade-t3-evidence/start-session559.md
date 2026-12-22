# Uruchamianie sesji przez agenta

Wiersze: TOOL-14
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, Agent 0.1.142, ADE 0.1.138, Studio macOS ARM64.
Test: W cli wykonano `cargo test --locked --bin agent -- --test-threads=4`, `cargo test --locked --test acp -- --test-threads=3`, `cargo clippy --locked --all-targets -- -D warnings` oraz `cargo fmt --check`. W ade/web uruchomiono `bun run e2e e2e/serve-tasks.e2e.ts -g StartSession`.
Wynik: 1036 testów jednostkowych przeszło, 4 pominięto. Przeszło 129 testów integracyjnych i 4 scenariusze w oknie. Clippy i kontrola formatowania zakończyły się bez błędów. Logi na Studio w /tmp/ade-622-47a0/peerLint559 i /tmp/ade-622-47a0/chat559/startC559/log.

- Rzeczywisty proces potomny wystartował po zatwierdzeniu. Pracował na gałęzi `worktree-orchard` w oddzielnym katalogu przy tym samym początkowym HEAD. Rodzic pozostał na main. Osobne próby sprawdziły powrót do rodzica, przypisanie do grupy i zatrzymanie po potwierdzeniu.
- `a_session_starts_at_most_max_sessions_and_finds_only_its_own` sprawdza limit rodzica i osiem zajętych miejsc z różnych sesji. Limit dotyczy procesów zarządzanych w jednym profilu na hoście. Ręczne sesje nie zajmują miejsc. Blokada pliku obejmuje sprawdzenie limitu i publikację nowego procesu.
- `a_managed_session_reports_its_answers_and_waits_to_its_orchestrator_and_starts_no_sessions` sprawdza raport odpowiedzi i oczekiwania, odmowę zagnieżdżonego startu oraz odrzucenie nieznanego modelu i wysiłku. Powiadomienie rodzica nie udziela zgody. Użytkownik odpowiada po dołączeniu do dziecka. Modele zastąpił kontrolowany serwer.
