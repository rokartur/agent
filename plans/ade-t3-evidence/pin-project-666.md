# Przypinanie projektu wspólnego dla kilku maszyn

Wiersze: BAR-07

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `1b4e830721c0a410b604bed867980b82a7224410148cf55ec0b75c0f5b94bc3e`, programu `2b2a594f32653920f40eb1d7692d9f58ec0e410032a681beaa43742ba3672f60`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Studio `/tmp/ade-663-ui/bar666s-check.log`, Playwright `e2e/sidebar-rows.e2e.ts` z filtrem `BAR-07|BAR-05`. Testowy CLI zwracał status dwóch maszyn. `cargo test --locked -p ade-tauri bindings_match_the_rust_types` sprawdził typy w 15 próbach.

Wynik: Oba testy przeszły w 12,7 s. Dopóki jedna z maszyn była niedostępna, aplikacja wyjaśniła odmowę i zachowała porządek alfabetyczny. Po połączeniu obu maszyn projekt pear przeszedł nad apple. Po restarcie poza widokiem folderów nadal był pierwszy. Odpięcie przywróciło poprzednią kolejność.
