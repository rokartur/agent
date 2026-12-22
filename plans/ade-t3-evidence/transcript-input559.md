# Mysz i klawiatura w transkrypcie

Wiersze: MOUSE-01, NAV-03
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi na Studio. Port559.app SHA-256 `08185e924ff29cc057b422a871db6bf5bafd42f7abbd5ff117d1339d4e317b6d`, agent SHA-256 `e5743d66da2c475820fe4c1c4f69dd2ee497bd077671dd409e706b0ef5b46573`.
Test: na Studio `bun run e2e e2e/serve-transcript-input.e2e.ts --workers=1 --timeout=40000`. Podpisana aplikacja z prawdziwym agent serve, izolowany katalog domowy, lokalny dostawca HTTP. Otwieranie adresów przekierowano do narzędzia testowego ADE_MEDIA_TOOLS, a zapis schowka obserwowano przez writeText.
Wynik: 5/5 scenariuszy w 33,2 s. 70/70 testów Vitest (thread-keys, transcript-links, keys, keys-rules, keys-settings-model), typecheck i oxlint bez błędów.

W TUI kliknięcie adresu wywołało polecenie otwarcia w połączonym terminalu, bez powiadamiania obserwatora. Kółko odsłoniło przycisk skoku, a kliknięcie przywróciło ostatni wiersz. Pięć testów z binarki testowej CLI na Studio (filtry `mouse jump_to_the_bottom double_click triple_click link_at`) potwierdziło również granice linku, zaznaczanie słowa i linii, śledzenie końca oraz brak reakcji ukrytego transkryptu na kółko w panelach diffu i powłoki.

Okno przewinęło sześć linii na skok kółka zgodnie z ustawieniem, powróciło do końca po kliknięciu i zaznaczyło słowo oraz wiersz po dwóch i trzech kliknięciach. Przeciągnięcie poza krawędź przewijało tekst i kopiowało go po zwolnieniu przycisku. Kliknięcie w kompozytorze usuwało zaznaczenie. Kliknięcia w odpowiedzi i prywatnym panelu /btw przekazały dwa dokładne adresy do otwierania na komputerze. W drugim adresie zachowano sparowane nawiasy i pominięto zewnętrzną interpunkcję.

Klawisze Home, strzałki w dół i w górę oraz End przewijały aktywny transkrypt. Te same klawisze w edytorze przesuwały kursor w trzech wierszach bez utraty szkicu. Zmiana przypisania thread::ScrollToTop na Ctrl+Alt+Shift+U działała wyłącznie w kontekście Thread. Test jednostkowy sprawdza też, że kontekstu nie przejmuje przycisk osadzony w transkrypcie.

Powtórka na podpisanej FocusNav559.app (SHA-256 `c634be34df506627c50a32648a35e31ea23267c8cb6e76ba2a493866d2b25e31`) po dołączeniu równoległych zmian nawigacji dała 5/5 w 32,0 s. Dwa dodatkowe scenariusze KEY-16 z bieżącej kopii serve.e2e.ts przeszły w 11,3 s dla obu wartości copy_on_select.
