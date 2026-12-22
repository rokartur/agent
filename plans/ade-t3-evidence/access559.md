# Uprawnienia macOS

Wiersze: WIN-28
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Open559.app, SHA-256 ade-tauri ff9802ec12c8ac152faa0fd1dc4d8c74967e1ceb42347ab094f24dcfc5d7cfcb.
Test: bun run e2e e2e/window-snapshot.e2e.ts -g WIN-28. Dziennik Studio /tmp/ade-622-47a0/chat559/accessA559/log.
Wynik: 1/1 w oknie. Cztery odmowy, instrukcje ręcznego przyznania, brak samoczynnego otwierania ustawień, dokładnie cztery adresy po kliknięciach i odświeżenie stanu dysku bez ponawiania monitów.

Kontrolowane odpowiedzi ADE_MEDIA_TOOLS zastąpiły TCC i otwieranie paneli systemowych. Zgody na Studio pozostały bez zmian. Dostęp do całego dysku w aplikacji jest szacowany na podstawie możliwości otwarcia chronionego pliku bez czytania zawartości.
