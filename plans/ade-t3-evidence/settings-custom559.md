# Własni dostawcy Agent CLI

Wiersze: SET-49
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent 0.1.142, Studio macOS ARM64. SHA-256 pliku wykonywalnego GuideApp559.app `512973e8ad080095b3ccad7681baa092a7b69be26a970549b5bae5a6bef72e9d`, CLI displaycli559 `7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6`.
Test: W ade/web uruchomiono `bunx playwright test e2e/cli-custom-providers.e2e.ts e2e/serve-custom-api.e2e.ts`. Każdy wariant interfejsu korzystał z własnego, lokalnego serwera HTTP i procesu Agent CLI uruchomionego z opcją -p. Okno działało w osobnym katalogu domowym z przykładową konfiguracją.
Wynik: 4/4 E2E, 98/98 Vitest, 296/296 wybranych prób Tauri i 1023 zaliczone testy CLI (4 pominięte). Dzienniki Studio pod `/tmp/ade-622-47a0/` to `win559/custom-final.log`, `win559/custom-vitest2.log`, `guidecheck559.log` i `displaycli559/window.log`. Tsc i oxlint przeszły. Po pierwszej próbie do kontroli tłumaczeń dołączono moduł cli-custom-providers.

- Pusta lista modeli powodowała pobranie /v1/models na testowych endpointach. Chat Completions i Responses używają bazowego adresu z /v1, Messages dodaje ten fragment sam. Z każdego protokołu wrócił tekst fruit-911. Przy pustym api_key_env serwer nie otrzymał wartości klucza. Nazwa orchard/apple trafiła do żądania jako apple.
- Podgląd w Ustawieniach pokazuje protokoły, prefiksy, domyślne rozmiary 32768 i 16384, jawne rozmiary i tryb wykrywania. Odrzucono zastrzeżone nazwy, nazwę z ukośnikiem i brak wymaganego URL. Próba CLI `old_fast_flag_loads_as_fast_speed_and_a_preset_name_fills_its_endpoint` sprawdza adres i zmienną klucza dla konfiguracji wbudowanej.
- Wykorzystano edytor systemowy dla stałej ścieżki ~/.agents/settings.json. Renderer nie otrzymuje adresów ani nazw zmiennych z tej konfiguracji. Test Tauri tworzy brakujący plik, zachowuje istniejący bajt po bajcie i na macOS odmawia otwarcia dowiązania. E2E sprawdza dostępność przycisku, podmianę próbnego pliku poza aplikacją i jawne odświeżenie. Nie uruchamiano zewnętrznego edytora użytkownika.
