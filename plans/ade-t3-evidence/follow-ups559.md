# Wiadomości w trakcie tury i przywracanie szkicu

Wiersze: KEY-07
Data: 2026-12-21
Rewizja: Studio, macOS ARM64, podpisana Page559.app (ADE 0.1.138, SHA-256 `f95ee305bccce3953ac610288b6f03b61fea863c81f899e59580e001d04eb8fd`) i `key17cli559/cli/target/debug/agent` 0.1.142 (SHA-256 `e8727e5908e24dd141c8ed2475839aeff97d9ddc590e2da7f6b8eff47a3ca5ed`). Testy używały CEF, wydzielonych katalogów domowych, prawdziwego serwera CLI i kontrolowanego modelu HTTP. Test ACP używał adaptera testowego aplikacji.
Test: Na Studio w `/tmp/ade-622-47a0/win559/key17/ade/web` wykonano `bunx playwright test e2e/serve-follow-ups.e2e.ts e2e/{serve,serve-dynamic,thread}.e2e.ts -g 'KEY-01|KEY-07|Steer joins|CHAT-17: Queue|CHAT-17 and CHAT-18: ACP|DYN-02' --timeout 80000` na porcie 25417.
Wynik: Na Page559 przeszło 9/9 scenariuszy w 1,1 min (`/tmp/ade-622-47a0/win559/k17-page2.log`). W `/tmp/ade-622-47a0/key17cli559/window2.log` potwierdzono 36/36 testów CLI, w tym przywracanie obrazów, rozdzielenie właścicieli oraz jawne polecenia Queue i Steer. Vitest przeszedł 77/77 prób w czterech plikach (composer-send, composer-history, composer-queue, settings-store). Dziennik `/tmp/ade-622-47a0/win559/k17-unit.log`. Po synchronizacji pliku rewind-picker kontrola typów i lint przeszły.

Na Page559 osobna próba wykazała, że gdy na urządzeniu ręcznie wybrano Steer, Enter po oczekującej wiadomości dostawał odmowę przed wykonaniem. Dzienniki `k17-preference-before.log` i `k17-guard.log` dokumentują niepowodzenie i potwierdzają treść odmowy. Teraz taka jednoznaczna odmowa pozwala przekazać wiadomość do kolejki serwera. Od 2026-12-23 odmowa „The turn already ended”, czyli wiadomość wysłana w chwili końca tury, odkłada ją do kolejki okna, skąd zaczyna następną turę. Błędy połączenia nie powodują ponownej wysyłki. Jawny przycisk Steer zachowuje odmowę i szkic.

Druga paczka to Scroll559.app (SHA-256 `c492966d86dfdc252cce76e433cad1971351a9ac85d392805a10ba63548929cc`) z `endcli559/cli/target/debug/agent` (SHA-256 `4b924d0f8e287963813f3c0e98f553796f18892c19343cab543dabb401a8fd0f`). Po dodaniu czwartego testu do `serve-follow-ups.e2e.ts` powtórzono pełny powyższy zestaw na tej paczce. Wynik wyniósł 10/10 w 1,2 min (`k17-scroll.log`), łącznie z ponownym sprawdzeniem KEY-02 i CHAT-17/18.

## KEY-01 (pierwsza seria)

Domyślna obsługa Enter w sesji CLI korzysta z `mid_turn` na hoście. Jawny wybór Steer lub Queue na urządzeniu ma pierwszeństwo, a reset przywraca ustawienie sesji. Starszy serwer otrzymuje rozumianą przez niego metodę steer lub queue. Oddzielne przyciski nadal wysyłają dokładnie wskazaną operację. Podczas narzędzia wiadomość sterująca trafiła do wywołania z wynikiem narzędzia. Dla `mid_turn: queued` dwie kolejne wiadomości trafiły do osobnych tur w kolejności wpisania, nawet po użyciu Alt+Enter przy drugiej.

Podczas pracy `/context` czekało z następnymi wiadomościami. Reguła dotyczy poleceń, które według sesji mają czekać. Prywatne panele dostępne od razu, np. `/help`, zachowują tę możliwość. Obsługę poleceń powłoki w oknie i testy po integracji opisuje [druga seria](shell559.md).

## KEY-07

Alt+↑ w aktywnej sesji przywraca wiadomości sterujące i oczekujące wysłane z tego połączenia, następnie lokalne wiadomości z plikami. Kontrola CLI pod blokadą zdejmuje tylko nieprzetworzone wpisy danego połączenia. Wiadomości terminala i innych klientów pozostają na miejscu. W próbie E2E istniejący szkic i jego PNG zachowały pozycję 1. Dołączony obraz z kolejki dostał numer 2. Druga próba Alt+↑ nie powieliła tekstu. Test CLI sprawdził również lukę po usuniętym obrazie i cztery obrazy po połączeniu trzech wiadomości. W sesji ACP Alt+↑ na początku pola nadal edytuje ostatnią pozycję z możliwością powrotu do wcześniejszego szkicu.

Kontrola terminala w pierwszej próbie KEY-07 odczytywała również historyczne ramki. Po sprawdzeniu implementacji `socketClient.screen` test otwiera drugie połączenie z tym samym serwerem i sprawdza bieżący stan. Sprawdza też, czy po zakończeniu tury wycofane wiadomości nie dotarły do modelu.
