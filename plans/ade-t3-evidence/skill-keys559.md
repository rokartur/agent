# Skróty listy skilli oraz serwerów MCP

Wiersze: PKEY-16

Data: 2026-12-21

Rewizja: ADE 0.1.138, Studio, macOS ARM64, Skill559.app. SHA-256 ade-tauri `7da841b1cb1fb953d4805db4fb6711c5c2aaa94b5db813402cc458406728dec1`. CLI 0.1.142, SHA-256 `c60c394cba7c0802f7196e8dba983e596f3f9342129231575f443444e0ee831a`.

Test: `bun run e2e e2e/serve-controls.e2e.ts -g 'PKEY-16|/skills searches'` oraz osobna próba po dodaniu lokalnego odbiornika HTTP. Dzienniki na Studio w `/tmp/ade-622-47a0/chat559/{skills16,mcp16b}/log`. W CLI `cargo test --locked --bin agent tui::tests::window` zakończył się wynikiem 30/30 (`skill16/window.log`).

Wynik: 4/4 scenariusze w 44 s i 1/1 w 8 s. Pisanie filtruje, spacja przełącza jeden skill, Enter przełącza całe repozytorium wskazane w .skill-lock.json, w tym pozycję ukrytą przez filtr. Sprawdzono pierwszeństwo zarówno projektu, jak i katalogu użytkownika. W /mcp R wykonało ponowne połączenie. L dla procesu lokalnego nie rozpoczęło logowania. L dla HTTP pobrało metadane od serwera testowego na 127.0.0.1. Serwer zakończył ten etap odpowiedzią 404, bez uruchamiania prawdziwego logowania. Spacja wyłącza i włącza. Długi wpis projektu wymagał przeglądu i drugiej spacji. Wpis z enabled ustawionym na false w pliku pozostał bez akcji włączenia. Nie zmieniano konfiguracji użytkownika.
