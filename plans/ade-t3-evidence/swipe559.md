# Historia sesji przesuwana na gładziku

Wiersze: NAV-08

Data: 2026-12-22

Rewizja: ADE 31d2733e ze zmianami roboczymi. Odniesienie do T3 Code 3f4e5a2 w apps/web/src/components/HistorySwipeNavigation.tsx oraz apps/desktop/src/window/DesktopWindow.ts.

Test: Studio, macOS. W ade/web uruchomiono `bun run test src/history-swipe.test.ts` oraz `bun run e2e e2e/history-swipe.e2e.ts e2e/sidebar-sections.e2e.ts -g 'NAV-08|BAR-01 hiding'`. Testy korzystają z odrębnego profilu, trzech sesji testowych i powłoki /bin/sh w katalogu tymczasowym.

Wynik: 4/4 testy okna w 16,3 s w podpisanej SwipeGallery559.app (SHA-256 ade-tauri `eb6ee6166e5cf774155240746b8b2319d15254a73403286d2316bb81e433aad7`). Wydzielony później bez zmiany algorytmu kod obsługi zdarzeń przeszedł 3/3 testy Vitest. TypeScript, oxlint i oxfmt bez błędów. Logi na Studio w `/tmp/ade-622-47a0/nav08/{first.log,first.sha,bind.log,tsc5.log}`.

- CEF, Playwright. Sprawdzono uzbrojenie wskaźnika przy 120 pikselach, pojedynczy powrót z C do B po zwolnieniu, pominięcie bezwładności i przejście dalej do C. Krótki, odwrócony i zbyt pionowy ruch, modyfikatory Ctrl i Shift oraz przewijanie wierszami nie zmieniały sesji. Nawigacja przyciskami nadal działała przy ukrytym panelu bocznym.
- Tabela i blok pre w drzewie cienia miały poziome przepełnienie. Gest rozpoczęty nad nimi pozostawał zablokowany również po wyjściu poza obszar przewijania. Osobna próba objęła działający terminal xterm i powrót do nawigacji po jego zamknięciu.
- Vitest. Symulowane zdarzenia trackpad-scroll-begin/end i zegar potwierdziły obsługę pauzy przed zwolnieniem palców, anulowania, zmiany osi, bezwładności i kolejnego gestu w przeciwnym kierunku. W oknie wykorzystano WheelEvent i wejście Playwright. Próby nie obejmowały fizycznego gładzika.
- Rust. Test `desktop::trackpad::tests::only_physical_gesture_boundaries_reach_the_main_page` przeszedł 1/1. Sprawdził rozpoznanie początku, końca i anulowania gestu w AppKit oraz pomijanie faz pośrednich i zdarzeń bez fazy fizycznej. Log na Studio w `/tmp/ade-622-47a0/swipemarker559.log`.
