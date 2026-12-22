# Powrót z Working do Active

Wiersze: BAR-29

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `af3ceca7042ed7f111498ee03d907c5918789560117b362b3ce50f801669cba4`, programu `d7b96d698af9923c04e55a936b055e2fcd8c49ad25389f164fb0ac5db61cf3a1`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: W ade/web uruchomiono Playwright `bun run e2e --workers=1 e2e/serve-tasks.e2e.ts e2e/serve-panels.e2e.ts e2e/sidebar-running.e2e.ts e2e/side-chat.e2e.ts --grep "BAR-29|BAR-61" --timeout=60000`. ADE_APP wskazywał na program z paczki. CLI 0.1.142, SHA-256 `d54c70191cf67ec32bc5bee903773ba433fa650a55c9dce36ed1c4598a6b9eb1`. Lokalne serwery agent serve, testowy model i osobne HOME.

Wynik: Przeszło osiem scenariuszy, w tym pięć dotyczących Working. Przed poprawką zakończona rozmowa wracała za ręcznie ustawione wiersze, a praca w tle po zakończeniu tury znikała z Working. Teraz zakończenie, błąd i prośba o zgodę przywracają wiersz na początku Active. Pozostałe wiersze zachowują kolejność. Sprawdzono rzeczywisty proces terminala i subagenta w tle, subagenta pierwszoplanowego, odłożenie rozmowy i oczekiwanie na kontrole PR zapisane w indeksie. Przypięty i pogrupowany wiersz zachowały pozycję. Testy Rust objęły wyłączenie sekcji w ustawieniach urządzenia oraz usuwanie stanu pracy w tle po zakończeniu, błędzie i zmianie sesji.
