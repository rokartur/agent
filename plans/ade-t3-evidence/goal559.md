# Potwierdzanie celów w sesji

Wiersze: TOOL-08
Data: 2026-12-22
Rewizja: Studio macOS ARM64, roboczy Agent 0.1.142 cc2c5ac80f35460e24cd95c66c82e2b3678a6bad88bc9f199c18ab7ef38ff91a, GrokWindow559.app dd87e8e0f245ff3c353f4ec855e6be211ba77d58a63736d60e11d4be177ac941.
Test: cargo test -j 2 --locked --bin agent -- --test-threads=4 oraz bun run e2e e2e/serve-answer.e2e.ts -g TOOL-08. Logi Studio w /tmp/ade-622-47a0/goalGate559/window.log i chat559/goalA559/log.
Wynik: 1025 zaliczonych, 4 pominięte w CLI. 1/1 w oknie z rzeczywistym procesem CLI i kontrolowanymi odpowiedziami modelu.

Próba utworzenia celu przez narzędzie wyświetliła cel i limit 50 000 tokenów. Anulowanie nie ustawiło celu. Kolejna propozycja wymagała wyboru „Set goal”. Próba zamknięcia z samą spacją zwróciła błąd. Po przekazaniu dowodu odczyt zwrócił ukończony cel i treść dowodu. Test jednostkowy sprawdził też stan aktywny, licznik, limit 4000, brak interfejsu i zamknięcie kanału odpowiedzi. Polecenie użytkownika /goal ma własną ścieżkę.
