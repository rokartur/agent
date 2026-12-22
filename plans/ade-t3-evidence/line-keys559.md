# Edycja wiersza w kompozytorze

Wiersze: KEY-03, KEY-10, KEY-11, KEY-12, KEY-13, KEY-14

Data: 2026-12-21

Rewizja: ADE 0.1.138, Studio, macOS ARM64, Line559.app. SHA-256 ade-tauri `802e66ffa9d140581ed558d907d66a14710a019af4ff0717889cc03c1ef50129`.

Test: `bun run e2e e2e/thread.e2e.ts -g 'KEY-03 KEY-10|CHAT-03: Enter'`. Playwright na podpisanej paczce, izolowany katalog domowy i symulowany agent. Logi na Studio w `/tmp/ade-622-47a0/chat559/linekeys/log` oraz `/tmp/ade-622-47a0/linecheck559.log`.

Wynik: 2/2 w 18,5 s, typy i lint bez błędów, 2666/2666 Vitest. E2E porównał pozycję kursora i dokładną treść wielowierszowego szkicu ze znakiem spoza BMP, łącznikiem oraz podwójną spacją. Nie powstała wiadomość użytkownika. Próba CHAT-03 sprawdziła też zachowanie IME oraz wysyłanie po zmianie ustawień i restarcie.

- Ctrl+J i Shift+Enter wstawiają nowe wiersze. Home/End, Cmd+←/→ i Ctrl+A/E działają w bieżącym wierszu.
- Alt+←/→, Ctrl+←/→ i Alt+B/F poruszają się po słowach tak jak w edytorze CLI. Ctrl+W/H oraz Alt/Ctrl+Backspace usuwają poprzednie słowo z odstępem.
- Ctrl+U i Cmd+Backspace usuwają początek wiersza, a na jego początku łączą wiersze. Ctrl+K nie usuwa następnego wiersza nawet po powtórzeniu na końcu bieżącego.
