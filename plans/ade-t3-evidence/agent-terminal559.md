# Agenci w terminalu

Wiersze: AGT-38, AGT-39

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Tracker559.app, SHA-256 8cc9e589f0db1c82c19c2c3bb8a8d47ab52cfa285b91f47802b18933853039bf.

Test: `bun run e2e e2e/agent-terminal.e2e.ts --workers=1 --timeout=42000` na Studio, ponadto `bun run typecheck` i oxlint zmienionych plików. Aplikacja używa dwóch rzeczywistych PTY w tym samym katalogu, lokalnych programów testowych claude, codex i claude-agent-acp oraz pustego HOME. Bez kont i połączenia z API.

Wynik: 1/1 w 12,4 s, TypeScript i oxlint bez błędów. Pisanie do Claude, zmiana sesji, niezależny start Codexa, zakończenie pracy Claude przez OSC w tle oraz zapis flagi unread. Próba restartu działającego procesu została odrzucona. Po zakończeniu Codex pokazuje tylko Restart i także w warstwie IPC odrzuca próbę wznowienia w czacie. Po powrocie do Claude nadal działał ten sam pojedynczy proces. Restart użył --resume z pierwotnym identyfikatorem --session-id, a wznowienie przez ACP wykonało session/load z tym samym identyfikatorem i pokazało odpowiedź z historii. Weryfikacja obejmuje kontrakt programów, bez logowania do komercyjnych usług. Osobny przypadek Rust side_turn_refuses_terminal_agents_before_starting_a_second_pty sprawdza przerwanie pobocznej tury przed uruchomieniem programu.
