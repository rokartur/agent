# Przenoszenie rozmowy do Settled po ostatnim PR

Wiersze: BAR-35

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `e80aa2b5d29be220dedd19eccbb0c041316e2666aaa1c7152e09f52b8fc2b228`, programu `50fac61ab33cbb45b0c0dadd10db6673f77b256f36b23aaab66183b2507706ad`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Studio `/tmp/ade-663-ui/bar666q-check2.log`, Playwright `e2e/sidebar-sections.e2e.ts` z filtrem `BAR-35|BAR-36`. Lokalna atrapa gh zwracała MERGED, OPEN, CLOSED lub błąd odczytu. Vitest `src/sidebar-model.test.ts` sprawdził też oba ustawienia niezależnie.

Wynik: W pierwszym przebiegu BAR-35 przeszedł, a BAR-36 przekroczył limit przy zamykaniu aplikacji. W drugim przeszły wszystkie 3 próby w 8,5 s. Zestaw MERGED i CLOSED zamknął rozmowę mimo otwartego zgłoszenia. Przy włączonej ochronie bezczynnej sesji drugi otwarty albo niedostępny PR pozostawił ją w Active.
