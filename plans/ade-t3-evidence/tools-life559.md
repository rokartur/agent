# Lista zadań i odczyt procesu w tle

Wiersze: TOOL-07, TOOL-15
Data: 2026-12-22
Rewizja: Studio macOS ARM64, agent 0.1.142 SHA-256 baf3366b5f7c090a765390f5fcf4a89078e75ad51e634a3d053956f82662be3f. TodoApp559.app 1c8f285a2f2704e6bfcf4ef0b2d3cb3c9a1bc42c11235711ce96d7ebf7a07667 i IdleApp559.app bd13811438b2e7a80adbd3c9ececcaf628977dfb45aa5fcb2e1d6bb6fea40f6d.
Test: e2e/serve-panels.e2e.ts z filtrami „todos changes|todos saves” i TOOL-15. Logi /tmp/ade-622-47a0/chat559/{todoA559,toolstA559}/log, limitcli559/window.log i toolscli559/window.log.
Wynik: 2/2 i 1/1 w oknie. W pierwszej serii CLI 42/42, w szerszej serii 267 zaliczonych, jeden pominięty test Video wymagający modelu mowy.

- Pod kontrolą lokalnego modelu utworzono dwie pozycje. Zwijana lista nad edytorem i /todos pokazały ten sam stan. Po edycji statusu i usunięciu jednego wiersza licznik zmienił się z 0/2 na 0/1 i pozostał właściwy wiersz. Ponowne otwarcie sprawdziło trwałość edycji. Test Rust transitions_follow_rpiv_todo_rules sprawdził również zachowanie śladu usuniętej pozycji, wyczyszczenie listy i numerację następnych zadań.
- Po potwierdzeniu Bash uruchomiono tymczasowy proces. TaskOutput bez identyfikatora zwrócił aktywne zadanie z pid i rozmiarami wyjść. Krótkie oczekiwanie 100 ms zwróciło stan running. Po sygnale wysłanym przez plik kolejne oczekiwanie odebrało exit 0 oraz końcówki stdout i stderr.
