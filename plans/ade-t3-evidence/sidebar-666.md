# Szkice, menu i klawiatura na pasku bocznym oraz ograniczenie ruchu

Wiersze: BAR-20, BAR-21, BAR-22, BAR-44, BAR-49, CFG-13

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `15a29ac0cb4f7419e1444c866ef0a9ac795c5963fa2f59c95a7e5f8a0bc08aa2`, programu `5a950df6f41d86c9a4375c8ceb352cf3f3c1dc617f248de0a6f47d866079fda6`.

Test: Playwright na spakowanej aplikacji z osobnym HOME na próbę. Lokalna gałąź Git feature/sidebar w katalogu testowym, przechwytywanie zapisu do schowka w pamięci, testowy agent przy wysyłaniu szkicu. Logi w `/tmp/ade-663-ui`.

Wynik: Wszystkie 15 prób w bar666-final.log i 17 w bar666-regression.log przeszło. Sprawdzono integralność archiwum ZIP i podpis aplikacji.

- BAR-20. [sidebar-t3](../../ade/web/e2e/sidebar-t3.e2e.ts) tworzy dwa szkice nad istniejącą sesją. Po wysłaniu pierwszego drugi pozostaje na górze, a wysłany ma dokładnie jeden wiersz poza szkicami.
- BAR-21. [sidebar-rows](../../ade/web/e2e/sidebar-rows.e2e.ts) sprawdza tekst skopiowanej ścieżki i gałęzi oraz ścieżkę w oknie ustawień projektu. Szkic bez projektu i gałęzi ma nieaktywne Kopiuj. Wcześniej udostępniał wewnętrzny katalog scratch.
- BAR-22. Próba odrzucenia szkicu z notes.md najpierw go przywraca, a po ponownym odrzuceniu sprawdza obecność pliku w czasie dostępnym na cofnięcie. Po co najmniej 5 sekundach znikają i sesja, i załącznik.
- BAR-44. Sprawdzono strzałki góra i dół oraz Enter. Dwukrotne użycie strzałki w lewo utrzymuje zwinięcie, w prawo rozwinięcie. Po przypięciu aktywnego wiersza fokus podąża za nim, a po przeniesieniu do zwiniętej sekcji przechodzi na wiersz w jego miejscu.
- BAR-49. W T3 Code 3f4e5a2 w `apps/web/src/components/threadActionMenu.logic.ts` identyfikator copy-thread oznacza Copy link. W ADE sprawdzono adres agent://threads/b, identyfikator b, ścieżkę, gałąź i niedostępność polecenia Branch w katalogu bez gałęzi.
- CFG-13. W [próbach wyglądu](../../ade/web/e2e/appearance.e2e.ts) na [poprzedniej paczce](settings-683.md) przeszły kontrast, szkło, szerokość rozmowy i panelu, oznaczenie środowiska oraz podgląd ruchu. Biblioteka interfejsu utrzymuje przejścia 0,01 ms do obsługi okienek. Wyłączono właściwość przejścia samego podglądu przy ograniczeniu ruchu. Sprawdzono zmianę suwaka do 400 ms, brak zdarzeń przejścia przy ograniczeniu ruchu w systemie i w ustawieniach aplikacji, restart oraz działanie podglądu bez ograniczenia ruchu.
