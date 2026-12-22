# Tryb klienta zdalnego i zmiana portu

Wiersze: HOST-01

Data: 2026-12-22

Rewizja: Studio, podpisany Generators559.app, SHA-256 ade-tauri 1cf0cf593aa6d642ce436c2043d7fe2200890adef0bc82cfb50049b5aa242572.

Test: Testy Rust genTests559.log 1179/1179, w tym remote_only_blocks_local_start_and_listener_without_changing_the_cli i environment_bindings_match_the_rust_types. Vitest 70/70 (host559/temp/remote-unit.log), TypeScript bez błędów. Playwright CEF na profilach testowych, e2e/environments.e2e.ts 7/7 (host559/temp/remote6.log, 52,7 s). Osobno trzy powtórzenia scenariusza z niedostępnym hostem (host559/temp/remote5.log 3/3). Osobna próba Client Access w client-access.e2e.ts na Tracker559.app (host559/temp/pair1.log, 8/8).

Wynik: Włączanie „Remote only” wymaga wyłączonego serwera dostępu klienta i braku lokalnego listenera sesji. Na dwóch izolowanych profilach Studio z symulacją tailnetu i prawdziwym procesem CLI po stronie zdalnej bieżąca sesja pozostała otwarta. Przy identycznej wadze wybór automatyczny zwrócił localhost z drugiego profilu i nie rozważał komputera lokalnego. W oknie wyboru urządzenie lokalne było wyłączone. Wybranie drugiego hosta utworzyło sesję z poleceniem agent serve --on localhost. Gdy host jest niedostępny, desktop odmawia wyboru lokalnego, utworzenia lokalnej sesji Agent, worktree i rozmowy na gałęzi. Zmiana trybu nie przekierowuje treści ani nie zmienia ustawień CLI. Wyłączenie trybu przywraca lokalne uruchamianie. Uruchomione wcześniej sesje i polecenia poza aplikacją pozostają pod kontrolą właściciela.

Pierwsza próba z domyślnym portem wykryła dostępną usługę i aplikacja odmówiła zmiany trybu. Końcowy test używa wyłącznie symulacji Tailscale i własnego portu. W każdym powtórzeniu tryb przełączono cztery razy równolegle z odświeżaniem listy. Po każdej zmianie zapis na dysku i odczyt przez IPC były zgodne.

W ramach ADR 0002 i 0009 odsłuch Client Access pozostaje na 127.0.0.1. Zmiana portu wymaga potwierdzenia ostrzegającego o restarcie i rozłączeniach. Trasy zewnętrzne pozostają ręczne. Brakuje dosłownego odpowiednika --lan z bezpośrednim nasłuchem na interfejsie LAN. Próba nie obejmuje urządzeń poza Studio.
