# Zaznaczanie w wiadomości i obsługa myszy w /git

Wiersze: MOUSE-02, MOUSE-03
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Alert559.app SHA-256 `61f8f2e52f6354a1f4f3a297e8e844360e7e62c26340120d448269b7d445576c`, Agent CLI SHA-256 `e5743d66da2c475820fe4c1c4f69dd2ee497bd077671dd409e706b0ef5b46573`.
Test: na Studio `bun run e2e e2e/serve-mouse.e2e.ts --workers=1 --timeout=80000` z podpisaną aplikacją, rzeczywistym CLI, tymczasowym HOME i lokalnym serwerem HTTP udającym dostawcę. Wzorzec CLI w cli/src/tui/input.rs oraz cli/src/tui/git_sidebar.rs.
Wynik: 5/5 E2E w 22,0 s oraz 89/89 Vitest, typecheck i lint bez błędów. Log Studio `/tmp/ade-622-47a0/cmd559/run-o15s/run.log`. Trzy scenariusze okna wykazały brakujące zachowania przed poprawką w Rew559 (run-i8Hm/run.log).

Terminal o rozmiarze 120 × 40 potwierdził przycięcie zaznaczenia po przesunięciu myszy nad wiersz edytora i wysłanie tekstu do schowka właściwego klienta. W oknie rzeczywisty ruch myszy ustawia kursor i przeciąga zaznaczenie poniżej ostatniego wiersza. Test przechwytuje wywołanie writeText zamiast zapisywać do schowka użytkownika. Sprawdza włączone oraz wyłączone copy_on_select, przewijanie długiego szkicu kółkiem i uwzględnienie scroll_lines=5 przy zdarzeniach liniowych.

W tymczasowym repozytorium TUI otwiera zmianę po przesunięciu kółka i Enter, a po kliknięciu tego samego pliku pokazuje jego nowszą treść. Okno sprawdza zwijanie i rozwijanie repozytorium, wybór jednego wiersza na zdarzenie kółka w obie strony bez nadpisywania podglądu, zgodność kliknięcia i Enter oraz dolną granicę listy 36 plików wirtualizowanej przez TanStack Virtual.
