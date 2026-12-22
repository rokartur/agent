# Klawiatura w panelu pamięci

Wiersze: PKEY-14

Data: 2026-12-21

Rewizja: ADE 0.1.138 na macOS ARM64, Studio, Keys559.app. SHA-256 pliku ade-tauri `a8045743b915621f1cd74d9bfa62de801544cec3a896893630bf4192181a75bc`. Agent CLI 0.1.142, SHA-256 `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`.

Test: `bun run e2e e2e/serve-panels.e2e.ts -g 'PKEY-14|/memory only offers|/memory keeps or discards|/memory approves'`. Logi na Studio w `/tmp/ade-622-47a0/chat559/{memory14,memory14b,memory14c}/log`.

Wynik: Cztery scenariusze przeszły. Spacja i Enter zmieniły stan pamięci bez nowego promptu. Przed potwierdzeniem zaufania folder projektu był niedostępny. Enter otworzył folder i plik, Ctrl+S zapisał edycję zachowując BOM i CRLF. Esc przy niezapisanej zmianie pozwala ją porzucić albo wrócić do edycji, przy braku zmian zamyka edytor. A zatwierdziło przejrzany import. Instrukcja znalazła się w kontekście systemowym kolejnego żądania, poza historią wiadomości. Po restarcie wymagana była ponowna zgoda.

W dwóch pierwszych próbach scenariusza odrzucania zmian po wykonaniu asercji zadziałał watchdog zamykania CEF. Osobne powtórzenie tego samego testu zakończyło się poprawnie w 14,2 s. Przyczyna sporadycznego błędu zamykania pozostaje otwarta.
