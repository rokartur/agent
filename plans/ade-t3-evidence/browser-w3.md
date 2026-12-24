# Przeglądarka: otwarcie bez narzutu, szukanie, wyciszenie, DevTools i awaria strony

Uzupełnia [browser-w1.md](browser-w1.md), gdzie są przebiegi na paczkach release dla macOS i Linuksa. Strumieniowany Chromium jest wyłączony decyzją właściciela z 2026-12-22, więc nie ma już kart, na których szukanie nie działa.

Paczka dla obu sekcji: ADE 0.1.138, macOS 27.3 arm64, `Agent.app` w wersji debug, podpis ad hoc, `ade-tauri` SHA-256 `29621c3f200648da03b8d5b19061a6dd88dbabf8280185c94426d7c7c12751ba`.

## WEB-01

Wiersz: WEB-01
Data: 2026-12-23
Rewizja: commit `fa8be9b8` na bazie `32d7a042`.
Test: „a tab says where it is, as a new tab would open it again (BTAB-01, WEB-01)” w `ade/web/e2e/browser-tabs.e2e.ts`, „a worktree server opens from the start page…” w `browser.e2e.ts`.
Wynik: przeszło na macOS.

1. Domyślny skrót `mod+shift+j` otwiera w prawym panelu stronę startową przeglądarki.
2. Liczba celów stron w Chromium i liczba procesów renderujących są takie same jak przed otwarciem. Procesy liczy sam Chromium (`SystemInfo.getProcessInfo`).
3. Pierwszy adres dodaje dokładnie jeden cel strony i co najmniej jeden proces renderujący. Strona działa w natywnym webview.
4. „Start page” z menu `⋮` usuwa ten cel.

## WEB-04

Wiersz: WEB-04
Data: 2026-12-23
Rewizja: commit `e4af8c23` na bazie `32d7a042`.
Test: `ade/web/e2e/browser-web.e2e.ts`, `browser.e2e.ts`, `browser-tabs.e2e.ts`, `a_page_that_arrived_is_not_unreachable_when_its_process_ends_while_it_loads` w `ade-tauri`.
Wynik: przeszło na macOS. Każdy test wiersza przeszedł na tej paczce, trzy dopiero w powtórce (niżej).

| Czynność | Co pokazał przebieg |
|---|---|
| Szukanie | Menu `⋮` i `mod+f` ze strony otwierają pole, które podaje „1 of 1”. `Esc` je zamyka |
| Wyciszenie | Dźwięk karty wycisza sama przeglądarka i stan zostaje po przejściu na inną stronę |
| DevTools | Jedno okno `devtools://` z tytułem badanej strony |
| Czyszczenie | Po „Clear cache” zasób z `max-age` jest znów pobierany z serwera. „Clear cookies” usuwa cookies |
| Awaria strony | Po trzech pierwszych awariach w ciągu 30 s strona wraca sama, w tym samym rozmiarze i pod tym samym adresem. Po czwartej karta pokazuje „This page stopped working” i czeka na „Reload” |

Tekst wiersza mówi o trzecim zakończeniu procesu. Program, tak jak T3 Code, wznawia stronę trzy razy (`CRASH_RECOVERY_MAX_ATTEMPTS` w `ade/web/src/browser-recovery.ts`), a czeka po czwartym.

### Znaleziony błąd

W jednym z przebiegów test awarii zastał na karcie „This page can't be reached” zamiast „This page stopped working”. Powtórzone 16 razy na tej samej paczce nie pokazało tego ani razu, więc przyczyna wynika z kodu, a nie z odtworzenia. Gdy proces kończy się, zanim strona skończy się ładować, Chromium zgłasza też nieudane ładowanie, a karta brała je za brak odpowiedzi serwera. Teraz strona, która dotarła, nie jest już oznaczana jako nieosiągalna. Kolejność zdarzeń sprawdza test jednostkowy.

### Przebiegi

Studio dzieliło wtedy wiele równoległych kompilacji i testów.

- `browser-web`, `browser`, `browser-tabs` i `managed-policy` razem, przy obciążeniu 17–30: 21 z 24. Dwa niepowodzenia to watchdog Chromium przy zamykaniu ([teardown.md](teardown.md)), jedno to przekroczone 5 s oczekiwania na zmianę kolorów strony. Te trzy testy zaraz potem przeszły 3 z 3.
- Ten sam zestaw z `environments.e2e.ts` godziny wcześniej, przy obciążeniu 28–76: 23 z 31. Sześć testów przerwał na zamykaniu ten sam watchdog, a w teście menu `⋮` i w teście awarii minęło 5 s oczekiwania. Wszystkie testy przeglądarki i polityki z tej listy przeszły w przebiegu z poprzedniego punktu lub w jego powtórce.
- Test awarii strony osobno, 12 powtórzeń po poprawce przy obciążeniu około 50: 10 z 12. Oba niepowodzenia to 5 s oczekiwania na rozmiar strony, zanim test zakończył jakikolwiek proces.
- `cargo test -p ade-tauri`: 1821 testów przeszło.
