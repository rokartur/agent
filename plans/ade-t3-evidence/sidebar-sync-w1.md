# Kolejność i cofanie na wielu urządzeniach

Urządzenie to sparowana przeglądarka jednego hosta. Dwa okna pulpitu podłączone do jednej zdalnej sesji są poza zakresem i nie były sprawdzane.

Paczka dla obu sekcji: Agent.app 0.1.138, macOS 27.3 arm64 na Mac Studio, budowa debug z podpisem ad hoc. SHA-256 programu `ade-tauri`: `7e18267fa7271c4730f8042eecba484ce02afbaa7e80bec5b76b1f675a919edb`. Zbudowano ją z drzewa, które zapisano potem w rewizji `68921f33`. Różni je tylko nazwa importowanego typu w `ade/web/src/ipc.ts`, bez wpływu na wynik kompilacji. Po tej poprawce ponowiono `tsc`, lint i kontrolę formatu.

Co jest symulowane: telefony to osobne procesy headless Chromium z profilem Pixel 7 na tym samym Macu. Łączą się przez 127.0.0.1 z prawdziwym nasłuchem aplikacji, parują się zwykłym linkiem i używają strony, którą serwuje aplikacja. Sesje są wpisane do indeksu w tymczasowym HOME, żaden agent nie działa. Brak sieci to `setOffline` Playwrighta. Fizycznego telefonu, Tailscale, Windows ani Linuksa nie sprawdzano.

Wiersze BAR-24 i BAR-33 w [sidebar.md](sidebar.md) uznają te przypadki za wyłączone przez T3 Connect. To nieaktualne: aplikacja ma własny dostęp dla sparowanych urządzeń.

## BAR-24

Wiersz: BAR-24

Data: 2026-12-23

Rewizja: `68921f33`

Test: [sidebar-devices.e2e.ts](../../ade/web/e2e/sidebar-devices.e2e.ts), próba „an order made on one device shows on the others, and two at once end in one order (BAR-24)”. W `ade/core/src/sidebar.rs`: `drops_on_one_target_each_land_just_beside_it_and_a_late_one_is_refused` i `a_finished_turn_does_not_reorder_pinned_and_leads_active_newest_first`.

Wynik: Próba przeszła dwa razy z rzędu (26,6 s i 25,1 s) na paczce podanej wyżej.

Kroki: okno aplikacji i dwa sparowane telefony, po cztery sesje w Pinned i Active.

- Telefon pierwszy przesuwa przypiętą sesję w dół, telefon drugi aktywną w górę. Okno i drugi telefon pokazują nową kolejność w limicie 8 s, czyli przed cyklicznym odświeżeniem listy co minutę.
- Przeciągnięcie wiersza w oknie, osobno w Pinned i Active, zmienia kolejność na obu telefonach. Na telefonie kolejność zmieniają pozycje Move up i Move down w menu sesji, przeciągania tam nie ma.
- Oba telefony przesuwają różne sesje w tej samej chwili. Obie zmiany zostają, wszystkie listy są takie same.
- Seria 49 przesunięć naraz z obu telefonów i okna. Każda sesja występuje raz, a kolejność w oknie i na obu telefonach jest identyczna.
- Okno odpina sesję, a telefon przesuwa ją jeszcze w Pinned. Odpięcie zostaje, telefon dostaje odmowę „This session was moved meanwhile. The list shows where it is now.”
- Po ponownym uruchomieniu aplikacji kolejność jest ta sama.

## BAR-33

Wiersz: BAR-33

Data: 2026-12-23

Rewizja: `68921f33`

Test: [sidebar-devices.e2e.ts](../../ade/web/e2e/sidebar-devices.e2e.ts), próba „a change made offline waits as Pending, goes out later, and loses to a newer one (BAR-33)”. [sidebar-t3.e2e.ts](../../ade/web/e2e/sidebar-t3.e2e.ts), próba „Mod+Z takes back a settle, an archive and an unpin for five seconds, then leaves the key alone (BAR-33)”. Testy jednostkowe: `a_queued_change_loses_to_a_newer_one_and_a_late_undo_does_nothing`, `an_undo_after_another_device_filed_the_session_does_nothing`, `a_change_sent_again_under_its_key_is_answered_and_not_made_again` oraz przypadki BAR-33 w `mobile-ipc.test.ts` i `hotkeys.test.ts`.

Wynik: Próba na telefonie przeszła dwa razy z rzędu (14,1 s i 10,3 s), próba w oknie raz (8,6 s), na paczce podanej wyżej.

Okno aplikacji:

- Settle, Archive i Unpin cofnięto klawiszem `ControlOrMeta+z`. Sesja wróciła do swojej sekcji, w indeksie także.
- Świeży komunikat przejmuje skrót nawet w polu wiadomości, tekst w polu zostaje. Gdy po komunikacie coś wpisano, skrót cofa tekst.
- Komunikat znika po pięciu sekundach (próba dopuszcza od 4 do 6,5 s). Potem skrót nie zmienia listy.
- Sesję przypięto poleceniem aplikacji po Settle, a przed cofnięciem. Przypięcie zostaje, pojawia się „The session changed since. Nothing was undone.”

Sparowany telefon:

- Z połączeniem: Settle cofnięto przyciskiem Undo, Archive i Unpin skrótem.
- Aplikacja wykonała Settle, ale odpowiedź do telefonu przerwano. Zmiana czeka jako Pending, cofnięcie widać od razu. Po przywróceniu odpowiedzi telefon sam ponowił wysyłkę i sesja wróciła do Active.
- Bez sieci: Settle cofnięte przed wysłaniem znika z kolejki. Dwa Settle, Archive i Unpin mają znacznik Pending z opisem „Waiting to sync with the computer” i przetrwały przeładowanie strony. Przesuwanie sesji jest wtedy nieaktywne.
- W tym czasie sesję A przypięto w aplikacji. Po powrocie sieci A została w Pinned, a czekające Settle dla niej odrzucono. Pozostałe trzy zmiany dotarły, kolejka jest pusta.

Kolejka działa na sparowanym urządzeniu. Okno aplikacji zapisuje lokalne sesje bezpośrednio na swoim komputerze, więc nie ma czego kolejkować. Zmiany prywatnych sesji nie czekają na urządzeniu, telefon odmawia ich bez połączenia. Sprawdza to tylko test jednostkowy.

Wcześniejszy przebieg tej próby się nie powiódł. Zmiana utracona przy wciąż otwartym strumieniu zdarzeń czekała bez ponowienia. Telefon ponawia ją teraz co pięć sekund i od razu przechodzi w tryb offline po zdarzeniu przeglądarki.

## Pozostałe kontrole

Mac Studio, 2026-12-23. Przeszły: 552 testy ade-core (6 pominiętych w kodzie), 1626 testów ade-tauri, 2926 testów Vitest (2 pominięte w kodzie), clippy obu pakietów z `-D warnings`, `cargo fmt --check`, typecheck, lint i kontrola formatu. Testy ade-core i clippy uruchomiono przed ostatnią poprawką, która zmieniła tylko pliki w `ade/web`.

Sąsiednie próby na spakowanej aplikacji: 14 w `sidebar-t3`, 31 w konfiguracji mobile z udawanym hostem, 51 w `sidebar`, `sidebar-rows`, `sidebar-sections` i `sidebar-groups` oraz 47 w `client-access`, `devices`, `keys`, `panel-keys`, `child-sessions` i `sidebar-running`. Dwie ostatnie grupy przeszły na poprzedniej paczce, SHA-256 `8b6a426622dd5e53c5cac40a0dc220e75096ed1c779c6c7eddfc0f7c897f121d`, sprzed tej samej poprawki.
