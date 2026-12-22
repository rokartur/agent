# Adres MCP dla aplikacji zewnętrznych

Wiersze: EXT-01
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, Tracker559.app na Studio macOS ARM64, SHA-256 ade-tauri 8cc9e589f0db1c82c19c2c3bb8a8d47ab52cfa285b91f47802b18933853039bf.
Test: `bun run e2e e2e/external-mcp.e2e.ts` oraz `cargo test --locked -p ade-tauri --bin ade-tauri -- external_mcp::` w ramach testów integracyjnych. W katalogu /tmp/ade-622-47a0 na Studio zapisano chat559/mcpTracker559/log i trackerTests559.log.
Wynik: Przeszły 4 scenariusze w oknie i 78 testów modułu. Kreator pokazał URL aktywnego serwera. Terminal zwrócił ten sam adres wprost i jako JSON z polami url i connect. Nieznana opcja zwróciła kod 2. Po wyłączeniu dostępu port został zamknięty, a CLI odmówiło wyświetlenia adresu. Próby objęły jednorazowe parowanie, zgodę właściciela, cofnięcie dostępu i odmowę OAuth przez HTTP poza adresem lokalnym.

Polecenie `ade-tauri mcp url [--json]` wymaga działającego okna i lokalnego gniazda właściciela na Uniksie. Na Windows adres udostępnia okno. Ze względu na wyłączenie T3 Connect pole connect ma wartość false. Trasy zewnętrzne wymagają HTTPS i osobnej konfiguracji właściciela. Test na Studio sprawdził lokalny serwer i walidację pochodzenia, bez publikacji adresu w internecie. EXT-02 pozostaje otwarte z uwagi na zakresy dostępu.
