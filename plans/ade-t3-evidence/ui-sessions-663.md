# Bloki odpowiedzi i sesje CLI na Mac Studio

Wiersze: UI-01, UI-02, UI-03, SESO-02, SESO-10, SESO-11

Data: 2026-12-21

Rewizja: ADE 0.1.138 i Agent CLI 0.1.142. Kopia źródeł nav51 na Studio (baza `0f671972cccd99a23e75447e19194781da4b5e05` z lokalnymi zmianami), z obsługą bloków w transkrypcie z drzewa roboczego `31d2733e`. Archiwum macOS arm64 `first/tauri/ADE-macos-arm64.zip` ma SHA-256 `c193661f71fa192cfcd85e12d2bc608cedebc0758fd1e044f6470b7bac8eb1f9`, program ADE `064c4edd77cc26def6182bb4211a6dec5a3cc507a75af7744a56040f20b59ff4`, CLI `63aea3db73111062513e0582b1e65c523f6443019713c5a293af27e5dcf0d617`.

Test: Playwright na zbudowanej aplikacji z osobnym HOME dla każdej próby. Testy serwera użyły procesu Agent CLI i lokalnego dostawcy odpowiedzi. Katalog na Studio to `/tmp/ade-663-ui`. Z `ade/web` po ustawieniu ADE_APP na plik wykonywalny z paczki uruchomiono poniższy zestaw.

```sh
bun run e2e --workers=1 e2e/serve-answer.e2e.ts e2e/serve.e2e.ts e2e/transcript.e2e.ts --grep 'SESO-10|SESO-02|UI-01|GUI reopens a saved|terminal session opens'
```

Wynik: 6/6 w 28,7 s w `sessions-final.log`. Wyniki dotyczą macOS arm64.

## Bloki odpowiedzi

- UI-01. [Próba strumienia](../../ade/web/e2e/serve.e2e.ts) wstrzymała odpowiedź po kompletnym JSON-ie. Do nadejścia zamykającego znacznika widoczny był kod. Następnie pojawiła się liczba 42 z etykietą Tests. [Próba układu](../../ade/web/e2e/transcript.e2e.ts) potwierdziła równe kolumny przy 600 px, stos przy 240 px, tytuł, pogrubienie w Markdownie i zachowanie źródła z opisem nieznanego węzła.
- UI-02. Ujemna zmiana ma kolor błędu. Pasek ma wartość 0,6, miniwykres dla 1, 3, 2 pokazuje ▁█▅, a drugi etap osi czasu zajmuje przedział 3–5. Błędne typy statystyki i postępu pozostawiają kod z opisem problemu.
- UI-03. Porównanie z [formatem CLI](../../cli/src/tui/ui_block.rs) i zrzutem `window.png` na Studio. Nagłówek tabeli wyznacza dwie serie Requests i Errors. Na słupkach poziomych i linii widać spadek z 12 do 8 oraz z 3 do 0. Mapa ciepła zachowuje liczby w komórkach. Wykresy w oknie używają SVG i tabeli, a w terminalu znaków tekstowych. Próba sprawdza też domyślne pionowe kolumny i komunikat dla nieznanej formy x.

## Sesje

- SESO-02. [Otwarcie z palety](../../ade/web/e2e/serve.e2e.ts) pokazało działającą sesję zapisaną na dysku raz. Wiersz zawiera ID, folder i stan. Zatrzymanie procesu zmieniło Running na Saved. Po wznowieniu CLI zachowało ID, historię i liczbę wywołań modelu. Sesja potomna i plik z samym wynikiem narzędzia nie powiększyły listy.
- SESO-11. Dla 2001 sesji w DOM pozostało mniej niż 30 wierszy. Filtr po ID, folderze i stanie znalazł historię spoza DOM. Podczas kompozycji IME strzałka i Enter nie zmieniły wyboru ani fokusu. Po kompozycji strzałki zmieniały wybór, a Enter otworzył zaznaczoną historię. Potwierdzono ID w indeksie i treść wiadomości.
- SESO-10. [Przerwanie połączenia](../../ade/web/e2e/serve-answer.e2e.ts) wyświetliło Reconnect. Drugi klient anulował pytanie i rozpoczął następną turę. Po wznowieniu pojawiła się odpowiedź z nowej tury, edytor był aktywny, formularz zniknął. Dziennik zawierał jedno rozstrzygnięcie z wartością null, a lokalny dostawca nie dostał szkicu.
