# Domyślne ustawienia agenta

Wiersze: AGT-40

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w DeviceApp559.app `58d160fd8df6f63478aaf5cecff77bf67e86efa375ad15e77c78d67b073579e0`.

Test: `bun run e2e e2e/agent-lifecycle.e2e.ts -g AGT-40 --workers=1 --timeout=29000` w ade/web na macOS, izolowane katalogi użytkownika i lokalne procesy ACP. Dodatkowo wcześniejszy przebieg `cargo test --locked -p ade-core --lib -- agents:: store::tests::a_repos_agent_json_cannot_set_an_agent_command_variables_or_mcp_servers --test-threads=2` na Studio.

Wynik: 3/3 E2E i 108 testów ade-core zaliczonych (4 pominięte). Pięć własności potwierdzonych w działającym oknie i przez zapis wywołań ACP.

- OpenCode otrzymał polecenie z ustawień, dodatkowe argumenty z zachowaniem spacji i zmienną środowiskową.
- Przed pierwszym promptem agent zaakceptował tryb plan. Brak wybranego trybu w ofercie zakończył próbę odpowiednim błędem bez wysyłania promptu.
- Kolor znacznika w panelu bocznym odpowiadał wartości #123abc. Po zmianie na #9463bd w ustawieniach dostawcy odczytano nową wartość z modelu panelu i z pliku. Zapis zachował pozostałe ustawienia, w tym środowisko.
- Próba ustawienia pełnego dostępu jako trybu początkowego zakończyła się odmową bez zmiany pliku.
- Konta Claude miały osobne katalogi, a zmiana konta w trakcie tury była zablokowana.

Testy rdzenia potwierdziły też, że lokalny plik agent.json projektu nie może ustawić agents, env ani mcp_servers. Test z podstawionymi czytnikami keychain: i op:// potwierdził rozwijanie odwołań przy starcie i błąd wskazujący jedynie nazwę zmiennej po nieudanym odczycie. Nie korzystano z rzeczywistych kont ani magazynów sekretów.
