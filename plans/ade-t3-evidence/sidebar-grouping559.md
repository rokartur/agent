# Grupy wątków, sekcje i karty PR

Wiersze: BAR-27, BAR-58

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. MovePr559.app na Studio, SHA-256 pliku wykonywalnego 2b4218af43e19266b9cb9aca0db41c74f76031da89cfad03e44efceeb1c64e33.

Test: `bun run e2e e2e/sidebar-t3.e2e.ts e2e/sidebar-groups.e2e.ts -g 'BAR-27|BAR-58|BAR-59|BAR-60'`, dodatkowo `-g 'BAR-58: group'` dla zaznaczenia obejmującego dwie maszyny. Zestaw prCardWeb559 obejmował także Vitest, TypeScript i oxlint.

Wynik: 6/6 E2E i 1/1 dodatkowy, 2747/2747 Vitest. Po rozwinięciu Working sprawdzono istniejący wpis obserwowanego PR, numer, gałąź i oczekujące sprawdzenia. Przełączenie sidebar_card na row ukryło dodatkową linię. Po przeładowaniu stan rozwinięcia i zwinięcia Settled i Snoozed został zachowany. Sprawdzono także przełączenie grupowania po projekcie. Testy grup obejmują tworzenie, zmianę nazwy, przeciąganie, dołączanie do grupy uśpionej, wyłączenie i włączenie funkcji bez utraty przypisań. Jednocześnie zaznaczone wątki z różnych projektów trafiły do nowej grupy, następnie do innej i poza grupy. Trzeci wątek zachował stan.

Zakres: zdalny wątek miał zapisane powiązanie z odłączonym hostem Agent Serve. Grupowanie jest lokalne i nie wymaga połączenia. Nie sprawdzano tu synchronizacji kolejności między urządzeniami z BAR-24.
