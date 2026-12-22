# Aktywność kart i status sesji

Wiersze: CLI-12, CLI-13
Data: 2026-12-21
Rewizja: Studio, macOS, Hooks622.app SHA-256 `722fa4b74786b737b8e01a12a9d6a970f8f54d27caadd850a706541534d04c2f`, CLI 0.1.142 SHA-256 `d7ae9e3ae221ea10fba722912f6cfc987e4b21a9300c14c687fd216026811329`.
Test: `ade/web/e2e/terminal-activity.e2e.ts`, Playwright przez CDP, dwa terminale z powłoką POSIX i rzeczywiste polecenia CLI.
Wynik: Obie próby przeszły na Studio. Logi w `/tmp/ade-622-47a0/checkhooks.log` oraz `/tmp/ade-622-47a0/cli-activity.log`.

W poprzedniej paczce brakowało nasłuchu na ade.sock. Po podłączeniu gniazda do Tauri każda z sześciu par zdarzeń włączała i wyłączała wskaźnik pracy drugiej karty. Pierwsza karta pozostawała bez wskaźnika. Test obejmuje również komunikat JSON Codex. Osobny test CLI potwierdza wybór gniazda.

Test statusu sprawdza komunikaty dla pustego argumentu i wyłączonej aplikacji. Po uruchomieniu okna aktualizuje wiersze katalogu i jego rodzica, pomijając niezależny projekt. Sprawdza domyślne gniazdo i AGENT_SOCKET, pominięcie drugiej linii i skrócenie 220 liter ą do 200.
