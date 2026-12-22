# Konserwacja dostawców

Wiersze: AGT-30

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. Maint559.app, SHA-256 04b21f62d30afa4a96a03d8bb4e74e1207dc04afdc5dd9625de1a36ed141d434.

Test: `bun run e2e e2e/provider-maintenance.e2e.ts --workers=1 --timeout=42000` i test Rust `maintenance_respects_confirmation_and_schedule`. Fikcyjny npm i dwa pliki wykonywalne z globalnymi dowiązaniami w izolowanym HOME, trzeci poza katalogiem pakietów. Bez połączeń z rejestrem i bez zmian instalacji na urządzeniu.

Wynik: 1/1 w 10,1 s. Wyłączenie sprawdzeń blokuje akcje, zarządzanie automatyczne wymaga potwierdzenia, pomija nowe wydanie, po dobie uwzględnia dwa starsze pakiety. Obie symulowane porażki wstrzymują kolejne ponowienie. Anulowanie Update now zachowuje stan, potwierdzenie Update all instaluje i sprawdza oba manifesty. Rust potwierdził granicę 24 h i maksymalnie jedno ponowienie po kolejnej dobie.

Ograniczenia: automatyzacja obejmuje obsługiwane globalne instalacje npm z dowiązaniami na tym urządzeniu, z aktywnym profilem pracy w tle. Homebrew, mise, inne menedżery, zdalne środowiska i pliki niestandardowe wymagają oddzielnej obsługi. Wyłączenie sprawdzeń obejmuje odświeżanie katalogu modeli w panelu dostawców. Nie aktualizowano rzeczywistych instalacji użytkownika.

Ponowna próba: Studio, Gateway559.app, SHA-256 `b8b3a8e9a9feb6674ef0b026bb73197afb4acf779a97797fad7baa2154fd8ba9`. W `/tmp/ade-622-47a0/chat559/pendingMaintE559/log` przeszły 2/2 próby obsługi zgód. W `chat559/pendingMaintF559/log` rozszerzony scenariusz AGT-30 przeszedł w 7,4 s. Przed odpowiedzią na żądanie ACP subagenta automatyczna kontrola zwróciła pustą listę, a ręczna aktualizacja zgłosiła blokadę. Żadna nie wywołała instalacji. Po odrzuceniu żądania zadziałały Update all oraz osobny Update now dla jednego pakietu. Zmiana interwału na 15 minut zapisała 900 sekund. Wyłączenie kontroli wyłączyło automat i zablokowało dalsze próby. W providers.rs odświeżanie rejestru modeli korzysta z tego samego warunku maintenance::checks.
