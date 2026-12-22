# Sterowanie Claude, ustawienia dostępu i zadania

Wiersze: AGT-09

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, LinkedApp559.app, SHA-256 ade-tauri `fffc82874d9d9c2602c59d9822383388874da6ae7f3cdd1d757582da30fcfca7`.

Test: `bun run e2e e2e/claude-integration.e2e.ts --workers=1 --timeout=29000`, `bun run typecheck` oraz testy Rust w `agents::acp::claude::tests`. Symulator Claude ACP i tymczasowy katalog profilu z pustym katalogiem rozszerzenia. Bez kont i bez dostępu do danych przeglądarki.

Wynik: 4/4 E2E w 21,9 s. Dla Bash i Agent po upływie 3 sekund ADE wysłało do mostka reklamującego sterowanie pojedyncze żądanie `_session/steering` z opcją `promptRequired`. Po potwierdzeniu tekst wystąpił w historii raz. Po odmowie kolejka wysłała go w nowej turze raz. Zmianę wykonania narzędzia na pracę w tle realizuje obsługujący to rozszerzenie mostek. Test obejmował granicę protokołu, bez wykonania rzeczywistego polecenia przez Claude.

Weryfikacja obejmuje też odebranie postępu zadań po włączeniu `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`, odfiltrowanie Auto przez `permissions.disableAutoMode`, wykrycie rozszerzenia po włączeniu opcji w profilu, przekazanie obu jawnych flag Chrome i pierwszeństwo blokady administracyjnej. Wykrywanie wymaga włączenia przez użytkownika. Rust sprawdza ponadto odmowę po niedozwolonej zmianie trybu i wykluczenie równoległych narzędzi z automatycznego sterowania.
