# Układ po restarcie i procesy odłączonego terminala

Wiersz: WIN-61
Data: 2026-12-21
Rewizja: 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami, ADE 0.1.138, Mac Studio
Wynik: Oba scenariusze przeszły po dwa razy na macOS ARM64 i Linux ARM64 w Kiri. Łącznie 8/8.
Test: `ade/web/e2e/window.e2e.ts`, Playwright z filtrem `--grep='popped|WIN-61' --repeat-each=2`, osobne tymczasowe katalogi HOME i repozytoria, prawdziwe okna i procesy POSIX.

## Paczki i logi

- macOS nav25, SHA-256 `765f0c745ee04d61a8caf5988e9f6534e726aa4528dcf743a3e840e3cee0ded2`, log `nav27-mac-clock.log`.
- Linux nav27, SHA-256 `25299a5439df9eee9adae2b42adc8de4047b04933d2d81b467fbf8cf9eb4c8f4`, identyfikator wejścia `900bb88af6849844699ff45c785e5261eaf7cdd2c16531d028dfbee644d45395`, log `nav27-clock.log`. Nakładka `nav27-clock-test.diff` aktualizuje tylko test Playwright. Paczka pozostała bez zmian.
- Logi w katalogu `/tmp/ade-t3-6517.S7fUck` na Studio. Kontrole formatu, lint pliku testowego i TypeScript przeszły.

## Sprawdzone zachowanie

1. W menu karty czatu zatrzymać zegar strony głównej przed wybraniem Pop out. Sprawdzić drugie okno, brak karty w oknie głównym i ostatni zapis układu v2 w indeksie na dysku bez czatu. Dopiero po odczycie wznowić zegar. Po ponownym uruchomieniu w tym samym HOME jest jeden czat w centrum, poza panelami bocznymi. Zachowanie odpowiada testowi ADE w `ade/src/main.rs` o nazwie `a_layout_saved_while_the_chat_is_popped_out_has_the_chat_in_the_center_after_a_restart`.
2. Uruchomić powłokę i proces pierwszoplanowy. Zapisać oba PID w plikach. Odłączyć terminal, zamknąć okno dodatkowe i poczekać na powrót karty. Oba procesy działają. Ponownie odłączyć terminal, potwierdzić oba PID i zakończyć aplikację z okna głównego. Kod wyjścia to 0 i oba procesy przestają istnieć.

To weryfikacja zachowania układu ADE i życia procesów. Nie obejmuje wyglądu okna T3 Code, obsługi Labs, powrotu szkicu podczas aktywnej tury ani Windows.
