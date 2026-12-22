# Kolejność dostawców, limity kontekstu i Headroom

Wiersze: PKEY-12, SET-23
Data: 2026-12-21
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Line559.app SHA-256 `802e66ffa9d140581ed558d907d66a14710a019af4ff0717889cc03c1ef50129`, CLI SHA-256 `d207eff77f1fc390e0f7e5e2e449c11cf0e03468800e563acb0dee105b9165b0`.
Test: Playwright `ade/web/e2e/serve-provider-routing.e2e.ts`, rzeczywiste okno i CLI ze świeżym katalogiem domowym oraz testowym dostawcą HTTP. Dodatkowo `tool_settings::routing::tests::opening_settings_preserves_order_and_headroom_stays_private`, `ipc::tests::bindings_match_the_rust_types`, `settings::tests::provider_sort_applies_default_alphabetical_and_manual_orders` i 106 testów Vitest dostawców, ustawień i tłumaczeń.
Wynik: 1/1 E2E, 3/3 Rust i 106/106 Vitest. Logi Studio w `/tmp/ade-622-47a0/` pod ścieżkami `cmd559/run-2KLo/run.log`, `routing559.log`, `cmd559/routing/sort.log` i `cmd559/vis/route-search-tests.log`.

Test porównuje zawartość pliku przed otwarciem ustawień i po nim. Sprawdza sortowanie domyślne, alfabetyczne i ręczne z zachowaniem niewymienionych dostawców oraz kolejności wpisów spoza edytowanej listy. Strzałki zmieniają zaznaczenie, Shift ze strzałką przesuwa dostawcę, Tab i Shift+Tab przełączają listy modeli i wyszukiwania. Drugi panel potwierdza tę samą kolejność i krokowe zmiany okna kontekstu dla dostawcy i odfiltrowanego modelu wraz z usunięciem nadpisania.

Zmiany trafiają do ustawień nowych sesji na tym urządzeniu. Kod CLI w `cli/src/api/mod.rs` stosuje tę kolejność przy wyświetlaniu kont, a `cli/src/tools/web/mod.rs` pobiera posortowaną listę przy wyszukiwaniu. Próba nie używała rzeczywistych kont ani zewnętrznych usług wyszukiwania.

Enter zapisuje URL Headroom bez końcowych ukośników i token bez skrajnych spacji. Esc porzuca zmianę. Zapisany token nie wraca w odpowiedzi IPC ani przy ponownym otwarciu pola. Próba dotyczy edycji ustawień, nie uruchamiała serwera Headroom.
