# Powiadomienie systemowe modelu

## EVT-08

Wiersz: EVT-08
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d` i `1bd2e805`; próby w kontenerze: gałąź ade-w1-verify na bazie `d5e2b573`, testy z commitów `007922f4` i `7c6846f0`. Kod powiadomień na macOS i Linuksie nie wymagał zmian. ADE 0.1.138, Agent CLI 0.1.159.

Test:

- `ade/web/e2e/push-notification.e2e.ts`, trzy testy EVT-08, na Linuksie po trzy razy: 9/9
- `ade/web/e2e/serve-event-details.e2e.ts`: „EVT-08 PushNotification emits the terminal sequence only in the background” na macOS i Linuksie

Paczki (SHA-256):

- `ADE-linux-aarch64.tar.gz`: `b96d9756cc52e584b6080cc0ebcc057562f8c2d7dbfea4a37fe9496c77ce8551`, w niej `ade-tauri`: `554d986a7c1d46da03598dd76e8646895cf78819f4f03b4d3842695c50f7fd7d`
- Linux ARM64, `cli/target/debug/agent`: `1180c42ee878ef03957d02ee15da5bebb035168168d53d7b3b6303227bbf2c1e`
- macOS ARM64, `ade-tauri`: `70e6926428c2c052f0f57198c48c61398593ec41d7481f9f102fb53c0e7ceecd`

Środowisko: Ubuntu 24.04 ARM64 w kontenerze bez uprawnień, Xvfb, openbox, prywatna magistrala D-Bus, dunst 1.9.2, kitty 0.32.2, xdotool. Uruchomienie: `ADE_TEST_ISOLATED_X11=1 xvfb-run -a -s "-screen 0 1280x800x24 -noreset" bun run e2e push-notification.e2e.ts`. Treść powiadomień test czyta z `dunstctl history`.

Wynik:

- Terminal. `agent attach` działa w prawdziwym kitty. Gdy kitty jest na pierwszym planie, PushNotification nie daje powiadomienia. Gdy aktywne jest inne okno, dunst dostaje od kitty „agent: Behind 759”.
- Okno ADE w tle. Przy trybie „notifications” i aktywnym innym oknie dunst dostaje treść wywołania. Przy ADE na pierwszym planie nie dostaje nic.
- Sesja niewidoczna w ADE. Powiadomienie ma tytuł sesji z paska bocznego i dokładną treść wywołania. Przy domyślnym trybie „off” nie ma powiadomienia.
- Windows (runner GitHub, paczka z przebiegu `win-check` 51414115048). Pierwszy test z `push-notification.e2e.ts` przeszedł 3/3: czyta historię powiadomień aplikacji `com.rokartur.ade` i znajduje tytuł sesji z treścią wywołania. Wcześniej „Finished” na końcu tury zdejmowało wiadomość modelu, więc nie dało się jej przeczytać. Teraz zostają oba powiadomienia. Dwa pozostałe testy wymagają X11.
- CI. Przebieg `tauri.yml` 51427270660 na `0e5d347d`: „EVT-08 PushNotification emits the terminal sequence only in the background” przeszedł na macOS, Linuksie i Windows. „EVT-08 the app posts a system notification of a session it does not show, once the mode allows it” przeszedł na Linuksie z prawdziwym dunst, na macOS jest pomijany. Na Windows oba przeszły też w pełnym zestawie, przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025). Testy „… posts nothing in front and a system notification from the background” i „… a real terminal shows the system notification only while it is in the background” CI pomija wszędzie. Ich dowodem jest przebieg w kontenerze.

Pierwszy plan i tło są ustawiane przez menedżer okien, a nie przez zdarzenie wpisane w teście. Symulowany był tylko model (lokalny serwer z przygotowanymi odpowiedziami).

Ustalenia:

- ADE wysyła powiadomienie z okna, z którego wyszło polecenie. Prompt wpisany w terminalu powiadamia terminale.
- Terminal zgłasza zmianę aktywności, a nie stan początkowy. Do pierwszej zmiany albo pierwszego klawisza agent nie wie, że terminal jest na wierzchu, i wysyła powiadomienie.
- Domyślny tryb „off” w ADE jest taki sam jak `notificationMode` w T3 Code (`packages/contracts/src/settings.ts`). W CLI ustawienie `notifications` jest domyślnie włączone.

Nie sprawdzono:

- Powiadomienie systemowe na macOS, czyli baner Centrum powiadomień. Wymaga zgody właściciela na powiadomienia testowej wersji Agent.app albo terminala. Na macOS potwierdzono sekwencję OSC 777 wysłaną tylko w tle, nie sam baner. Dowodem będzie próba na Macu właściciela po udzieleniu tej zgody.
- Prawdziwy terminal w tle na Windows. Potwierdzono tam sekwencję z terminala testowego i powiadomienie systemowe z okna ADE.
