# Harmonogram kontroli dostawców i Git

Wiersz: OPS-03

Data: 2026-12-21

Rewizja: ADE 0.1.138 na macOS arm64, baza nav51 na Studio `0f671972cccd99a23e75447e19194781da4b5e05` ze zmianami z [diagnostyki](window-diagnostics-665.md) i kontrolami dostawców na stronie Providers. SHA-256 paczki `ADE-macos-arm64.zip` to `a781847c30044e05ab79a2e6ec1169973df8a81fb29e4aa32f60fc8073e9d46f`, pliku wykonywalnego `4bca0f305a789fd8cf1183b0e6fafd4058ea720911b86f3307edd99c409165b8`.

Test: W `/tmp/ade-663-ui/ade/web` na Mac Studio uruchomiono [testy profili](../../ade/web/e2e/background.e2e.ts) przez Playwright na Agent.app, z osobnym HOME, lokalnym repozytorium i skryptem rejestrującym wywołania wersji programu. Na stronie Providers ustawiono kontrolę co 30 sekund. Próbę wykonano przed zmianą i po niej.

Wynik: W `/tmp/ade-663-ui/health-before.log` poprzednia paczka pokazała tylko dwa odczyty podczas otwierania strony, bez powtórzenia przez 42 sekundy obserwacji. W `health-after.log` nowa paczka powtórzyła odczyt, cały test trwał 34,6 s. W `health-regression.log` przeszły próby przełączenia Balanced → Custom → Performance → Battery saver → Custom, ponownego uruchomienia i przywrócenia ustawień. Wartość 45 sekund i pauza przy pracy na baterii zostały zachowane. Odrzucono czas 3 sekund. Sprawdzono pobieranie zmian z lokalnego Git przy braku aktywnej tury i wyłączenie powtórzeń przy wartości 0.

Testy Rust w `ops-background.log` (16/16) oraz [testy harmonogramu](../../ade/web/src/background-probe.test.ts) obejmują wstrzymanie kontroli podczas blokady ekranu, pracy na baterii i w trybie oszczędzania energii. Te stany zasilania były symulowane. W `ops-unit.log` zaliczono 2624 testy frontendu, 2 pominięto. Sprawdzono integralność archiwum i podpis lokalny aplikacji (`codesign --verify --deep --strict`).
