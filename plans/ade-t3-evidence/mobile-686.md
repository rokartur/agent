# Ostatni projekt, odczyt, awarie i widżety urządzenia

Wiersze: MOB-06, MOB-07

Data: 2026-12-21

Rewizja: ADE 0.1.138, lokalny katalog roboczy na macOS, SHA-256 `dist/assets/mobile-app-D1hQVMpW.js` po `bun run build` wynosi `40abd3aedb04715ee7fdc8b525b52ae806b03fb4bb52d62892908b132c9ce8eb`. Kopia na Studio ma te same wersje plików `cli/src/tools/widgets.rs` i `ade/tauri/src/widgets/store.rs` co lokalny katalog.

Test: W `ade/web` wykonano `bun run e2e:mobile` na Chromium headless 1260 w emulacji Pixel 7 oraz `bun run test src/mobile-widgets.test.ts src/mobile-crash.test.ts`. Dzienniki lokalne `/tmp/ade-686b-all.log` i `/tmp/ade-686c-focus.log`. Studio w `cli` uruchomiło `cargo test --locked widgets::`, a w `ade` polecenie `cargo test --locked -p ade-tauri widgets::`. Logi w `/tmp/ade-663-ui/mob686cli.log` i `mob686rust.log`.

Wynik: Przeszło 30 testów przeglądarkowych, 13 jednostkowych klienta, 14 testów CLI i 25 hosta. Przeglądarka korzystała z lokalnej atrapy komputera. CLI i host przeszły osobne próby na rzeczywistych implementacjach.

- MOB-06. Nowa rozmowa użyła ostatniego projektu na danym komputerze. Symulacja zmiany widoczności i syntezatora mowy sprawdziła działanie w tle oraz pauzę po wyłączeniu tej opcji i przeładowaniu. Próba nie mierzy czasu odtwarzania na urządzeniu fizycznym. Dziennik usuwa treść błędów także ze starszych wpisów. Próba z niecytowaną treścią nie przeszła przed zmianą. Po poprawce objęto też odrzucenie obietnicy, upływ siedmiu dni i czyszczenie listy.
- MOB-07. CLI z funkcją `home_widgets` obsługuje odpowiedniki narzędzi T3 pod nazwami `WidgetSet`, `WidgetList` i `WidgetDelete`. Testy obejmują tworzenie, podmianę, listę, usuwanie i obsługiwane typy elementów. Karta w rozmowie pokazała listę bez możliwości odhaczania. Po dodaniu do Home zmiany offline dotarły do hosta. W próbie magazynu hosta po zmianie nazwy lub pozycji odrzucono nieaktualne operacje. Zastosowano wyłącznie pasujący wpis listy i licznik.

MOB-06 pozostaje do sprawdzenia: brakuje czytania w tle na fizycznym urządzeniu.
