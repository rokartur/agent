# Settle i terminale projektu

Wiersze: BAR-31

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SettlePty559.app, SHA-256 pliku wykonywalnego 7dbe20b25430b2159e7b6da54da3466864f32506be3dcf3d5492b789637b7d49.

Test: `bun run e2e e2e/project-actions.e2e.ts -g 'settling a thread'` (macOS, rzeczywiste powłoki i repozytoria testowe), test Rust `settle_only_closes_a_known_idle_shell_without_children`.

Wynik: 7/7 E2E w 60 s. Bezczynny terminal zamknął się. Polecenia na pierwszym planie i w tle zapisały wyniki po przeniesieniu sesji do Settled. Użytkownik mógł dokończyć wpisane polecenie. Skrypty stopOnSettle zatrzymały się zgodnie z wcześniejszą zgodą. Zatwierdzone skrypty runOnSettle wykonały się w kolejności w worktree, z zachowaniem informacji o awarii i pominięciem głównego katalogu repozytorium.

Ograniczenia: automatyczne rozpoznanie bezczynnej żywej powłoki wymaga uniksowego PTY i dostępnego /bin/ps. Na Windows albo przy nieznanym stanie aplikacja zostawia działający terminal otwarty. Testy procesu wykonano na macOS.
