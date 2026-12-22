# Terminal w szufladzie i panelach

Wiersze: TERM-01, TERM-02, TERM-03, TERM-05, TERM-06, TERM-08, TERM-09

Data: 2026-12-21

Rewizja: ADE 0.1.138, drzewo robocze z poprawkami skrótów i paneli, Studio macOS arm64. Zestawienie skrótów z T3 Code 0.1.18-nightly.20261220.6517, commit 3f4e5a218213c8885d9fe10f2c4478829385e5fc, docs/user/terminal.md i packages/shared/src/keybindings.ts. Program kontrolny Browser640.app ma SHA-256 f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc. Program Next622.app z poprawkami TERM-02 i TERM-03 ma SHA-256 115467e5d798552193d71ce1e4c74c8ab1ff3930763ac89469885c635ec725d8.

Test: Playwright na rzeczywistym oknie CEF i PTY w profilu testowym. W ade/web uruchomiono `bun run e2e e2e/terminal-tabs.e2e.ts -g 'TERM-0[23]'` z ADE_APP wskazującym wybrany program. Logi Studio znajdują się w /tmp/ade-622-47a0/term622. Skróty poza macOS sprawdzono w Vitest na poziomie przypisania polecenia i działania na modelu paneli. Nie uruchamiano natywnego klienta Windows ani Linux.

Wynik: W Browser640.app test podziału widział tylko jeden terminal, a test przechodzenia z ostatniej do pierwszej karty nie wykrył zmiany aktywnego terminala (red.log). Oba testy przeszły na Next622.app (next.log).

- TERM-02. Cmd+D otworzyło obok drugi terminal, Cmd+Shift+D kolejny poniżej. Każda powłoka wykonała polecenie w katalogu właściwej sesji. Z menu skopiowano dokładny identyfikator terminala, utworzono kartę przez Cmd+N i sprawdzono obie odpowiedzi na pytanie o zamknięcie pozostałych. Po potwierdzeniu zniknęła właściwa karta. Polecenie Split right wydzieliło istniejącą kartę.
- TERM-03. Przy dwóch sesjach i dwóch terminalach Cmd+Shift+] przeniosło aktywność z ostatniej na pierwszą kartę. Cmd+Shift+[ wróciło do ostatniej. Sprawdzono ID aktywnego PTY, fokus klawiatury i brak zmiany wątku. Vitest sprawdził też Ctrl+Alt+[ i Ctrl+Alt+] poza macOS, pomijanie kart innego typu i niezależność prawego i dolnego panelu.

## Klawiatura, schowek, IME i aktywność

Rewizja: Hooks622.app na Studio, SHA-256 722fa4b74786b737b8e01a12a9d6a970f8f54d27caadd850a706541534d04c2f.

Test: Playwright na CEF w ade/web, pliki terminal-tabs.e2e.ts, terminal-ime.e2e.ts, window.e2e.ts i terminal-activity.e2e.ts. Uruchomiono testy z nazwami TERM-02, 03, 05, 06, 07 i 09, Vim receives, An ended shell, mod+f in a terminal, A terminal program names i CLI-12. W pierwszej serii osiem z dziesięciu testów przeszło (hooks.log). Poprawiono dwie asercje testowe. Program od na macOS oddziela bajty dwiema spacjami, a znikające menu przez chwilę pozostaje w DOM. Po rozbiciu wyniku na bajty i odczekaniu na zamknięcie poprzedniego menu oba testy przeszły na tej samej wersji aplikacji (hooks2.log). Test CLI-12 przeszedł w odrębnej serii (/tmp/ade-622-47a0/checkhooks.log).

Wynik:

- TERM-02. Powłoka po exit 3 pokazała kod wyjścia. Po restarcie utworzyła plik. Przy próbie zamknięcia działającej powłoki pojawiło się potwierdzenie.
- TERM-05. Po 250 wierszach porównano pozycję suwaka po Cmd+Shift+Home/End oraz Shift+PageDown/Up. Zaznaczenie całości i kopiowanie dały w schowku ostatni wiersz. Tab i Shift+Tab wysłały do PTY dokładnie bajty 09 1b 5b 5a. Sprawdzono wklejenie, szukanie i powrót fokusu po Escape. Poza macOS sprawdzono reguły przekazywania Ctrl+litera powłoce w testach jednostkowych.
- TERM-06. Przy pustym zaznaczeniu opcja Add to chat była wyłączona. Z menu wklejono i wykonano polecenie, przewinięto na dół, zaznaczono wszystko i skopiowano tekst. Po dołączeniu do szkicu sprawdzono cytat i etykietę Terminal output. Usunięcie załącznika pozostawiło pierwotny szkic. W rozszerzonym teście po przełączeniu na drugi wątek menu aktywowało wątek właściciela terminala i nie zmieniło szkicu drugiego wątku (owner.log). Dwa testy jednostkowe terminal-context.test.tsx sprawdziły też ograniczenie rozmiaru cytatu i usuwanie.
- TERM-09. Vim zapisał dokładny ciąg „Start 한é żółć” i znak końca wiersza. CDP symulował anulowaną kompozycję, IME i akcent łączony z e. Nie testowano fizycznego martwego klawisza. OSC 52 zapisał dane do schowka. MutationObserver na karcie nie odnotował zmian tekstu po 200 wierszach, a po OSC 2 zarejestrował jedną zmianę tytułu. Sześć par zdarzeń agent hook przełączało kropkę tylko na karcie źródłowej.

Częściowe pokrycie TERM-07. Skrypt powłoki wskazany przez T3CODE_TERMINAL_SHELL ze spacjami w ścieżce potwierdził zachowanie qmark-noglob i dodanie no-query-term. Test Rust term::shell_override_handles_absolute_paths_and_names_but_never_arguments_or_project_paths przeszedł (/tmp/ade-622-47a0/hooks-rust.log). Otwarte pozostaje przechwytywanie BROWSER na Linuksie.

## Karty projektu i osobne okno

Rewizja: Addon622.app na Studio, SHA-256 cb2b7821e974198eff41c7fc49d0419cccf3fd3a5b849de6a8da880f698b401b.

Test: W ade/web uruchomiono `bun run e2e e2e/terminal-tabs.e2e.ts -g TERM-08` na Next622.app (dwie próby kontrolne, float-red.log), a następnie na Addon622.app (trzy próby, addon.log). Polecenie `bun run test src/keys src/hotkeys src/layout src/terminal src/worktrees` przeszło także dla zmian z obsługą worktree, 145/145 testów (wte2e2-unit.log).

Wynik: TERM-08. W obu próbach kontrolnych brakowało nowych zachowań. Na Addon622.app przeszły wszystkie trzy próby.

- Najechanie na kartę ujawniło katalog początkowy. OSC 7 zmieniło podpowiedź na /dir name, a niepoprawne kodowanie procentowe nie nadpisało poprawnej wartości. Ctrl+~ przeniosło tę samą powłokę do osobnego okna. Porównano PID przed przeniesieniem i po nim, po zamknięciu okna podpowiedź nadal wskazywała ostatni katalog.
- Przy pustej szufladzie Ctrl+~ uruchomiło powłokę właściwej sesji w osobnym oknie. Utworzenie pliku potwierdziło katalog roboczy. Zamknięcie okna przywróciło jedną kartę.
- Przy trzech skonfigurowanych poleceniach i wpisach dev, dev, build w tabs pliku agent.json pierwsze pytanie dotyczyło dev. Dopiero zatwierdzenie uruchomiło polecenie. Potem pojawiło się jedno pytanie o build. Anulowanie pozostawiło tylko kartę dev. Polecenia build i test nie utworzyły plików. ADE wymaga przeglądu polecenia projektu przed wykonaniem.

## Zmiana katalogu sesji

Rewizja: Worktree622.app na Studio, SHA-256 764648d2d776c2b3360edf27d5d141bc644a9317bd196703a727a7e37b0bca9b.

Test: W ade/web uruchomiono `bun run e2e e2e/terminal-tabs.e2e.ts -g TERM-01` na Hooks622.app i Worktree622.app. Logi wt-red.log i wt-side-red.log dokumentują, że w wersji kontrolnej po przełączeniu sesji szuflada otwierała terminal pierwszego katalogu, a prawy panel zostawiał poprzednią kartę na wierzchu.

Wynik: TERM-01. Na Worktree622.app przeszło 16 z 17 prób obejmujących terminal, Vim i odłączanie okna (worktree.log). Oba testy TERM-01 przeszły po jawnym kliknięciu w terminal przed wpisaniem polecenia (wt3.log). Na dwóch sesjach sprawdzono przełączanie istniejących kart według katalogu, ten sam PID po powrocie i zachowanie fokusu przy zmianie tytułu przez powłokę w tle. Dwie karty przeniesione myszą do prawego panelu utworzyły pliki w odpowiednich katalogach po zmianach aktywnej sesji.

Ograniczenie: Po zmianie sesji i ponownym otwarciu szuflady przez Cmd+J wybrany terminal wskazywał właściwy katalog, ale automatyczne ustawienie fokusu w polu xterm zawiodło w dwóch próbach (worktree.log i wt2.log). Test z kliknięciem nie potwierdza automatycznego fokusu. Jeżeli drugi katalog nie ma jeszcze terminala, otwarte karty pozostają dostępne do odłączenia, a ponowne otwarcie szuflady tworzy powłokę właściwej sesji.
