# Sterowanie wtyczkami w oknie sesji

Wiersze: PKEY-15, PLG-04

Data: 2026-12-21

Rewizja: ADE 0.1.138, Studio, macOS ARM64, Plug559.app. SHA-256 ade-tauri `15b84edc1c18e27efee1ac8142ef3278f8a663cca533ab3ebc017924d362c7e5`. CLI 0.1.142, SHA-256 `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`.

Test: `bun run e2e e2e/serve-plugin-choices.e2e.ts -g 'PKEY-15|a failed bundled|directory plugins share'` i `bun run e2e e2e/plugin-status.e2e.ts -g 'PLG-09 renders live'`. Logi na Studio w `/tmp/ade-622-47a0/chat559/{plug15,plug15b,plug15c}/log`. [Weryfikacja manifestów i context.settings w procesie wtyczki](cli-contracts.md#plg-04) uzupełnia próby okna.

Wynik: Cztery scenariusze przeszły. Nowy test ustawień trwał 11,4 s. Dwa wcześniejsze scenariusze CMD-33 po asercjach trafiły na watchdog CEF. Oba powtórzono z poprawnym zakończeniem w 15,6 s. Próba statusu i prywatnego wyboru przeszła w 15,9 s.

- Spacja otwiera potwierdzenie instalacji. Wymuszony błąd nie zmienia listy ani zawartości istniejącego pliku. Ponowienie instalacji w terminalu jest widoczne w oknie. Spacja na wtyczce przełącza jej stan.
- Enter otwiera ustawienia. Spacja i Enter przełączają pole logiczne. Esc porzuca zmianę tekstu. Po ponownym otwarciu widoczna była poprzednia wartość. Enter zapisał tekst zawierający cudzysłowy. Odczyt settings.json potwierdził obie wartości. Do modelu nie dotarła dodatkowa wiadomość.
- U otwiera potwierdzenie aktualizacji. Dopiero po zatwierdzeniu manifest zmienił wersję z 1.0.0 na 1.0.1. Pierwsze D zachowało katalog, drugie usunęło wskazaną wtyczkę. Enter w prywatnym panelu wysłał panel_select, a wtyczka zwróciła status Selected pear.
