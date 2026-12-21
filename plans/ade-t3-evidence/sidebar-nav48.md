# Odbiór listy sesji na Studio

Wiersze: WIN-27, BAR-04, BAR-23, BAR-25, BAR-28, BAR-30, BAR-32, BAR-38, BAR-42, BAR-34, BAR-39, BAR-06

Data: 2026-12-21

Test: Playwright na paczkach ADE i Vitest dla modelu listy, Studio.

Wynik: po 24/24 próby listy na obu systemach w nav42. Ponowienia filtrowania i cofania archiwizacji na macOS dały 6/6 w nav49-sidebar.log. Filtrowanie przeszło też w nav49-linux-retry.log.

Rewizja: 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami, ADE 0.1.138. [Wzorzec T3 Code 6517 i różnice](sidebar.md), [pomiary kolorów i geometrii](thread-title-nav42.md). Na paczkach nav42 dla macOS i Linuksa ARM64 sprawdzono 24 przypadki z [sidebar-rows](../../ade/web/e2e/sidebar-rows.e2e.ts) oraz [sidebar-t3](../../ade/web/e2e/sidebar-t3.e2e.ts) na każdym systemie. To pozycje 17–40 w nav42-confirm.log i nav42-linux-check.log. Dodatkowe przypadki [modelu listy](../../ade/web/src/sidebar-model.test.ts) przeszły na macOS w nav48-check.log.

| ID | Obserwacja |
|---|---|
| WIN-27 | sidebar-t3:140. Esc zamknął wybór projektu, a w indeksie nie powstała sesja. Ponowny wybór właściwego folderu otworzył wątek o ID z indeksu i z odpowiednim katalogiem pracy. |
| BAR-04 | sidebar-t3:168 i sidebar-rows:280. Wybór projektu ukrył sesję drugiego. All projects ją przywróciło. Po restarcie sprawdzono wybrany projekt, zakres listy i rozwinięcie Settled. |
| BAR-23 | sidebar-t3:63 i sidebar-model:260. Menu przeniosło sesję do Pinned, przycisk ją odpiął. W modelu zadanie w toku nie przenosi przypiętej sesji do Working. |
| BAR-25 | sidebar-rows:59. Przy wyłączonym potwierdzeniu Undo odtworzyło pełną kolejność sprzed odpięcia. Po zmianie preferencji sprawdzono pytanie, anulowanie i akceptację. Czas przycisku w sidebar-filters.tsx określa UNDO_MS równe 5000. |
| BAR-28 | sidebar-rows:306 i sidebar-model:1175. Upuszczenie w swoim miejscu pozostawiło pierwotną liczbę rekordów. Sprawdzono rzeczywistą zmianę kolejności, a w modelu przejścia Active do Pinned, Pinned do Active i upuszczenie na Settled. |
| BAR-30 | sidebar-t3:35 i sidebar-model:306. Po Settle sesja znalazła się na półce, Undo przywróciło ją na listę. Model przeniósł do Working sesję z turą nowszą od czasu zakończenia. |
| BAR-32 | sidebar-rows:328 i settleRange w modelu. Ruch od pierwszego wiersza zaznaczył trzy, Esc usunął zaznaczenie bez przeniesienia, ponowny gest zakończył trzy wątki. W modelu sprawdzono oba kierunki zakresu. |
| BAR-38 | sidebar-rows:99 i customSnoozeUntil. Przeszła data wyświetliła błąd bez zmiany sekcji. Sprawdzono również przyszły termin, obliczanie czasu odroczenia i brak końcowej daty dla Indefinitely. |
| BAR-42 | sidebar-rows:127. Anulowanie zachowało wiersz i liczbę rekordów w indeksie. Po potwierdzeniu zniknął wiersz, a liczba rekordów sesji spadła do zera. |

## Regresja odroczenia i automatycznego porządkowania

- BAR-39. Ręczne Wake przywróciło wiersz w sidebar-t3.e2e.ts:48 na obu platformach. W core/src/sidebar.rs status Done odpowiada nieprzeczytanej odpowiedzi. Nowy test przed poprawką w nav49-red.log zakończył się wynikiem 70/71, bo taka odpowiedź nie wybudzała sesji. Po zmianie w sidebar-model.ts aktywują ją wyłącznie powiadomienia nowsze niż moment odroczenia. Sprawdzono pytania i zgody (needs_you), błąd (failed) oraz wiadomość (done). Stary wpis bez daty nie budzi się od nieprzeczytanej wiadomości o nieustalonej kolejności. Poprawka powstała po zbudowaniu nav48.
- BAR-34. Dla przedziału 1–90 przeszły obie granice oraz 14. Dla 0, 91 i 1,5 użyto domyślnych 7 dni. Zestaw autoSettleCandidates z sesjami sprzed ośmiu dni zwrócił wyłącznie bezczynną. Pominął uruchamianie, pracę, oczekiwanie na użytkownika, obserwację PR, sesję przypiętą oraz Never. Dla wyłączonej opcji zwrócił pustą listę.
- Nav49-check.log na Studio, 2610 testów przeszło, 2 wymagały plików. W nav49-full.log z dokumentami wzorca przeszło 2612/2612, TypeScript i lint. W nav46-sidebar.log przycisk Undo zniknął przed kliknięciem w próbie odrzucenia szkicu. Na macOS nav48-retest.log scenariusz przeszedł trzy razy. BAR-22 nadal wymaga testu z załącznikiem.

## Filtrowanie listy

W nav48-side.log starsza próba kliknęła tytuł wątku, który od czasu zmiany nagłówka otwiera menu. W sidebar.e2e.ts:65 sprawdzono oddzielnie brak menu po kliknięciu wiersza, pojawienie się menu akcji po kliknięciu tytułu i jego zamknięcie przez Esc. Dodano drugi katalog do danych. Filtr projektu zawęził 4 sesje do 1, Clear filters przywróciło 4. Po wybraniu agenta pozostały 3, a z dodatkowym statusem Done wyłącznie wiersz D. W nav49-sidebar.log na macOS przeszły trzy powtórzenia. W sidebar-rows.e2e.ts:259 na obu systemach w nav42 sprawdzono tekst bez dopasowania, pusty stan i wyczyszczenie.
