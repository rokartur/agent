# Zmiana projektu rozmowy

Wiersze: BAR-53

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `f5febad7af1ac3274f20d61f7177f4c70f2572fd1299ec0fcf88b77048e2eccd`, programu `ec35e8f8ae199e6de19509b26356ca3decd9b5907a1441220e62cb15eff096b4`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Studio `/tmp/ade-663-ui/bar666move2.log`, Playwright `e2e/sidebar-sections.e2e.ts -g BAR-53` i `bar666move-rust.log`, `cargo test --locked -p ade-tauri a_move_refuses_a_running_session`.

Wynik: Obie próby przeszły. Przed przeniesieniem i po nim lokalny adapter zapisał katalog procesu. Zmienił się z source na destination. W tej samej sesji pozostały obie odpowiedzi, pierwsza wiadomość i odsyłacz do zgłoszenia 17. Plik notes pozostał wyłącznie w source. Rust potwierdził odmowę podczas tury, na zdalnym hoście i w worktree innego repozytorium.
