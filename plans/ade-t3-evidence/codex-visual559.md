# CHAT-39 · Zgoda na wyświetlanie HTML przez Codex

Wiersze: CHAT-39
Data: 2026-12-22
Rewizja: macOS ARM64 Studio, Visual559b.app 21c498a7f2d03f3b6bc28c19add9f9e2cf6403f2491460770f5af8719626fa91.
Test: bun run e2e e2e/codex-visual.e2e.ts oraz próba protokołu z codex app-server.
Wynik: 1/1 i 4/4 po powtórzeniu z testami zgód, w tym odwołanie uprawnienia przed następnym wywołaniem.

ADE udostępnia własne narzędzie `ade_html_render` w nowych lokalnych wątkach Codex. Zgoda obejmuje jedynie ten wbudowany mechanizm, bieżące konto ADE i kanoniczny katalog projektu. Zapis należy do aplikacji na urządzeniu, poza ustawieniami repozytorium. Ustawienia → Narzędzia pozwalają wyłącznie odczytać i cofnąć zgodę. Każde wywołanie sprawdza aktualny zapis. Błąd odczytu wymaga ręcznego potwierdzenia. Adapter odrzuca obcą przestrzeń nazw, inny wątek, przeterminowaną turę, dodatkowe argumenty oraz dane przekraczające 48 KiB po zakodowaniu. Serwery MCP pozostają przy osobnej obsłudze żądań. Do sesji prywatnych, ukrytych, podrzędnych, zdalnych i nadzorowanych narzędzie nie jest przekazywane.

## Próby na Studio

- W odizolowanym środowisku bez kluczy prawdziwy `codex app-server` 0.179.0 otworzył wątek z dynamicznym narzędziem ADE. Lokalny serwer odpowiedzi SSE otrzymał jego definicję, zlecił wywołanie i otrzymał wynik w następnym żądaniu. Codex przekazał `item/tool/call` bez przestrzeni nazw, z właściwym wątkiem i turą. Tura zakończyła się jako `completed`. Nie korzystano z płatnego modelu.
- W `envTests559-core.log` zaliczono 332 testy (6 pominiętych), w tym `only_a_registered_visual_in_the_current_turn_can_use_the_project_grant`. W `envTests559.log` zaliczono 982 testy Tauri. Zestaw wyszukiwania ustawień i tłumaczeń zaliczył 48/48 prób. Zapytanie „codex html” prowadzi do Narzędzi, a „revoke” nadal do autoryzowanych klientów.
- Podpisana `Visual559b.app` na Studio przeszła `ade/web/e2e/codex-visual.e2e.ts` z izolowanym adapterem testowym, a następnie powtórzenie z AGT-05 i CHAT-40/41 (4/4, `visual-c2.log`). Pierwsze wywołanie wymagało wyboru „Always allow in this project”. Drugie wyświetliło wynik bez pytania. Ramka miała pusty atrybut `sandbox`, a identyczna nazwa narzędzia z obcej przestrzeni nazw została odrzucona. Cofnięcie w Ustawieniach → Narzędzia przywróciło kartę przy kolejnym wywołaniu bez restartu. Odmowa zwróciła wynik negatywny.
