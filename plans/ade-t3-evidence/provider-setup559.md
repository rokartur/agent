# Instalacja agentów i logowanie przez CLI

Wiersze: AGT-01, AGT-06

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w ForgeLogin559.app `5c74011e6dab109dcb8ec22d9ff16b1345a19a7ebf9db6b69619ab3fb43b77ca`.

Test: `bun run e2e e2e/provider-setup.e2e.ts --workers=1 --timeout=29000` w ade/web na macOS. Procesy npm, Codex, Claude Code i op podstawione w osobnym katalogu. Okno uruchomiono bez dziedziczenia środowiska, z PATH ograniczonym do tego katalogu.

Wynik: 2/2 w 18,8 s. Po kliknięciu instalacji npm otrzymał właściwy zestaw pakietów, a po zamknięciu terminala okno wykryło nowe programy. Każdy test rozpoczął się bez zainstalowanego agenta.

- AGT-01. Okno uruchomiło osobno domyślną ścieżkę logowania i logowanie kodem urządzenia bez przeglądarki. Po wybraniu API key podstawiony CLI otrzymał wartość referencji wyłącznie przez stdin, bez klucza w argumentach i środowisku. Odczyt account/read potwierdził zalogowanie. Widok ustawień nie zawierał wartości.
- AGT-06. Po odrzuceniu logowania przez Claude.ai proces zakończył się kodem błędu. Okno zachowało instancję i pokazało instrukcję dla stanu wylogowanego. Drugie logowanie w terminalu aplikacji przez Anthropic Console zakończyło się wyświetleniem konta zwróconego przez status.

Próby sprawdzają kontrakt z CLI. Nie pobierały pakietów z sieci, nie wysyłały żądań OAuth, nie używały prawdziwych kont, hosta zdalnego ani magazynu sekretów. Kod urządzenia uruchomiono w lokalnym procesie bez przeglądarki.
