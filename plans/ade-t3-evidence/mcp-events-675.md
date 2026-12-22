# Subskrypcje zdarzeń MCP

Wiersze: EXT-03

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `af3ceca7042ed7f111498ee03d907c5918789560117b362b3ce50f801669cba4`, programu `d7b96d698af9923c04e55a936b055e2fcd8c49ad25389f164fb0ac5db61cf3a1`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Na paczce ADE w ade/web uruchomiono Playwright `bun run e2e --workers=1 e2e/external-mcp.e2e.ts --grep "an app that may operate" --timeout=90000`. Tymczasowy HOME, agent testowy, klient i odbiornik webhooków na adresie zwrotnym. W ade uruchomiono `cargo test --locked -p ade-tauri -- external_mcp::tests::events:: external_mcp::tests::webhooks::`.

Wynik: Przeszedł test aplikacji i 15 testów Rust. Po zakończeniu tury klient otrzymał zdarzenie przez odpytywanie i webhook. Testy Rust sprawdziły strumień, wznowienie od kursora, informację o luce po przepełnieniu bufora 1000 zdarzeń, ograniczenie czasu subskrypcji webhooka do godziny i jej wygaśnięcie.
