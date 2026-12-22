# Akcje projektu i przenoszenie wątku do Settled

Wiersze: PRJ-14, PRJ-15

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2. Studio na macOS, Settle559.app z SHA-256 ade-tauri `3e978ff8f4658fec0498423a59d8555404ecce11488847d3b70f891a0a2c5b4f`.

Test: Playwright ade/web/e2e/project-actions.e2e.ts 5/5, /tmp/ade-622-47a0/diff17/pj27.log. TypeScript i oxlint bez błędów. Testy Rust na Studio grokTestsE559-core.log 316 zaliczonych, 5 pominiętych, 132 poza filtrem.

Wynik: na tym zestawie oba wiersze potwierdzone dla lokalnego ADE na macOS.

1. Zapis i odczyt przez IPC potwierdziły pierwszeństwo ustawienia projektu, następnie środowiska i t3.json. Pusta lista wyłącza odziedziczone akcje. Powtórzone ID i 51 pozycji nie nadpisują ustawień. Rust sprawdził również warunek Full access dla uprzednio zatwierdzonego runOnWorktreeCreate i wybór trybu czekania.
2. Skrót script.stable-id.run, paleta oraz szczegóły otworzyły ten sam dialog. Anulowanie nie utworzyło pliku. Zatwierdzenie uruchomiło komendę w terminalu i otworzyło adres lokalnego serwera. Na Switch559 nakładka szczegółów wstrzymywała załadowanie strony. Na Settle559 znika po wyborze akcji.
3. Po przeniesieniu sesji do Settled zamyka się terminal oznaczony stopOnSettle. Trzy zatwierdzone komendy wykonały się po kolei w osobnym worktree. Po sukcesie terminal zadania zniknął. Po kodzie 4 drugi skrypt nie zatrzymał ostatniego, a użytkownik zachował terminal z komunikatem błędu i końcem dziennika. Widok tego dziennika nie uruchamia powłoki ani nie zapisuje historii xterm.
4. Odmowa przed przeniesieniem sesji i pominięcie głównego checkoutu potwierdzone przez IPC. Rust dodatkowo sprawdził podfolder głównego checkoutu i pominięcie niezatwierdzonej komendy. Automatycznego przenoszenia po upływie czasu nie testowano osobno.
