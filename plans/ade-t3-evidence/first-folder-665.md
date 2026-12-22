# Pierwszy wybór folderu

Wiersze: WIN-26

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `af3ceca7042ed7f111498ee03d907c5918789560117b362b3ce50f801669cba4`, programu `d7b96d698af9923c04e55a936b055e2fcd8c49ad25389f164fb0ac5db61cf3a1`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Playwright w ade/web, `bun run e2e --workers=1 e2e/onboarding.e2e.ts --grep WIN-26 --timeout=90000`. ADE_APP wskazywał na program z paczki. Testowy HOME i odpowiedzi systemowego okna wyboru folderu podstawione przez ADE_FAKE_PICKED_FOLDER.

Wynik: Oba testy przeszły. Po anulowaniu ADE nadal wyświetla ekran powitalny, lista sesji jest pusta i konfiguracja nie jest oznaczona jako zakończona. Po ponownym uruchomieniu i wyborze folderu ze spacją w nazwie aplikacja otwiera pierwszą rozmowę. W indeksie jest jeden identyfikator zgodny z otwartą rozmową, a katalog roboczy jest zgodny z wyborem.
