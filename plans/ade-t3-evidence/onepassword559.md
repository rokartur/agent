# Poświadczenia z 1Password

Wiersze: INT-08, INT-09

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SettlePty559.app SHA-256 7dbe20b25430b2159e7b6da54da3466864f32506be3dcf3d5492b789637b7d49.

Test: `bun run e2e e2e/secret-provider.e2e.ts e2e/opencode-server.e2e.ts e2e/grok-build.e2e.ts --grep 'INT-08|INT-09|AGT-15:' --workers=1 --timeout=42000`. Testy Rust `agents::onepassword::accepts_single_item_references_only`, `store::tests::removing_onepassword_clears_device_references_in_one_edit` i `secret_provider::secret_provider_is_opt_in` przeszły na Studio.

Środowisko: izolowane katalogi użytkownika, zastępcze polecenie op, fikcyjne SDK i lokalne serwery. Bez otwierania 1Password, prawdziwych tokenów i połączeń z usługami zewnętrznymi. Włącznik `T3CODE_FEATURE_FLAGS=secret_providers`. Wybór metody jest lokalny dla urządzenia. Tryby Service Account i Connect używają [zmiennych obsługiwanych przez CLI 1Password](https://developer.1password.com/docs/cli/environment-variables/). Konfiguracja zawiera tylko tryb i odwołania. Zmiana trybu ani usunięcie dostawcy nie modyfikuje sejfu, nadpisań projektowych ani już uruchomionych sesji.

Wynik: 6/6 E2E. Wyłączona funkcja odrzuca weryfikację. Zablokowany CLI wyświetla opcję otwarcia 1Password i ukrywa diagnostykę procesu. Sprawdzono rzeczywiste przerwanie oczekiwania po 45 sekundach, izolację trzech trybów, przełączanie źródła, sprawdzenie odwołania, wywołanie generatora tekstu na serwerze lokalnym i usunięcie referencji. Dla Grok tylko wybrane konto korzysta z klucza odzyskanego przez op. Druga instancja używa własnego profilu. OpenCode przekazuje tylko przypisane hasło, bez danych z poprzedniego adresu. Atrapy op i procesów Node dla Grok i OpenCode kończą działanie błędem w razie odziedziczenia danych uwierzytelniających Service Account lub Connect w trybie desktopowym.

Pełny przebieg na MovePr559.app: `bun run e2e e2e/onepassword-forge.e2e.ts e2e/secret-provider.e2e.ts e2e/opencode-server.e2e.ts e2e/grok-build.e2e.ts --workers=1 --timeout=42000` 16/16 w 1,4 min. Pierwsze wspólne przebiegi ujawniły, że test konfliktu zostawiał ustawienia w katalogu użytkownika współdzielonym przez worker. Każdy scenariusz korzysta teraz z własnego, świeżego katalogu.

Ponowna weryfikacja: MovePr559.app SHA-256 2b4218af43e19266b9cb9aca0db41c74f76031da89cfad03e44efceeb1c64e33. `bun run e2e e2e/onepassword-forge.e2e.ts --workers=1 --timeout=42000` 2/2 w 5,8 s. Usunięcie dostawcy czyści wskazane pola hostów, Jira i Linear, pozostawia odwołanie do Keychain i nieznane pola. Wymuszona równoległa zmiana pliku ustawień powoduje odmowę usunięcia. Poprzedni dokument Forge zostaje przywrócony, a nowszy zapis w ustawieniach pozostaje na miejscu.
