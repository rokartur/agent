# Kolejność i cofanie na wielu urządzeniach

Urządzenie to sparowana przeglądarka jednego hosta. Dwa okna pulpitu podłączone do jednej zdalnej sesji są poza zakresem i nie były sprawdzane.

Paczka dla obu sekcji: Agent.app 0.1.138, macOS 27.3 arm64 na Mac Studio, budowa debug z podpisem ad hoc. SHA-256 programu `ade-tauri`: `eec8ccd87d4bba35ff05e2e4b933350ddc1f4ba33d99e2a672ec993b1b921a62`. Zbudowano ją z drzewa, które zapisano potem w rewizji `96039d34`. Po budowie zmieniono jeszcze tylko plik próby `ade/web/e2e/sidebar-devices.e2e.ts`.

Co jest symulowane: telefony to osobne procesy headless Chromium z profilem Pixel 7 na tym samym Macu. Łączą się przez 127.0.0.1 z prawdziwym nasłuchem aplikacji, parują się zwykłym linkiem i używają strony, którą serwuje aplikacja. Sesje są wpisane do indeksu w tymczasowym HOME, żaden agent nie działa. Wyjątkiem jest próba w `sidebar-running`: tam działa prawdziwy `agent serve`, a podstawiony jest tylko model. Brak sieci to `setOffline` Playwrighta. Fizycznego telefonu, Tailscale, Windows ani Linuksa nie sprawdzano.

Wiersze BAR-24 i BAR-33 w [sidebar.md](sidebar.md) uznają te przypadki za wyłączone przez T3 Connect. To nieaktualne: aplikacja ma własny dostęp dla sparowanych urządzeń.

## BAR-24

Wiersz: BAR-24

Data: 2026-12-23

Rewizja: `96039d34`

Test: [sidebar-devices.e2e.ts](../../ade/web/e2e/sidebar-devices.e2e.ts), próba „an order made on one device shows on the others, and two at once end in one order (BAR-24)”. W `ade/core/src/sidebar.rs`: `drops_on_one_target_each_land_just_beside_it_and_a_late_one_is_refused` i `a_finished_turn_does_not_reorder_pinned_and_leads_active_newest_first`.

Wynik: Próba przeszła trzy razy z rzędu (24,3 s, 21,7 s i 21,9 s) na paczce podanej wyżej. Nieudany wcześniejszy przebieg opisuje sekcja „Pozostałe kontrole”.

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

Rewizja: `96039d34`

Test: [sidebar-devices.e2e.ts](../../ade/web/e2e/sidebar-devices.e2e.ts), próby „a change made offline waits as Pending, goes out later, and loses to a newer one (BAR-33)” i „an undo pressed after a lost answer still counts once the app has started again (BAR-33)”. [sidebar-running.e2e.ts](../../ade/web/e2e/sidebar-running.e2e.ts), próba „BAR-33 an undo of idle and running threads settled together puts back both or neither”. [sidebar-t3.e2e.ts](../../ade/web/e2e/sidebar-t3.e2e.ts), próba „Mod+Z takes back a settle, an archive and an unpin for five seconds, then leaves the key alone (BAR-33)”. Testy jednostkowe: `a_queued_change_loses_to_a_newer_one_and_a_late_undo_does_nothing`, `an_undo_after_another_device_filed_the_session_does_nothing`, `a_change_sent_again_under_its_key_is_answered_and_not_made_again` oraz przypadki BAR-33 w `mobile-ipc.test.ts` i `hotkeys.test.ts`.

Wynik: Obie próby na telefonie przeszły trzy razy z rzędu (26,0 s, 21,3 s i 21,9 s oraz 7,0 s, 3,8 s i 3,8 s), próby w oknie po razie (8,8 s i 8,2 s), na paczce podanej wyżej.

Okno aplikacji:

- Settle, Archive i Unpin cofnięto klawiszem `ControlOrMeta+z`. Sesja wróciła do swojej sekcji, w indeksie także.
- Świeży komunikat przejmuje skrót nawet w polu wiadomości, tekst w polu zostaje. Gdy po komunikacie coś wpisano, skrót cofa tekst.
- Komunikat znika po pięciu sekundach (próba dopuszcza od 4 do 6,5 s). Potem skrót nie zmienia listy.
- Sesję przypięto poleceniem aplikacji po Settle, a przed cofnięciem. Przypięcie zostaje, pojawia się „The session changed since. Nothing was undone.”
- Zaznaczono razem sesję bezczynną i pracującą (prawdziwy `agent serve` z podstawionym modelem) i użyto Settle selected. Cofnięcie przywróciło obie. Przy drugim razie pracującą sesję w międzyczasie przypięto: cofnięcie odrzucono w całości, bezczynna została w Settled.

Sparowany telefon:

- Z połączeniem: Settle cofnięto przyciskiem Undo, Archive i Unpin skrótem.
- Aplikacja wykonała Settle, ale odpowiedź do telefonu przerwano. Zmiana czeka jako Pending, cofnięcie widać od razu. Po przywróceniu odpowiedzi telefon sam ponowił wysyłkę i sesja wróciła do Active.
- To samo, ale po cofnięciu na telefonie zamknięto aplikację i uruchomiono ją ponownie. Telefon ponowił wysyłkę pod tym samym kluczem i sesja wróciła do Active. Odpowiedzi leżą w `client-access-answers.json` w folderze aplikacji.
- Telefon przypiął sesję P, a połączenie zniknęło, zanim odczytał listę na nowo (odczyty listy przerywano). Bez sieci P nadal stoi w Pinned. Późniejsze Unpin czeka jako Pending i po powrocie sieci dociera.
- Bez sieci: Settle cofnięte przed wysłaniem znika z kolejki. Dwa Settle, Archive i Unpin mają znacznik Pending z opisem „Waiting to sync with the computer” i przetrwały przeładowanie strony. Przesuwanie sesji jest wtedy nieaktywne.
- W tym czasie w aplikacji upuszczono sesję D między B i C. Miejsce B w indeksie się przesunęło, ale czekające Settle dla B i tak dotarło, bo samej B nikt nie ruszał.
- W tym samym czasie sesję A przypięto w aplikacji. Po powrocie sieci A została w Pinned, a czekające Settle dla niej odrzucono. Pozostałe trzy zmiany dotarły, kolejka jest pusta.

Kolejka działa na sparowanym urządzeniu. Okno aplikacji zapisuje lokalne sesje bezpośrednio na swoim komputerze, więc nie ma czego kolejkować. Zmiany prywatnych sesji nie czekają na urządzeniu, telefon odmawia ich bez połączenia. Sprawdza to tylko test jednostkowy.

Kolejka porównuje sekcję z czasami, chwilę ostatniego ręcznego przesunięcia, ostatnią turę i to, czy tura trwa lub pyta. Przesunięcie tej samej sesji nadal wygrywa z czekającą zmianą, tak jak w T3 Code.

Przebieg, który nie przeszedł przed rewizją `68921f33`: zmiana utracona przy wciąż otwartym strumieniu zdarzeń czekała bez ponowienia. Telefon ponawia ją teraz co pięć sekund i od razu przechodzi w tryb offline po zdarzeniu przeglądarki.

Niezależny przegląd rewizji `289431f9` znalazł cztery dalsze błędy, poprawione w `8acafdb6`, `b67ea0ba` i `96039d34`: przesunięcie innej sesji kasowało czekającą zmianę, zmiana offline zaraz po własnej zmianie online ginęła, cofnięcie po utraconej odpowiedzi nie przeżywało restartu aplikacji, a cofnięcie wspólnego Settle mogło przywrócić tylko część sesji. Testy jednostkowe drugiego przypadku: „BAR-33: an offline change right after this device's own …” (przypięcie, cofnięcie, przesunięcie i wysyłka z kolejki) oraz „BAR-33: a list asked for before this device's change is read again …”.

## Pozostałe kontrole

Mac Studio, 2026-12-23, na drzewie rewizji `96039d34`. Przeszły: 552 testy ade-core (6 pominiętych w kodzie), 1626 testów ade-tauri, 2931 testów Vitest (2 pominięte w kodzie), clippy obu pakietów z `-D warnings`, `cargo fmt --check`, typecheck, lint i kontrola formatu.

Sąsiednie próby na paczce podanej wyżej: 22 w `sidebar-t3` i `sidebar-running`, 52 w `sidebar`, `sidebar-rows`, `sidebar-sections`, `sidebar-groups` i `sidebar-drop`, 17 w `client-access` i `devices`, 42 w `keys`, `panel-keys`, `child-sessions`, `activity` i `terminal-activity` oraz 31 w konfiguracji mobile z udawanym hostem.

Nieudane przebiegi po drodze:

- Pierwszy przebieg `sidebar-devices` na tej paczce, równolegle z dwoma innymi zestawami: 4 z 6. W BAR-24 aplikacja przekroczyła czas zamykania („Teardown watchdog expired”) po sprawdzeniu kolejności, a przed ponownym uruchomieniem. To objaw opisany w [teardown.md](teardown.md), jego przyczyny tu nie szukano. W BAR-33 próba nacisnęła skrót cofania, gdy tylko zmiana była w indeksie. Prawdopodobnie telefon nie pokazał jeszcze wtedy komunikatu, więc próba teraz na niego czeka. Następny przebieg, już bez innych zestawów obok: 9 z 9.
- Wcześniejszy przebieg testów Rust: `a_started_job_ends_with_exactly_one_done_and_the_log_path_it_announced` w ade-core przegrał z równoległym testem, który ustawia `GIT_CONFIG_COUNT` w całym procesie. Dwanaście testów nagrywania w ade-tauri odmówiło pracy, bo skrypt uruchomił je w tle. Powtórka na pierwszym planie przeszła w całości.
