# Okna i dziennik diagnostyczny na macOS i Linuksie ARM64

Wiersze: WIN-13, WIN-59, WIN-60, OPS-08

Data: 2026-12-21

Rewizja: ADE 0.1.138, Agent CLI 0.1.142, baza nav51 na Studio `0f671972cccd99a23e75447e19194781da4b5e05` ze zmianami z [prób zdarzeń](events-656.md) i automatycznym odczytem dziennika. SHA-256 paczki `ADE-macos-arm64.zip` to `bc25d2f3342f707faef27382765532f0aaa878ffc2279190e5fdd57a3236e322`, pliku wykonywalnego `e8d14a73e4ed01d0458d633cc27584bbebcf7de02b43311f80456080e19cbf97`, CLI `3d9e7c4c11c4c7893a291eb26de9f633a401dbdbda11298587b0a8f68e2a7290`.

Test: W katalogu `/tmp/ade-663-ui/ade/web` na Mac Studio uruchomiono Playwright z jednym procesem roboczym i ADE_APP wskazującym na Agent.app z paczki. Każda próba miała własny HOME. W próbie z CLI serwer odpowiedzi modelu działał lokalnie.

Wynik: W `/tmp/ade-663-ui` zapisano logi `win-665.log` (11/11), `win-verify.log` (8/8 po dodaniu próby z działającą powłoką), `ops-all.log` (6/6), `ops-rust.log` (140/140 testów diagnostyki) i `ops-log.log` (10/10 testów logowania). Zakres dotyczy macOS. Wcześniejsze wyniki dla Linuksa są w [notatkach o oknach](window-nav32.md).

- WIN-13. W [testach frontendu](../../ade/web/e2e/desktop-frontend.e2e.ts) zmieniono własny interfejs z palety i przywrócono wbudowany. Usunięcie pliku startowego w trakcie pracy pozwoliło wrócić przyciskiem „Use bundled frontend”, bez utraty szkicu. Sprawdzono także ponowne uruchomienie z brakującym katalogiem.
- WIN-59. W [testach okien](../../ade/web/e2e/window.e2e.ts) sprawdzono oba polecenia powrotu, zamknięcie zaraz po edycji oraz PID powłoki zapisany w tym samym katalogu przed odłączeniem, w trakcie i po powrocie. Próba odłączonego terminala objęła zmianę rozmiaru, historię i pojedynczy zapis. [Próba z CLI](../../ade/web/e2e/serve.e2e.ts) przeniosła aktywną turę z jedną zgodą i sprawdziła pojedyncze wykonanie oraz treść szkicu. Pierwsza wersja testu ponownie zamykała już zwrócone okno. Usunięto drugie zamknięcie i powtórzono serię.
- WIN-60. Po odłączeniu karty w oknie głównym pozostała jedna przeglądarka, w dodatkowym żadna. Sprawdzono komunikat, przycisk powrotu i zakończenie procesu po zamknięciu głównego okna z dwiema odłączonymi kartami.
- OPS-08. W [diagnostyce](../../ade/web/e2e/diagnostics.e2e.ts) po otwarciu widoku dopisano testowy klucz i kolejną linię. Dziennik sam pokazał nowy wpis, ukrywając wartość. Sprawdzono sekcje procesów, błędów, czasów i zasobów oraz odmowę sygnału do aplikacji. Testy Rust objęły sygnał do potomka o zgodnym czasie startu, statystyki błędów i czasów, podwójną redakcję oraz niezamknięty blok klucza.

W tym przebiegu sprawdzono również priorytet DO_NOT_TRACK, wyłączenie raportów w CI i przez AGENT_TELEMETRY_ENABLED, lokalny eksport OTLP bez przekazywania nagłówków do adresu z formularza oraz trace summary z ograniczeniem czasu i liczby wierszy. OPS-09 i OPS-13 pozostają otwarte ze względu na [różnice nazw zmiennych środowiska](diagnostics.md).

## Linux ARM64

22 grudnia 2026 na Studio skompilowano ADE 0.1.138 ze zmianami roboczymi IssueRemote559, w trybie debug z `tauri/custom-protocol` i wbudowanym frontendem. SHA-256 pliku ade-tauri wynosi `a3478db0e2f36a646d5a13fcc9a10a89a6673643a00a29db71b02d7bc21b0576`. Testy uruchomiono w Ubuntu 24.04 ARM64 z Openboxem i Xvfb, bez sieci zewnętrznej, z bibliotekami CEF paczki nav48. To próba diagnostyczna, do odbioru wydania trzeba sprawdzić wynik pakowania.

W katalogu `/tmp/ade-622-47a0/primary559` na Studio zapisano logi:

- `serversC.log` i `detailsD.log` — CHAT-80 przeszedł osobno i 3 razy w serii. Anulowanie zachowało serwer HTTP, otwarcie pokazało kartę z jego adresem, a po potwierdzeniu zatrzymania zniknął proces serwera. Agent nadal pracował i przyjął osobne polecenie zatrzymania.
- `detailsD.log` — 12/12 w 30,8 s. Poza CHAT-80 sprawdzono 3 razy WIN-59 (ten sam PID powłoki i katalog roboczy przed odłączeniem rozmowy, w jego trakcie i po powrocie) i po 3 razy obie konfiguracje WIN-08 (X11 PRIMARY w kompozytorze i terminalu). W `ptyB.log` próba WIN-59 przeszła także na nav48.
- `frontC.log` — WIN-13 nadal nie przechodzi. Po wyborze zaufanego katalogu ramka nie odpowiedziała w ciągu 20 s.

## Ramka własnego frontendu na macOS i Linuksie

Po ośmiu sekundach bez zakończenia nawigacji ADE wyświetla informację o oczekiwaniu i przycisk ponowienia. Ramka pozostaje zamontowana, więc spóźniona odpowiedź może ją wypełnić. Ponowienie zmienia generację ramki, a przywrócenie wbudowanej strony usuwa zapis wyboru i zachowuje szkic. W [teście](../../ade/web/e2e/desktop-frontend.e2e.ts) lokalny serwer celowo czeka z odpowiedzią do końca scenariusza.

- macOS ARM64, SlowLocale559.app, SHA-256 pliku wykonywalnego `379ba34a54eb28b0c2e8c2e32d5a75bf0400a5d84d22871e4985db732f8d45ac`. Przeszło 5/5 scenariuszy WIN-12, WIN-13 i WIN-14 w 48,4 s (`chat559/slowLocaleA559/log`).
- Ubuntu ARM64, SHA-256 pliku wykonywalnego `a5e946d5e247041f0755e1a5e6080914a67df5985cb929be474d54c39cd3fd3d`. Przeszły obie powtórki nowego przypadku WIN-13 w 20,8 s (`primary559/slowRestoreC.log`).
- Po dodaniu komponentu do kontroli katalogów lokalizacji przeszły TypeScript, oxlint i 2755/2755 testów Vitest (`slowFrameWebB559.log`).

**Naprawiony błąd Linuksa w WIN-12, WIN-13, WIN-14 i CHAT-91 (22 grudnia 2026).** Wcześniej ramka z `127.0.0.1` pozostawała pusta: Chromium zaczynało nawigację, a serwer nie dostawał żądania przez 80 s (`frontC.log`, `frontFolderE.log`, `slowFrame.log`).

- Przyczyna: Chromium wymaga od strony uprawnienia `loopback-network`, zanim pobierze ramkę z tego komputera. W oknie ADE było ono w stanie `prompt` i nikt nie odpowiadał na pytanie. W czterech próbach zmieniono tylko to uprawnienie: bez niego 2/2 ramki pozostały puste (0 żądań), z nim 2/2 się załadowały (`primary559/lnaFrame.log`).
- Poprawka: [`loopback_frames.rs`](../../ade/tauri/src/loopback_frames.rs) przy ładowaniu strony aplikacji nadaje to uprawnienie wyłącznie jej własnemu adresowi. Domyślne ustawienie dla innych stron się nie zmienia, a karty przeglądarki nadal odmawiają próśb o uprawnienia.
- Ubuntu ARM64, SHA-256 `dbb88bf7a6186a7572a9edf1e95775b6dd6bc21ff499a78f9f101642209f15c1`: `desktop-frontend.e2e.ts` 6/6 z testem bezpieczeństwa ramki (`lnaFrontA.log`) i `mcp-app.e2e.ts` 2/2 (`lnaMcpNew.log`). Na binarce sprzed poprawki test działającej MCP App nie przechodził (`lnaMcpOld.log`). Testy Rust: 88/88, Clippy bez uwag.
- macOS ARM64, MacLna559.app, SHA-256 `d591c1edb3474cfbb5f86e600b0096a4c6beddd049d43c8f123f5e6301374b11`: `mcp-app.e2e.ts` 2/2, a w `desktop-frontend.e2e.ts` 5/6. WIN-12 nie przeszedł za pierwszym razem, bo aplikacja nie zamknęła się w limicie czasu; komputer był wtedy mocno obciążony. Powtórka dała 2/2 (`maclna559/out`). Clippy bez uwag.
- Nie sprawdzono fizycznego pulpitu Linux ani Waylanda; próby wykonano w Xvfb z Openbox.
