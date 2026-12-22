# Filtr środowisk i powrót do projektu

Wiersze: BAR-05

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `e80aa2b5d29be220dedd19eccbb0c041316e2666aaa1c7152e09f52b8fc2b228`, programu `50fac61ab33cbb45b0c0dadd10db6673f77b256f36b23aaab66183b2507706ad`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Studio `/tmp/ade-663-ui/bar666env1.log`, Playwright `e2e/sidebar-rows.e2e.ts -g BAR-05`. Test używa metadanych dwóch maszyn testowych, bez połączenia z nimi.

Wynik: Test przeszedł w 7,5 s. Ukrycie jedynego środowiska projektu usunęło z listy sesję i szkic oraz ich wyniki wyszukiwania. Filtr wrócił do wszystkich projektów. Po restarcie nowa maszyna była widoczna, ukryta nadal odznaczona, a jej zaznaczenie przywróciło poprzedni zakres i obie pozycje.
