# Lista klientów i odwoływanie dostępu

Wiersze: HOST-04
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, Studio macOS ARM64, Auth559.app SHA-256 f007835ac187e9d1a4af944a36b5a5ad5ee23044dc9ea9bbc7a497907c5bb34b.
Test: `bun run e2e e2e/client-access.e2e.ts` z izolowanym profilem. Dziennik na Studio w `/tmp/ade-622-47a0/chat559/clientsB559/log`.
Wynik: 6/6. Lista oczekujących połączeń zwróciła metadane bez kodu. Odwołanie unieważniło oczekujący link. Dla aktywnego klienta sprawdzono odmowę z procesu ze zmiennymi SSH, odwołanie lokalne, zamknięcie strumienia i odmowę kolejnych żądań.

Na Unixie w katalogu zawierającym plik wykonywalny działającego okna użyj `./ade-tauri auth pairing list` lub `./ade-tauri auth session list`. Zamiast `list` podaj `revoke ID` z identyfikatorem z listy. Polecenia korzystają z lokalnego gniazda działającego okna i jego profilu. Na Windows dostępem zarządza się z ustawień. Wydawanie nowych kodów pozostaje w oknie. Test dotyczył klientów na tym samym komputerze.
