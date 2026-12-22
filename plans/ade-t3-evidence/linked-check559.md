# Mapa, zgoda na połączenie i dostęp do pull requestów

Wiersze: HOST-10, HOST-11, HOST-16
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Muse559c.app SHA-256 46c3d83f72c7f95cab5563ae273d74bad5d7789ff8a49881b4ce84cd616aeb81, Notes559.app 79ed03a2f4a675498ee42bdfc38b65c6af9c35f5a59e72cd6f1a0d1cd3db3b70.
Test: bun run e2e e2e/linked-hosts.e2e.ts, bun run test, cargo test -p ade-tauri --bin ade-tauri --locked z filtrem linked_hosts:: i pakietami powiązanymi. Dzienniki Studio /tmp/ade-622-47a0/chat559/linksB559/log, chat559/linksD559/log, childrenWeb559.log i ownershipTests559.log.
Wynik: 2/2 CEF i dodatkowy przebieg ze sterowaniem mapą 1/1. Web 2739/2739 i Tauri 1065/1065.

W dwóch oknach na oddzielnych katalogach domowych, połączonych przez lokalny interfejs sieciowy, sprawdzono nazwę i ikonę, połączenie kodem, sesję do odczytu, niedostępne Connect to interact dla ograniczonego dostępu, odwołanie i zapomnienie hosta. Tekst z drugiego komputera nie wykonał się jako HTML. Kod ani klucz nie pojawiły się w trwałym widoku. Wyszukiwanie i Enter przeniosły fokus, przesunięcie, zoom i dopasowanie zmieniły obszar mapy, Shift z przeciągnięciem zaznaczył komputer, spacja go odznaczyła. Przeciągnięcie plusa na komputer otworzyło dialog z jego adresem. Testy linked-hosts-model i linked-hosts-map obejmują strzałki, grubość linii i stan pusty. Wcześniejsza próba zgłosiła kontrast 4,39 dla List. Po zmianie koloru axe nie zgłasza naruszeń.

Testy linked-hosts-request-gate oraz linked-hosts-views obejmują przypisanie karty do sesji i odpowiedź użytkownika. Rust sprawdza górną granicę uprawnień każdej kombinacji sesji i linku. Test pull_requests_are_shared_only_when_both_computers_allow_it używa lokalnego serwera testowego. Sprawdza oddzielne zgody obu stron na odczyt i działanie, odmowę ponowienia CI w trybie odczytu i odmowę zmian w cudzej sesji. Obsługa żądań korzysta z uprawnień hosta, bez wysyłania jego danych logowania na drugi komputer. Nie wykonywano rzeczywistych zmian PR.
