# Ostrzeżenia o przeciążeniu komputera

Wiersze: BAR-68, BAR-70

Data: 2026-12-22

Rewizja: Studio, podpisany Usage559.app, SHA-256 ade-tauri dd93baa96d426c4125ec0484ea34c07e5d1a6b3ccbfc6fbe60314516a71c7924. Porównanie z T3 Code 3f4e5a218.

Test: Testy Rust na Studio w pressureTests559.log, 1186/1186 oraz po zmianach w doborze procesów loginTests559.log, 1190/1190 z uruchomionych, w tym diagnostics::pressure::tests. Zestaw Vitest na Studio obejmujący host-pressure-model, sidebar-model, sidebar-row, internationalization i linked-hosts-model, 146/146, TZ=Europe/Warsaw. Dodatkowo 34/34 testy linked-hosts-session, linked-hosts-call, linked-hosts-settings i sidebar-list. Kontrola typów TypeScript bez błędów. Playwright Chromium, e2e/host-pressure.pw.ts 1/1 na kontrolowanych próbkach w rzeczywistym komponencie. Playwright CEF na dwóch odrębnych profilach, e2e/linked-hosts.e2e.ts, próba „a link sends text” w bar559/temp/pressure2.log, 3/3 w zestawie.

Wynik: Komunikaty o pamięci, przestrzeni na dysku, zajętym CPU i oczekiwaniu na operacje dyskowe mają osobne wyciszenia dla każdego komputera. Po wyciszeniu pamięci pojawił się komunikat o dysku. Reakcja na nowy epizod zależy od wybranej opcji. Wyciszenie na godzinę obowiązuje także podczas nawrotu. „Do jutra” kończy się o 9 czasu lokalnego również przy zmianie czasu. Ponowne otwarcie zachowało wyciszenia. Brak czasu rozpoczęcia epizodu pozostawia tylko dwie opcje czasowe. Dostęp wyłącznie do odczytu pozwolił pobrać komunikaty bez procesów i sesji. Wyłączenie połączeń po drugiej stronie zatrzymało odczyt. Okno odpytuje powiązany komputer tylko przy otwartym widoku jego sesji, żeby nie przedłużać nieużywanych połączeń.

Zakres: Nie wywoływano niedoboru pamięci ani miejsca na dysku fizycznego komputera. Na Studio odczytano bieżące statystyki Linux PSI z kontenera Ubuntu 22.04 bez sieci. Wyodrębnione z aplikacji funkcje Rust psi i linux_pressure na macOS przetworzyły zapisane próbki CPU, pamięci i I/O z /proc oraz pamięci i I/O z cgroup v2 (bar559/temp/pressure-linux/psi.log). Klient nie wysyła żądań kończenia procesów na powiązanym komputerze.
