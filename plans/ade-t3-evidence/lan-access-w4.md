# Dostęp klientów przez sieć lokalną („Network access”)

## HOST-01

Wiersz: HOST-01, część `Network access` (`t3 serve --lan`, `t3 up --lan`). Drugą część wiersza, `Local environment`, opisuje [remote-only559.md](remote-only559.md).

Data: 2026-12-23

Rewizja: gałąź `ade-w4-lan`, commity `68cc5274` (kod i testy) i `e034d7a9` (tylko pomocnik testu Rust). Podpisana paczka debug, macOS 27.3.1 arm64 (MacBook), program `ade-tauri` SHA-256 `b4cc540bc38aac404f20364fd4a9ee20d0d93169f684dd729f276a3762ab8920`. Paczkę zbudowano z drzewa roboczego przed commitem; od tego czasu poza dokumentacją zmieniły się tylko pliki testów.

Wynik: spełnione na macOS arm64, razem z przypadkiem brzegowym. Drugiego fizycznego urządzenia w sieci nie użyto, a na Linuksie i Windows nic nie uruchomiono.

Test: [`client-access.e2e.ts`](../../ade/web/e2e/client-access.e2e.ts) (dwa testy `HOST-01`), [`managed-policy.e2e.ts`](../../ade/web/e2e/managed-policy.e2e.ts), testy Rust `client_access::network`, `client_access::address` i `client_access::model` w `ade-tauri`, [`client-access-model.test.ts`](../../ade/web/src/client-access-model.test.ts), [`client-access-views.test.tsx`](../../ade/web/src/client-access-views.test.tsx).

Decyzję właściciela z 2026-12-22, zasady i koszt opisuje zmieniony [ADR 0009](../../docs/adr/0009-client-access.md), a użycie [`docs/desktop.md`](../../docs/desktop.md).

### Kroki i to, co pokazały

Kroki 1–6 wykonał Playwright w oknie zbudowanej aplikacji, w izolowanym HOME, na prawdziwym adresie prywatnym tego komputera (`192.168.0.83`, `en0`).

1. Domyślnie wyłączone. Przy wyłączonym dostępie klientów przełącznik „Network access” jest nieaktywny. Po włączeniu dostępu klientów nadal jest wyłączony, a port nie odpowiada na żadnym adresie sieciowym komputera.
2. Pytanie przed zmianą (przypadek brzegowy). Przy podłączonym urządzeniu okno „Turn on network access?” podaje port, adres i interfejs, mówi „Every device on the same network can then reach the port”, „It is plain HTTP. Others on the network can read what passes” i „The server restarts. 1 connected device disconnects now.”. Po „Cancel” port zostaje zamknięty, a strumień urządzenia otwarty. Po „Turn on” strumień kończy się zdarzeniem `bye` z powodem `stopped`.
3. Co odpowiada w sieci. Pod własnym adresem serwer odpowiada, a bez parowania wywołanie dostaje 401. `Host` z obcą nazwą, `127.0.0.1` i `localhost` dostają na tym adresie 421, obcy `Origin` 403. Pozostałe adresy komputera (VPN `10.125.4.2`, tailnet `100.97.64.54`, sieć maszyn wirtualnych `192.168.64.1`) nie nasłuchują.
4. Parowanie. Właściciel tworzy link dla adresu sieciowego. Osobny Chromium z profilem Pixel 7 otwiera go, pokazuje ostrzeżenie o odczycie przez innych, paruje się i widzi sesję. Ciasteczko jest `HttpOnly` i `SameSite=Strict`, bez `Secure`. Ten sam token użyty na `127.0.0.1` dostaje 403, a token sparowany na `127.0.0.1` dostaje 403 w sieci. Link do terminala dla adresu sieciowego jest odrzucany z informacją o HTTPS.
5. Wyłączenie. Okno mówi, że serwer wraca na ten komputer i kto się rozłączy. Po kliknięciu port w sieci jest zamknięty, strumień zakończony, a urządzenie sparowane na `127.0.0.1` działa dalej.
6. Inna sieć. Z zapisaną zgodą dla sieci `10.255.254.0/24`, w której komputera nie ma, port w sieci jest zamknięty, a strona mówi dlaczego. Zgody dla nieobecnej sieci nie da się dodać z góry. Po „Allow this network” port się otwiera. Wyłączenie i ponowne włączenie dostępu klientów otwiera tylko `127.0.0.1`.
7. Polityka organizacji. Polityka z `clients` bez `remote` odrzuca `client_access_set_networks` z nazwą organizacji (Playwright). Włączona wcześniej zgoda znika, a urządzenia sparowane w sieci są odwoływane (test Rust).
8. Zmiana adresu, zajęty port i zgadywanie (testy Rust, z podstawioną listą adresów). Nowy adres w dozwolonej sieci dostaje nasłuch, stary go traci, niedozwolona sieć nie dostaje go nigdy. Zajęty port jest pokazany jako problem i przejęty po zwolnieniu. Wyczerpanie prób kodu w sieci nie blokuje parowania na `127.0.0.1`.
9. Zamykanie w trakcie (test Rust). Żądanie, którego nagłówek dochodzi po wyłączeniu, dostaje 421. Załącznik wysłany do połowy nie jest zapisywany. Czekający link do zamkniętego adresu jest anulowany.
10. Co zostaje odrzucone w sieci (test Rust): parowanie terminala, `/mcp` i logowanie aplikacji zewnętrznych, połączone komputery.
11. Adresy (testy Rust). Pod uwagę brane są tylko prywatne adresy IPv4 poza tunelami. Połączenia spoza podsieci danego adresu są odrzucane.

### Wyniki uruchomień

- `client-access.e2e.ts`: pierwsze uruchomienie 9 z 10. Test oczekiwał dokładnie jednego rozłączanego urządzenia, a serwer liczył jeszcze telefon, który właśnie zniknął: zauważa to dopiero przy następnym pingu. Tak samo działa to na `127.0.0.1`. Poprawiono oczekiwanie w teście, drugie uruchomienie 10 z 10.
- `managed-policy.e2e.ts` 5 z 5, `phones-hidden.e2e.ts` 1 z 1.
- `external-mcp.e2e.ts` i `environments.e2e.ts`: pierwsze uruchomienie bez zbudowanego CLI miało 5 niepowodzeń. Cztery to „Missing CLI”, piąte to PKEY-17, w którym na liście brakowało komputera `localhost`. Z CLI: 23 z 23, 2 pominięte (Windows oraz komputer bez Tailscale; tu jest zainstalowany); PKEY-17 dodatkowo 4 z 4.
- Web: vitest 3043 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Rust na `e034d7a9`: `cargo fmt --check` i `clippy --workspace --all-targets -D warnings` czyste, `cargo test --workspace`: 270, 570 i 1867 testów przeszło, 10 pominiętych.
- Pierwsze pełne uruchomienie, na `68cc5274`, miało jedno niepowodzenie: `a_real_private_address_answers_beside_127_0_0_1_and_no_other_does`, bo zapytanie na prawdziwy adres nie dostało odpowiedzi. Przyczyny nie ustalono: pomocnik testu ją ukrywał i czekał na połączenie tylko 2 s. Teraz podaje błąd i czeka 10 s. Niepowodzenie nie wróciło w 6 pełnych uruchomieniach, 9 kolejnych po trzy naraz i 37 uruchomieniach samych testów `client_access::network`. W tych dziewięciu padały inne testy: nagrywania, bo skrypt uruchamiał je w tle z ignorowanym SIGINT, i raz `forge::watch`, przez limit czasu.
- Kod tylko dla Windows (odczyt adresów przez `sysinfo` i pętla przyjmowania połączeń) przechodzi `cargo check` dla `x86_64-pc-windows-gnu` w małym osobnym crate.

### Czego nie sprawdzono

- Drugiego fizycznego urządzenia. Telefon był przeglądarką na tym samym komputerze, więc ruch nie przeszedł przez Wi-Fi ani przez zaporę.
- Zapory macOS. Jest na tym komputerze włączona i połączenia z niego samego przepuszcza. Czy zapyta o zgodę przy pierwszym połączeniu z innego urządzenia, nie wiadomo. `docs/desktop.md` każe ją sprawdzić, gdy strona się nie otwiera.
- Prawdziwej zmiany Wi-Fi i nowej dzierżawy adresu. Sprawdza to test z podstawioną listą adresów i zapisana zgoda dla innej sieci.
- Komputera z samym adresem publicznym: tylko reguła filtrowania adresów w testach Rust.
- Linuksa i Windows w uruchomionej aplikacji. Na Windows tunel VPN z prywatnym adresem nie jest odróżniany od sieci lokalnej; właściciel widzi nazwę interfejsu przed zgodą.
- Odpowiednika flagi `--lan` w wierszu poleceń. Nie ma go celowo: zgodę daje właściciel w oknie aplikacji.
