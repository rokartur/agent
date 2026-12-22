# Menu okna i przeładowanie w trakcie tury

Wiersze: WIN-03

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64, CronPage559.app SHA-256 df5a14ef2b10965332b122e6bc9df2cd0ea2d56d1569f38369d25610837055f9.

Test: swiftc e2e/desktop-native.swift -o /tmp/ade-622-47a0/nativeMenu559. Z ADE_TEST_NATIVE_MENU wskazującym ten plik uruchomiono bun run e2e e2e/desktop.e2e.ts e2e/desktop-native.e2e.ts -g 'WIN-01|WIN-03|WIN-04'. Dziennik /tmp/ade-622-47a0/chat559/nativeWindowA559/log.

Wynik: 4/4. AppKit pokazał skróty Cmd+R, Shift+Cmd+R i Alt+Cmd+I. Skrót DevTools otworzył drugie okno, a pozycja menu zamknęła je. Zoom zmienił wymiary i przywrócił pierwotne. Bring All to Front przyjęło kliknięcie. AX potwierdziło wejście i wyjście z pełnego ekranu oraz minimalizację. Sterowanie dotyczyło tylko PID aplikacji testowej. DevTools sprawdzono w kompilacji debug.

Pierwsza próba ujawniła, że test oczekiwał menu bez narzędzi nawet w kompilacji z DevTools. Dodatkowo widoczność Stop wyprzedzała zapis początku tury. Po oczekiwaniu na turn_start w dzienniku sesji uruchomiono oba rodzaje przeładowania przez komendy menu. Każde odtworzyło szkic, zachowało pracującą sesję i nie powieliło wiadomości. Użyto kontrolowanego procesu ACP.
