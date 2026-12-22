# Zatrzymywanie tur i zmiana agenta

Wiersze: CHAT-20, CHAT-21, CHAT-88
Data: 2026-12-22
Rewizja: ADE 0.1.138, Agent CLI 0.1.142, Studio, macOS ARM64.

Test: Podpisana aplikacja PreviewNav559 i CLI evtmorecli559, oddzielne katalogi użytkownika, lokalny serwer modelu i testowe procesy ACP. W katalogu ade/web wykonano `bunx playwright test e2e/thread-process.e2e.ts e2e/serve-cancel.e2e.ts e2e/thread.e2e.ts -g 'CHAT-20|CHAT-21|CHAT-88|the agent picker moves|new session.s agent starts|CHAT-19:' --timeout 80000`.

Wynik: 8/8 w 29,3 s na Studio (`/tmp/ade-622-47a0/win559/stop-final.log`). Vitest zaliczył 74/74 próby modelu menu (`win559/stop-ui-v.log`), a tsc --noEmit zakończył się kodem 0. Cztery próby Tauri obejmujące rejestr metod, typy i uprawnienia do podglądu przeszły w `stopbind559.log`.

## CHAT-20

Wynik: Pierwszy test uruchomił prawdziwy proces CLI i zlecił mu pracę przez narzędzie Agent. Po akceptacji połączenie delegowanego agenta z serwerem modelu pozostawało otwarte w oczekiwaniu na kolejną porcję danych. Escape zakończył je przed odblokowaniem odpowiedzi przez test. Serwer zapisał cancelled, przycisk Stop zniknął. Osobna próba ACP potwierdziła dwa zakończenia tury, przez Escape w pustym polu i przez Stop. Escape w menu, wyszukiwarce i w szkicu ACP pozostawił pracę w toku. W próbie zimnego startu Stop wstrzymał kolejkę do wznowienia.

W pierwszej próbie menu otrzymało klawisz podczas animacji otwierania. Po odczekaniu na jej zakończenie test przeszedł trzy razy z rzędu (`win559/stop-actions4.log`). Próba subagenta dotyczy pracy pierwszoplanowej delegowanej przez zatrzymywaną turę. Niezależne zadania w tle mają osobne kontrolki.

## CHAT-21

Wynik: W teście proces ACP przesłał fragment odpowiedzi i ignorował session/cancel oraz SIGTERM. Test odczytał potwierdzenie odebrania session/cancel w procesie. Zamknięcie okna potwierdzenia przez Escape oraz próba użycia starego identyfikatora pozostawiły proces przy życiu. Po potwierdzeniu Force stop proces zniknął, a kolejna wiadomość czekała na Resume. Odebrał ją nowy proces. Po ponownym uruchomieniu okna widać było obie odpowiedzi. Plik historii zawierał fragment pierwszej oraz zakończenie cancelled. Początkowa próba szukała role=dialog, poprawiono ją na rolę alertdialog używaną przez to potwierdzenie.

Wymuszenie dotyczy procesów ACP i Codex zarządzanych lokalnie przez okno. Próbę kończenia współdzielonego serwera CLI tą drogą odrzucono. Serwer ma osobny protokół stop_if_alone. Test zawieszenia używał ACP, nie łączył się z żywym dostawcą Codex.

## CHAT-88

Wynik: Wybór OpenCode i modelu pear-2 przed pierwszą wiadomością wysłał dokładnie jeden blok tekstu na wybranym modelu. Po wcześniejszej turze pierwsze żądanie nowego dostawcy zawierało blok adeContext z wcześniejszym pytaniem i odpowiedzią oraz osobny blok z nowym pytaniem. Nie zawierało prywatnego rozumowania. W obu wariantach wyłączenie dostawcy zatrzymało nową wiadomość przed wysłaniem do działającego już procesu. Szkic pozostał w polu, a po ponownym włączeniu dostawcy dotarł do niego jeden raz, bez powtarzania przekazanego kontekstu. Testy używają ustawienia Providers z urządzenia, które obowiązuje także w tym projekcie. Nie dodano możliwości nadpisania go przez repozytorium.

## Sumy SHA-256

- PreviewNav559.app/Contents/MacOS/ade-tauri `fe57f52cbdd1ebcab4efa7745f022e9bd2eeed8439cb9329151152782b8ee76f`
- evtmorecli559/cli/target/debug/agent `27fee52467e6337799ac7a18e1e7b139da4a201a3997a1bc0b8ceb08150156fc`
