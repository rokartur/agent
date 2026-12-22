# Izolacja przeglądarki i strony lokalnej

Wiersze: WEB-16
Data: 2026-12-22
Rewizja: Studio macOS ARM64, drzewo robocze 31d2733e, OffersApp559, SHA-256 ade-tauri bd5a4cd46e470498de9a6ae28396c40e1a0c5e007e06b55b28c958a4675d1acb.
Test: bun run e2e w ade/web, scenariusze „the page stays” z browser.e2e.ts, oba z local-page.e2e.ts i „profiles keep” z browser-web.e2e.ts. Dzienniki Studio /tmp/ade-622-47a0/chat559/{micro559,local559,profilebrowser559}/log.
Wynik: Cztery wskazane przypadki przeszły. Osobny scenariusz odzyskania procesu z tej samej serii nie przeszedł za pierwszym razem, przeszedł w crashB559. Nie wliczono go do dowodu izolacji.

Zwykła strona HTTP i lokalny dokument z serwera local_page nie mogą wykonać polecenia version przez IPC. Kamera, mikrofon, geolokalizacja i powiadomienia nie uzyskały uprawnień. Okno zgłosiło odmowę pobrania, a plik nie pojawił się w Downloads. Sprawdzono odmowę otwarcia originu aplikacji i schematu javascript. Dwa profile miały niezależne cookies. Dokument lokalny otwiera CSS, obraz i odsyłacz w obrębie katalogu, a po zamknięciu jego adres wygasa. Test objął też brak dostępu do plików ukrytych i nadrzędnego katalogu.

WEB-04 pozostaje otwarte. Po zakończeniu procesu renderującego poprzednia nawigacja nie jest już oczekująca. Test Rust `late_failure_after_renderer_termination_preserves_recovery` i dwa scenariusze na AutomationApp559 przeszły na Studio (`/tmp/ade-622-47a0/chat559/crashC559/log`, 2/2). Nie potwierdzono transmisji obrazu do drugiej maszyny.

Powtórka 2026-12-22 na Studio, OverlayFix559.app, SHA-256 c1a51a5b23b523da483633626d4805c9c48a4a8cec1ac130d6be2ebabb18984a. W viewportC559 po zmianie urządzenia lista opcji pozostawała w DOM bez prostokąta. Zmiana widoczności nie wywoływała obserwatora węzłów i karta pozostawała ukryta w trzech próbach. Obserwacja rozmiaru nakładek przywraca stronę po zakończeniu animacji. Koniec ładowania zamyka oczekującą nawigację, aby późny błąd procesu nie zasłonił informacji o awarii. Test Rust a_finished_page_cannot_become_unreachable_while_its_renderer_exits oraz pozostałe wybrane testy Tauri przeszły (overlayTests559.log, 1217/1217). Scenariusze WEB-03 i WEB-06 przeszły po trzy razy (chat559/viewportD559/log, 6/6), a następnie razem z testami kart, przeglądarki i urządzeń (chat559/devC559/log, 25/25). Za każdym razem trzy awarie pozwoliły kontynuować bez ingerencji, a czwarta wymagała ręcznego odświeżenia.
