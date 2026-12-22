# Archiwum w ustawieniach

Wiersze: BAR-41

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `3435a8893fc7a04a7734082354efafdafa7c6fde1e1ecece03c258963434f10a`, programu `4e5ddc07c607479f128f128a295158fc1dcee224a61d72ce6e556f27157995e1`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. W ade/web uruchomiono `bun run e2e --workers=1 e2e/sidebar-sections.e2e.ts --grep "BAR-41|BAR-40|BAR-64"` z ADE_APP wskazującym na program z paczki. Testy Rust objęły także archiwizację rozmów pobocznych i obsługę zaplanowanych zadań.

Wynik: Trzy próby przeszły (bar666i-check.log na Studio w /tmp/ade-663-ui). Sprawdzono podpis aplikacji i ZIP. W ade/web przeszły typecheck, lint, fmt i 2628 testów, 2 pominięto (bar666i2-final-*.log). W ade przeszły Clippy dla ade-tauri ze wszystkimi celami, test przywracania członków zespołu i cztery testy ade-tauri (bar666i-clippy.log, bar666i-core.log, bar666i-rust.log).

[Próba BAR-41](../../ade/web/e2e/sidebar-sections.e2e.ts) wcześniej wykazała, że można nadpisać szkic zarchiwizowanej rozmowy (bar666i-before.log). Po poprawce ADE odrzuca zmianę szkicu, wysyłkę wiadomości oraz polecenia queue, steer i command. Panel Settings → Archive pomija aktywną rozmowę. Unarchive z menu kontekstowego usuwa wpis z archiwum. Po powrocie do rozmowy pole wiadomości zawiera stary szkic. Zweryfikowano też cofnięcie archiwizacji i odmowę dodania załączników.

[Agent zewnętrzny](../../ade/tauri/src/external_mcp/tools.rs) korzysta z tych samych sprawdzonych poleceń send_prompt i session_action. Próbę przeprowadzono na granicy IPC, bez zewnętrznego klienta MCP. [Test silnika automatyzacji](../../ade/tauri/src/automations/engine_tests.rs) potwierdził odmowę wykonania zadania dla zarchiwizowanej sesji.
