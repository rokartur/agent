# Szczegóły wątku, serwery i zużycie konta

Wiersze: CHAT-78, CHAT-79, CHAT-80, CHAT-81, CHAT-82

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, w szczególności ThreadDetailsCard, ThreadDetailsPanel, threadDetailsItems i ThreadServersPanel. Na Studio użyto podpisanego Mention559.app na macOS, SHA-256 pliku ade-tauri `27dc4f3e53a5d3f6d7a6e5f144fbc4ae77466bcd74e30661adc4a1d78016a7d4`.

Test: Playwright w oknie ADE, `ade/web/e2e/thread-details.e2e.ts`, Vitest `ade/web/src/thread-details-prefs.test.ts` i Rust `cargo test -p ade-core --lib rate_limit`. Logi na Studio w `/tmp/ade-622-47a0/details78/` obejmują `mentionall.log`, `verified.log`, `prefs.log` i `tsc5.log`. Wyniki adapterów są w `/tmp/ade-622-47a0/details-rate559.log`.

Wynik: 6/6 testów okna, 2/2 testów preferencji i 2/2 testów adapterów. Dodatkowo na DetailsB559.app przeszły regresje automatycznego pobierania Git przy ukrytych kontrolkach i usuwania bocznych rozmów bez usunięcia rozwidleń.

- CHAT-78. W szerokim oknie menu pokazało 16 pozycji. Zamknięcie karty zapisało `thread_details: false`, a po restarcie pozostała zamknięta. Ponowne otwarcie zachowało konfigurację. W wąskim oknie test sprawdził także miejsce na rozmowę, szkic i fokus.
- CHAT-79. Przeciągnięcie skryptów na początek, ukrycie środowiska, restart i reset zachowały pozycję i flagę nieznanego identyfikatora. Zmiana kolejności klawiaturą w ustawieniach urządzenia była widoczna w menu karty. Vitest sprawdził też starszą flagę zużycia, powtórzenia i błędne wartości.
- CHAT-80. Test uruchomił własny `python3 -m http.server 0 --bind 127.0.0.1` w katalogu testowym. Po anulowaniu zatrzymania otworzył URL w karcie przeglądarki. Po potwierdzeniu zatrzymania proces zakończył się, przycisk zniknął, a zajęty agent testowy nadal reagował na osobne polecenie zatrzymania. Scenariusz przeszedł na macOS oraz na Ubuntu ARM64 w Xvfb z Openboxem. Na Linuksie przeszedł osobno i w trzech powtórkach w [serii z testami terminala](window-diagnostics-665.md#linux-arm64).
- CHAT-81. W oknie sprawdzono wpisy planu, lokalnie zapisaną automatyzację, rozwidlenie, rozmowę boczną, zużycie konta, kontekst i trzy mierniki systemowe. Drugi scenariusz sprawdził nieobecność sekcji bez danych.
- CHAT-82. Dla zapisu 20 000 z 200 000 tokenów kliknięcie pierścienia otworzyło szczegóły z 10% zużycia. Sąsiedni przycisk dla pięciogodzinnego okna pokazał 42% i dokładny czas resetu. Bez danych limitu przycisk był nieobecny. Adaptery Codex i Claude przetestowano na komunikatach protokołu, a widok na zdarzeniach zapisanych w testowej sesji. Testy nie korzystały z kont produkcyjnych.

Późniejszą ochronę przed datą resetu poza zakresem JavaScript Date sprawdzono przez TypeScript, oxlint i oxfmt. Nie wchodziła w skład Mention559.app.
