# Nawigacja między obszarami okna

Wiersze: NAV-01, NAV-02

Data: 2026-12-22
Rewizja: Mac Studio. Porównanie z docs/user/keyboard-focus.md w T3 Code 3f4e5a2. Podpisana FocusNav559.app, SHA-256 programu c634be34df506627c50a32648a35e31ea23267c8cb6e76ba2a493866d2b25e31.

Test: W ade/web wykonano `bun run e2e e2e/keys.e2e.ts -g 'NAV-01|NAV-02|F6 moves|the command palette runs'`. Przeszły 3 z 3 prób. Log na Studio w `/tmp/ade-622-47a0/chat559/f6a/log`.

Wynik: W oknie z historią F6 przeszedł od wiersza sesji do rozmowy, a Shift+F6 wrócił do tego samego wiersza. Sprawdzono też oba kierunki z Cmd, przejście do pola wiadomości, zatrzymanie fokusu w palecie i powrót po Escape. W ustawieniach wyszukiwarka odzyskała fokus zarówno po przejściu do treści i z powrotem, jak i po zamknięciu palety. Przy schowanym pasku F6 przeniósł fokus z panelu Overview do rozmowy. Próby objęły klawiaturę w CEF na macOS, bez zewnętrznej przeglądarki.
