# Historia, terminal i przywracanie plików ACP

Wiersze: AGT-27

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Manage559.app (`cbeb392fdd9633b8935bcd63470b5cc74f48501f2432a59ca178b246a1f7b2b7`) oraz Durable559.app (`9476134078aa06c21e77698d38ba13a1a9facec0e51d6c4ddf2fa4a444542213`), SHA-256 ade-tauri.

Test: `bun run e2e e2e/provider-sessions.e2e.ts --workers=1` (Manage559, cmd559/run-0xyM/run.log), `bun run e2e e2e/acp-checkpoint.e2e.ts --workers=1` (Durable559, cmd559/run-c94k/run.log). Testy Rust `delete_requires_explicit_capability_and_project_membership` (manageTests559-core.log) i `protects_parallel_edits_and_reverts_exact_bytes_only_after_preflight` (samodzielny moduł na Studio).

Wynik: 3/3 E2E i 2/2 wskazane testy Rust. Listowanie sprawdza następne strony i pomija inne projekty. Import wznawia ten sam identyfikator tylko raz. Usuwanie wymaga zgodności projektu, deklaracji wsparcia i potwierdzenia. Wątek powiązany z ADE jest chroniony. Próbny adapter Devina wywołał /usr/bin/tty w PTY aplikacji, otrzymał wynik i zwolnił terminal. Rewind odmówił po zewnętrznej edycji. Dla niezmienionego pliku odtworzył treść i rozpoczął nowy proces oraz sesję z kontekstem sprzed cofniętego polecenia.

Zakres: lokalne adaptery testowe bez kont. Rewind plików obejmuje zapisy `fs/write_text_file` aktywnego procesu ACP, do 8 MiB lub 256 edycji. Zmiany wykonane samodzielnie przez narzędzia zewnętrzne oraz odtworzenie checkpointu po restarcie pozostają poza tym zakresem.
