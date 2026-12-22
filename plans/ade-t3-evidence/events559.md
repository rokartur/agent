# Zdarzenia sesji w oknie ADE

Wiersze: EVT-01, EVT-02, EVT-03, EVT-07, EVT-09
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent CLI 0.1.142, Studio, macOS ARM64. SHA-256 programu ADE w FocusNav559.app to `c634be34df506627c50a32648a35e31ea23267c8cb6e76ba2a493866d2b25e31`, w Port559.app `08185e924ff29cc057b422a871db6bf5bafd42f7abbd5ff117d1339d4e317b6d`. SHA-256 programu agent z evtcli559 to `3b90b32fee9e06adb7b35ccc932475e0d736e707323b1d23f51d8daccb2afcba`.

Test: W katalogu `/tmp/ade-622-47a0` na Studio przeszło 120/120 testów CLI (`evtcli559/window.log`), 1/1 test klienta terminala (`evtcli559/peer.log`), 58/58 testów ade-core (`portcoreB559.log`) i 57/57 testów Vitest z plików thread oraz transcript-model (`win559/evt-vitest.log`). Kontrola TypeScript zakończyła się kodem 0. Playwright sterował działającym oknem przez CDP. Każda próba miała własny katalog domowy, serwer CLI i lokalny serwer odpowiedzi modelu.

Końcowy przebieg na FocusNav559 z `bunx playwright test e2e/serve-events.e2e.ts e2e/serve-peers.e2e.ts -g "EVT-0|CLI-14" --timeout 80000` zakończył się wynikiem 8/8 w 55,1 s. Log znajduje się w `win559/evt-final.log`.

## EVT-01

Wynik: Przed dostarczeniem ostatniej części odpowiedzi w oknie pojawiły się tabela, link do pliku i kod z podświetleniem. Dwie pierwsze linie myślenia były widoczne od razu. Po rozwinięciu pojawiła się trzecia. Osobna odpowiedź modelu ze stop_reason równym refusal pokazała przyczynę zatrzymania oraz wskazówkę „Rewind (Esc Esc)”. Dotychczasowe próby KEY-21 dla obu wartości expand_thinking przeszły na Port559.

## EVT-02

Wynik: Formularz narzędzia Page pokazał upływ sekund i ostatni komunikat o oczekiwaniu. Po wysłaniu formularza licznik zniknął. Skrypt Code wywołał Read dla istniejącego i brakującego pliku. Okno pokazało oba wywołania pod skryptem, treść pliku i błąd drugiego odczytu. Po zamknięciu programu, zatrzymaniu serwera i wznowieniu z dysku karta Code pozostała bez licznika i tymczasowych wywołań.

## EVT-03

Wynik: Próby CHAT-54, EVT-14, /compact i /help na Port559 potwierdziły źródło komunikatu, decyzje automatyczne, podsumowanie i osobną prezentację błędu dostawcy. Na Magic559.app po zamknięciu panelu ostatni blok /help lub /hotkeys można rozwinąć w transkrypcie do następnego promptu. Pozostaje w karcie, która o niego poprosiła. Test porównał pełną treść obu bloków z panelem i sprawdził brak tych danych w historii, w modelu oraz na drugim połączeniu. Na Studio z rzeczywistym CLI z peerLint559 przeszły oba testy `bun run e2e e2e/serve-information.e2e.ts -g "mid-turn with complete"` i `bun run e2e e2e/serve-events.e2e.ts -g EVT-03`. Logi w chat559/helpA559/log i chat559/eventsMagic559/log. Logi `win559/evt-run.log` i `win559/evt-page.log` zawierają też wcześniejsze nieudane próby Page opisane poniżej.

## EVT-07

Wynik: Oddzielny test polecenia agent message wysłanego do identyfikatora serwera CLI podczas aktywnej odpowiedzi potwierdził kolejność, etykietę nadawcy i rozwinięcie treści. W teście CLI-14 wiadomość do wątku ADE poczekała na zakończenie odpowiedzi modelu, nie zmieniła szkicu i zachowała ostrzeżenie o pochodzeniu w danych wysłanych do modelu. Po Ctrl+O widać treść pod nazwą nadawcy. Próby z rzeczywistym procesem Bash w tle, jednorazowym zadaniem ScheduleWakeup i subagentem potwierdziły osobne oznaczenia bt-1, cr-1, sa-1:message oraz sa-1. Odpowiedź końcowa subagenta i jego wcześniejsza wiadomość SendMessage dotarły do modelu.

## EVT-09

Wynik: W lokalnej próbie Page na 127.0.0.1 aplikacja automatycznie otworzyła stronę w karcie przeglądarki. Test odczytał jej tytuł przez CDP, wpisał odpowiedź do formularza i potwierdził odbiór przez model. Próba Rust `pages_are_private_to_the_typing_window_and_never_replay` sprawdziła odbiorcę, rozłączenie i brak ponownego otwierania z historii. Próby `a_page_is_a_live_request_not_a_link_from_replayed_or_arbitrary_content` oraz `only_a_failed_or_asked_for_request_is_answered` sprawdziły dopuszczalne adresy, odrzucenie nie-WWW oraz komunikat dla SSH.

Ograniczenie: Przy wykrytym systemowym Tailscale na Studio automatycznie otwarta karta zatrzymała się na „Tauri CEF Initial Load”. Także odczyt HTTP spoza karty nie zakończył się w czasie próby. Test lokalny, podobnie jak serve-picker, wyłącza wykrywanie Tailscale w izolowanym katalogu testowym. Weryfikacja rzeczywistej publikacji między komputerami w tailnecie pozostaje otwarta. Zasady dostępu serwera stron nie zmieniły się.
