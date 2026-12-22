# Wybór wysiłku i zgoda na Ultracode

Wiersze: DYN-10, PKEY-07
Data: 2026-12-21
Rewizja: Studio, Next622.app SHA-256 `115467e5d798552193d71ce1e4c74c8ab1ff3930763ac89469885c635ec725d8`, CLI `1976e1c63ea125692409ff4926a784308a739c1928e4aa6d61b6ed2e7acb0dc1`.
Test: `ade/web/e2e/serve-controls.e2e.ts`, Playwright przez CDP, rzeczywisty proces CLI i testowy serwer modelu.
Wynik: Obie próby przeszły. Log Studio `/tmp/ade-622-47a0/checknext.log` zawiera również sześć udanych prób wyglądu i obsługi zatwierdzeń oraz hasła.

Test sprawdza treść żądania modelu przy samodzielnym słowie Ultracode, fragmencie innego słowa i po włączeniu przełącznika. W panelu /effort sprawdza fokus, strzałki, HJKL, cyfry 1 i 2, Tab, wycofanie zmian przez Escape i zatwierdzenie przez S. Po ponownym otwarciu przez /thinking sprawdza wyłączenie Ultracode, Enter dla max i wynik /thinking status. Po obu zmianach sesyjnych porównuje zawartość pliku ustawień z oryginałem. Osobno sprawdza odrzucenie nieznanego poziomu. Testy CLI obejmują zapis zwykłego poziomu oraz odmowę zmiany przez proces obsługujący sesję.
