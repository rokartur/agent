# Dostęp klientów przez sieć lokalną („Network access”)

## HOST-01

Wiersz: HOST-01, część `Network access` (`t3 serve --lan`, `t3 up --lan`). Drugą część wiersza, `Local environment`, opisuje [remote-only559.md](remote-only559.md).

Data: 2026-12-23

Rewizja: gałąź `ade-w4-lan`, commit `fff8359f` (poprawki po przeglądzie kodu z `68cc5274`). Podpisana paczka debug, macOS 27.3.1 arm64 (MacBook), program `ade-tauri` SHA-256 `d04ff9b9a896520a0d24fd0e813b05f157b724b7b82054f3f51bdfa5d4716c97`. Od zbudowania paczki zmienił się w kodzie tylko jeden wiersz testu Rust.

Wynik: spełnione na macOS arm64, razem z przypadkiem brzegowym. Drugiego fizycznego urządzenia w sieci nie użyto, a na Linuksie i Windows nic nie uruchomiono.

Test: [`client-access.e2e.ts`](../../ade/web/e2e/client-access.e2e.ts) (dwa testy `HOST-01`), [`managed-policy.e2e.ts`](../../ade/web/e2e/managed-policy.e2e.ts), testy Rust `client_access::{network,interfaces,address,model,server}` w `ade-tauri`, [`client-access-model.test.ts`](../../ade/web/src/client-access-model.test.ts), [`client-access-views.test.tsx`](../../ade/web/src/client-access-views.test.tsx).

Decyzję właściciela z 2026-12-22, zasady i koszt opisuje zmieniony [ADR 0009](../../docs/adr/0009-client-access.md), a użycie [`docs/desktop.md`](../../docs/desktop.md).

### Kroki i to, co pokazały

Kroki 1–6 wykonał Playwright w oknie zbudowanej aplikacji, w izolowanym HOME, na prawdziwym adresie prywatnym tego komputera (`192.168.0.83`, `en0`).

1. Domyślnie wyłączone. Przy wyłączonym dostępie klientów przełącznik „Network access” jest nieaktywny. Po włączeniu dostępu klientów nadal jest wyłączony, a port nie odpowiada na żadnym adresie sieciowym komputera.
2. Pytanie przed zmianą (przypadek brzegowy). Przy podłączonym urządzeniu okno „Turn on network access?” wymienia sieci komputera do wyboru. Zaznaczona jest tylko jedyna sieć na sprzęcie komputera (`en0`), a `bridge100` ma opis, że zrobił ją program. Bez zaznaczenia przycisk „Turn on” jest nieaktywny. Okno podaje port, adres i interfejs, mówi „Every device on the same network can then reach the port”, „It is plain HTTP. Others on the network can read what passes” i „The server restarts. 1 connected device disconnects now.”. Po „Cancel” port zostaje zamknięty, a strumień urządzenia otwarty. Po „Turn on” strumień kończy się zdarzeniem `bye` z powodem `stopped`.
3. Co odpowiada w sieci. Pod własnym adresem serwer odpowiada, a bez parowania wywołanie dostaje 401. `Host` z obcą nazwą, `127.0.0.1` i `localhost` dostają na tym adresie 421, obcy `Origin` 403. Pozostałe adresy komputera (VPN `10.125.4.2`, tailnet `100.97.64.54`, sieć maszyn wirtualnych `192.168.64.1`) nie nasłuchują.
4. Parowanie. Właściciel tworzy link dla adresu sieciowego. Osobny Chromium z profilem Pixel 7 otwiera go, pokazuje ostrzeżenie o odczycie przez innych, paruje się i widzi sesję. Ciasteczko jest `HttpOnly` i `SameSite=Strict`, bez `Secure`. Kod z tego linku użyty na `127.0.0.1` dostaje 403 i nadal działa w sieci. Token z sieci użyty na `127.0.0.1` dostaje 403, a token sparowany na `127.0.0.1` dostaje 403 w sieci. Link do terminala dla adresu sieciowego jest odrzucany z informacją o HTTPS.
5. Wyłączenie. Okno mówi, że serwer wraca na ten komputer i kto się rozłączy. Po kliknięciu port w sieci jest zamknięty, strumień zakończony, a urządzenie sparowane na `127.0.0.1` działa dalej.
6. Inna sieć o tym samym zakresie. Zapisana zgoda dotyczy zakresu, w którym komputer jest teraz, ale z innym routerem, jak w kawiarni. Port w sieci jest zamknięty, a strona mówi dlaczego. Zgody dla nieobecnej sieci nie da się dodać z góry. Po „Allow this network” port się otwiera. Wyłączenie i ponowne włączenie dostępu klientów otwiera tylko `127.0.0.1`.
7. Polityka organizacji. Polityka z `clients` bez `remote` odrzuca `client_access_set_networks` z nazwą organizacji (Playwright). Włączona wcześniej zgoda znika, a urządzenia sparowane w sieci są odwoływane (test Rust).
8. Zmiana adresu i sieci, zajęty port i zgadywanie (testy Rust, z podstawioną listą adresów). Po zmianie adresu na `127.0.0.2` w dozwolonej sieci stary adres traci nasłuch, a program próbuje objąć nowy. Na macOS ten adres nie istnieje, więc test sprawdza tu komunikat o nieudanym nasłuchu na nowym adresie; samo otwarcie sprawdza tylko tam, gdzie adres jest. Ten sam adres i zakres za innym routerem zamyka port od razu, anuluje czekający link i kończy strumienie. Nieznany przez chwilę router niczego nie zamyka, dłużej niż 12 odczytów (minuta) zamyka. Zajęty port jest pokazany jako problem i przejęty po zwolnieniu, a nieudane włączenie nie rozłącza nikogo. Każdy nasłuch ma własny licznik błędnych kodów: zgadywanie w jednej sieci nie blokuje parowania w drugiej ani na `127.0.0.1`.
9. Zamykanie w trakcie (test Rust). Żądanie, którego nagłówek dochodzi po wyłączeniu, dostaje 421. Załącznik wysłany do połowy nie jest zapisywany. Czekający link do zamkniętego adresu jest anulowany.
10. Co zostaje odrzucone w sieci (test Rust): parowanie terminala, `/mcp` i logowanie aplikacji zewnętrznych, połączone komputery.
11. Dwie dozwolone sieci (test Rust). Token i kod z jednej dostają 403 w drugiej, choć zakres i adres są te same. Po powrocie do pierwszej token znów działa.
12. Adresy (testy Rust). Filtr dostaje podstawioną listę i odrzuca adres publiczny, 169.254, 100.64, loopback oraz pojedynczy host. Połączenia spoza zakresu danego adresu są odrzucane. Nie dotyczy to routera, który wpisuje własny adres w miejsce nadawcy.
13. Adres, który zniknął (test Rust). Nasłuch, do którego nie da się połączyć, kończy się sam i zwalnia port.

Każdą z jedenastu poprawianych reguł cofnięto na próbę w kodzie: za każdym razem padał test, który jej pilnuje.

### Wyniki uruchomień

- `client-access.e2e.ts` 10 z 10, `managed-policy.e2e.ts` 5 z 5, `phones-hidden.e2e.ts` 1 z 1.
- `external-mcp.e2e.ts` i `environments.e2e.ts`: 21 przeszło, 2 pominięto, 2 padły. Pierwszy to test drugiego komputera w symulowanym tailnecie: pole `blocked` przeniesienia sesji było puste zamiast „Send a message first”. Drugi to EXT-06: aplikacja nie zamknęła się w limicie czasu testu. Przyczyny nie ustalono. Powtórzone po trzy razy na tej samej paczce przeszły 6 z 6.
- Web: vitest 3045 (2 pominięte), `tsc`, oxlint i oxfmt czyste.
- Rust: `cargo fmt --check` i `clippy --workspace --all-targets -D warnings` czyste, `cargo test --workspace`: 270, 570 i 1877 testów przeszło, 10 pominiętych.
- Kod tylko dla Windows (odczyt adresów i routera, oczekiwanie na połączenie) przechodzi `cargo clippy` dla `x86_64-pc-windows-gnu` w małym osobnym crate. Kod tylko dla Linuksa skompilowano tak samo na macOS, po podmianie nazwy systemu.

Wcześniej, na `68cc5274`, test `a_real_private_address_answers_beside_127_0_0_1_and_no_other_does` padł raz, bo zapytanie na prawdziwy adres nie dostało odpowiedzi. Na Studio pada zawsze (2026-12-24): zapora macOS wstrzymuje połączenie z każdym nowo zbudowanym programem testowym, dopóki ktoś nie odpowie w jej oknie. Dziennik `socketfilterfw` pokazuje wtedy „Enqueuing new inbound flow”. Tak samo mogło być za pierwszym razem. Ten test jest teraz `#[ignore]` i biegnie w `tauri.yml` z `--ignored`.

### Czego nie sprawdzono

- Drugiego fizycznego urządzenia. Telefon był przeglądarką na tym samym komputerze, więc ruch nie przeszedł przez Wi-Fi ani przez zaporę.
- Zapory macOS. Jest na tym komputerze włączona i połączenia z niego samego przepuszcza. Czy zapyta o zgodę przy pierwszym połączeniu z innego urządzenia, nie wiadomo. `docs/desktop.md` każe ją sprawdzić, gdy strona się nie otwiera.
- Prawdziwej zmiany Wi-Fi i nowej dzierżawy adresu. Sprawdza to test z podstawioną listą adresów i zapisana zgoda dla sieci z innym routerem.
- Komputera z samym adresem publicznym: tylko filtr adresów na podstawionej liście w teście Rust.
- Linuksa i Windows w uruchomionej aplikacji, w tym zamknięcia nasłuchu na Windows po odejściu z sieci i rozpoznania adapterów VPN według typu. Test „adres, który zniknął” używa tej samej pętli, ale uruchomiono go tylko na macOS.
- VPN-u, który udaje kartę sieciową (ZeroTier, OpenVPN tap). Rozpoznaje go nazwa interfejsu na macOS, brak urządzenia w `/sys` na Linuksie i brak sprzętu za adapterem na Windows. Taka sieć nie jest zaznaczona z góry, ale właściciel może ją wybrać.
- Routera, który przekazuje port z internetu i wpisuje własny adres w miejsce nadawcy. Takie połączenie wygląda jak urządzenie z sieci i dochodzi do strony parowania. Mówi o tym ADR 0009.
- Podrobionego routera. Kto zna adres sprzętowy routera z domu, może go skopiować i udać tę sieć. To też opisuje ADR 0009.
- Odpowiednika flagi `--lan` w wierszu poleceń. Nie ma go celowo: zgodę daje właściciel w oknie aplikacji.
