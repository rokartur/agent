# Menu sesji i przekazanie po zakończeniu tury

Wiersze: BAR-50

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SessionMenu559.app, SHA-256 pliku wykonywalnego da017d2c3011390b197b039a96fa33360968b1049d7511c5d2fb3018374a640a.

Test: `bun run e2e e2e/sidebar-drop.e2e.ts e2e/sidebar-groups.e2e.ts e2e/environment-handoff.e2e.ts e2e/sidebar-t3.e2e.ts -g 'BAR-13|BAR-50|BAR-58|BAR-27|HOST-12: only'` z lokalnym agent serve w odizolowanym katalogu.

Wynik: 7/7. Organize zmienia grupę zaznaczenia. Podczas aktywnej tury użytkownik może anulować oczekiwanie. Po zakończeniu tury aplikacja pokazuje wybór miejsca docelowego i czeka na potwierdzenie. Projekt otwarty z drugiej sesji ma jej ścieżkę i aktywny wybór ikony, również kiedy katalogu jeszcze nie ma na liście projektów. Pierwsza próba ujawniła odrzucenie takiego katalogu. Zmiana celu na identyfikator sesji usunęła błąd bez rozszerzania uprawnień do plików.

Dodatkowo BAR-13 sprawdza obsługę zdarzenia webview po przekazaniu ścieżek przez Tauri. Katalog pojawił się w projektach, a plik wywołał komunikat z nazwą. Test dostarczył ładunek z poziomu Playwright. Sam gest z Findera pozostaje do sprawdzenia.
