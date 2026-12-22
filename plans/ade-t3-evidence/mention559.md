# Źródła wzmianek w kompozytorze

Wiersze: CHAT-27
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Mention559.app SHA-256 `27dc4f3e53a5d3f6d7a6e5f144fbc4ae77466bcd74e30661adc4a1d78016a7d4`.
Test: na Studio `bun run e2e e2e/composer-sources.e2e.ts --workers=1 --timeout=29000`, `bun run test src/composer-{sources,menu-items,tokens,mentions}.test.ts`, typecheck i oxlint.
Wynik: 1/1 E2E, 51/51 Vitest, typy i lint bez błędów.

W oknie na izolowanym profilu lista modeli z testowego adaptera ACP zawierała sonnet i opus. Wybór dopisał `@opus:opencode`. Kliknięcie znacznika otworzyło menu z nadal wybranym modelem sonnet. Wzmianka `@local` otworzyła stronę maszyn. Wybranie projektu o nazwie zawierającej spację wstawiło pełną ścieżkę, a kliknięcie przeniosło do istniejącej sesji tego projektu.

Dodatkowa próba jednostkowa wykryła dopasowanie krótszej nazwy projektu wewnątrz dłuższej ścieżki do pliku. Po poprawce testy obejmują wspólne prefiksy, spacje, zachowanie kodu, usuwanie znacznika i rozróżnianie modeli o tej samej nazwie.
