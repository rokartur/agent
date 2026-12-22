# Przeniesienie repozytorium i zmiana nazwy u odbiorcy

Wiersze: NET-05

Data: 2026-12-22

Rewizja: `31d2733ed9420ec71cd3ef7e9a9b3bc56bea3ecf` ze zmianami roboczymi. Studio, macOS. SHA-256 ade-tauri w Magic559.app `eda059876d66824550bc965f5ccab26bdd5a21001c161e83475cf002b040d7b4`, agent `200ad95ef4d6f7e7cb39aace0bc94e6d1f6c457b142201a39c2b25fb45f05cdc`.

Test: W ade/web uruchomiono `bunx playwright test e2e/environment-handoff.e2e.ts e2e/client-access.e2e.ts -g "NET-05|HOST-02:|new port and a removed address"`. Dzienniki Studio w `/tmp/ade-622-47a0/host559/temp/`. Pozostałe warunki przenoszenia opisują [próby przenoszenia](machine-transfer559.md) i [kontrakty CLI](cli-contracts.md#net-05).

Wynik: CEF 3/3 w net4.log. Przed poprawką zmiana nazwy widniała w lokalnym indeksie okna, ale nie znalazła się w zapisie odbiorcy (net1.log). Po poprawce ręczna zmiana nazwy z menu zdalnej rozmowy CLI aktualizuje dziennik odbiorcy oraz pasek boczny. Okno przyjęło przeniesienie na odrębny serwer CLI, podłączony przez lokalny przekaźnik testowy z symulowanym Tailscale. Porównano nazwę gałęzi peer-review, identyfikator nieopublikowanego commita, treść w indeksie, inną treść tego samego pliku na dysku, plik nowy i historię rozmowy. Plik .env.local pozostał u nadawcy. Użyto dwóch izolowanych katalogów na jednym Studio.

## Częściowe wyniki dla HOST-02, HOST-06 i HOST-07

Okno w sekcji Sharing & access po wyraźnym poleceniu pyta o nazwę MagicDNS tego komputera. Próba HOST-02 w net4.log potwierdziła wskazówkę dla wyłączonego Tailscale, dwa odczyty statusu bez listy innych maszyn i bez zmian sieci. Adres HTTPS trafił do listy dopiero po przycisku „Add address”. Klient nie włączył się sam. Drugi test potwierdził przyjęcie takiego adresu przez działający serwer, wycofanie i restart przy zmianie portu. W net-web.log przeszły 122/122 testy Vitest, w tym instrukcja instalacji przy braku Tailscale.

W Peers559.app przeszły dwie próby z e2e/environments.e2e.ts z lokalnym serwerem OpenSSH, testowym kluczem, dwoma odrębnymi katalogami, atrapami Tailscale i launchctl oraz prawdziwym agent serve --tailnet (net3.log). Potwierdzono wybór aliasu SSH, odrzucenie i przyjęcie klucza, odmowę po jego zmianie, sprawdzenie hosta, uruchomienie i wyłączenie odbierania sesji. Dodatkowy test HOST-07 (net2.log) wykorzystał podstawiony program ssh i rzeczywisty mechanizm askpass. Użytkownik odmówił podania drugiego składnika i powtórzył próbę. Pola były puste, oba składniki pozostały poza dziennikiem zdarzeń zadania.

W host-service.log przeszło 10/10 testów CLI service::tests::. W magicTests559.log przeszło 1093/1093 testów Tauri, w tym odrzucenie nieobsługiwanej platformy przez skrypt przed próbą pobrania i akceptacja wyłącznie poprawnej lokalnej nazwy MagicDNS. Warianty FreeBSD x86_64, Linux riscv64 i Darwin z nieznaną architekturą korzystały z testowych poleceń uname i curl.

Zgodnie z ADR 0002 i 0009 właściciel nadal sam uruchamia trasę Tailscale Serve albo SSH do lokalnego serwera klienta. Próby nie obejmują automatycznego wystawienia HTTPS, instalacji środowiska T3 w ~/.t3/runtime, automatycznego przekierowania portu, wymuszenia ControlMaster ani przejęcia katalogu przez desktop po serwerze SSH.
