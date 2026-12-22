# Zamknięcie prośby o gwiazdkę

Wiersze: WIN-40

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `5461145fde888760de1e8cac55ce7acb66c90e180d5bbf5efc91e5e2c3cc1bc8`, programu `a534b5ddcb4de714cf2b637752aca90d7546d4e2b752e498ccc81d94080d7914`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: W ade/web uruchomiono `bun run e2e --workers=1 e2e/onboarding.e2e.ts --grep WIN-40 --timeout=90000` z ADE_APP wskazującym na program z paczki. Tymczasowe HOME, lokalne atrapy gh, agenta i przeglądarki. Żadna operacja nie trafiła na GitHuba.

Wynik: Oba testy przeszły. Po pięciu zapisanych wysłaniach i jednej nowej wiadomości okno odczekało bezczynność. Prośba pozostawiła fokus i tekst w kompozytorze. Dismiss zapisał decyzję w localStorage oraz onboarding.json. Po usunięciu wartości z pamięci przeglądarki wydzielone okno odtworzyło decyzję z aplikacji i wysłało następną wiadomość bez dodatkowego wywołania gh. Warianty powodzenia i błędu gh kierowały wyłącznie do rokartur/agent.
