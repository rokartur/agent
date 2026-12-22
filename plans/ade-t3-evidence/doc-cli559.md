# Ciągłość sesji i składanie instrukcji dla modelu

Wiersze: DOC-06, DOC-08
Data: 2026-12-22
Rewizja: Mac Studio ARM64, Upload559.app SHA-256 93f25828d7e4bf72edcf78468a11aeb662401696f9defed0884b473628106fc7, CLI 0.1.142 SHA-256 307469e708a64d917066b91e338af21c37134a6fee96ead052f2c12c70f793e7.
Test: e2e/serve.e2e.ts z filtrem `DOC-06|a new project session streams`, następnie wersja z rzeczywistym PTY w chat559/ade/web/e2e/doc-pty.e2e.ts. W cli uruchomiono `cargo test -j 2 --locked --bin agent -- agent::prompt::tests agent::modes::tests a_read_by_file_path_or_range settings::tests`. Logi na Studio w /tmp/ade-622-47a0/chat559/{doc06a559,doc06ptyB559}/log i /tmp/ade-622-47a0/doccli559/window.log.
Wynik: 2/2 w oknie, 1/1 z PTY oraz 44/44 w Rust.

- Dwa połączenia terminalowe z jednym procesem serve pokazały identyczne polecenie i odpowiedź w trakcie tury. Po zamknięciu obu i okna ADE lokalny model dokończył odpowiedź. Obserwator protokołu otrzymał jeden koniec tury. W powtórzeniu proces uruchomiony przez pty.fork wykonał agent attach z identyfikatorem sesji. Z terminala 120 × 40 odczytano oczekiwany tekst. Ponowny odczyt potwierdził ten sam PID, identyfikator i jedno żądanie modelu.
- Próba projektu przed zaufaniem i po nim rozróżniła globalne i projektowe SYSTEM.md oraz APPEND_SYSTEM.md, wybrała AGENTS.override.md przed wariantem wielkimi literami i sprawdziła powrót do AGENTS.MD. Testy zagnieżdżonych reguł sprawdziły pierwszy odczyt przez ścieżkę i zakres oraz brak powtórzeń. Dodatkowe przypadki obejmowały listę umiejętności, ich priorytet i wszystkie style odpowiedzi.
