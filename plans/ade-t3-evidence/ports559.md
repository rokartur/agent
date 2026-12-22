# Podgląd serwera ze zdalnego komputera

Wiersze: WEB-13, NAV-13
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. PreviewNav559.app SHA-256 `fe57f52cbdd1ebcab4efa7745f022e9bd2eeed8439cb9329151152782b8ee76f`.
Test: na Studio `bun run e2e e2e/preview-ports.e2e.ts --workers=1 --timeout=29000`, `bun run test src/preview-ports.test.ts src/palette-model.test.ts`, typecheck, oxlint oraz test Rust `previews_require_both_device_and_policy_consent`.
Wynik: 2/2 E2E w 9,7 s, 4/4 Vitest. Kontrole typów, lint i test polityki przeszły.

W pierwszej próbie aplikacja odmówiła otwierania portu bez zapisanej trasy. Po jej dodaniu Cmd-klik w link po przekazaniu sesji wypełnił numer portu. Wbudowana przeglądarka wysłała żądanie z zachowaną ścieżką i parametrem. Drugie otwarcie użyło tego samego portu. Paleta pokazała czynne przekierowanie i otworzyła listę, z której udało się je zatrzymać. Próba nawiązania połączenia po zatrzymaniu nie powiodła się. Wyłączenie funkcji w ustawieniach urządzenia zamknęło ponownie otwarty port i zablokowało jego wznowienie. Ustawienia projektu nie udostępniają tego przełącznika. Test Rust sprawdził również nadrzędną blokadę `previewTunnel: false`.

Test użył prawdziwego gniazda TCP na 127.0.0.1, procesu potomnego i CEF. Izolowany skrypt zastąpił program SSH, sprawdził wymaganie weryfikacji klucza hosta i cel `-W`, a potem odpowiedział na żądania HTTP. Próba nie obejmuje negocjacji z serwerem OpenSSH ani połączenia z cudzym urządzeniem.

W drugiej próbie ten sam serwer lokalny działał przez oba uruchomienia. Przy włączonym wykrywaniu aplikacja pokazała port w pasku stanu i na karcie. Przy `T3CODE_PORT_DISCOVERY=0` usługa zwróciła pustą listę i obie kontrolki zniknęły.

Dla NAV-13 test czynnego przekierowania uzupełnia [sprawdzenie grup, akcji zablokowanych i ich uzasadnień](palette559.md).
