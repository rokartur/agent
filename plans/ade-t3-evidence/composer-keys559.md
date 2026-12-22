# Kompozytor połączony z działającą sesją CLI

Wiersze: KEY-02, KEY-04, KEY-08, KEY-16, KEY-17, KEY-20, KEY-21, KEY-23, KEY-25, KEY-26, KEY-28, KEY-29, KEY-30

Data: 2026-12-21

Rewizja: ADE 0.1.138, Studio, macOS ARM64. SHA-256 ade-tauri w Cycle559.app `1964b67b30bb42ad5e09babdccef213c10e6bbe54a7f6e2793f4a8591f8b37d7`, w Alternate559.app `4b692bf7c62cd97c01031d9125eab9fad1dcc5125ff0c74f147b05317c9e9fde`. SHA-256 CLI 0.1.142 `09bb2f73826a327d0d370548db9f3a1ceee7fec2d937392d917adaf251c2736b`.

Test: Playwright na Studio przez `bun run e2e` z izolowanymi katalogami domowymi. Dzienniki w `/tmp/ade-622-47a0/chat559/<próba>/log`. CLI `cargo test --locked --bin agent tui::tests::window` dało 34/34.

Wynik: Poniższe próby przeszły. Poza scenariuszem nowego wiersza uruchamiano rzeczywisty proces CLI, z testowym odbiornikiem w miejscu modelu.

- KEY-02. Alternate559, `alt02`, 5/5 w 52,4 s, `serve.e2e.ts` z filtrem `Steer joins|CHAT-17: Queue|SES-11`. Z ustawieniem Steer klawisze Alt+Enter dodały wiadomość do kolejki. Przy Queue sterowały trwającą turą. Kolejność potwierdziły zdarzenia obserwatora i żądania do modelu. Poza turą Alt+Enter dodało znak nowego wiersza bez wysyłania (`altnl`, `thread.e2e.ts`, 1/1).
- KEY-04. Alternate559, `tab04`, `serve-controls.e2e.ts`, 1/1. Tab uzupełnił /hotkeys, /skill:orchard i ścieżkę @orchard-notes.md w zdaniu. Pole zachowało fokus i nie wysłano wiadomości.
- KEY-20 i KEY-23. Cycle559, `cycle23b`, `serve-model-keys.e2e.ts`, 1/1. Znak zapytania otworzył i zamknął ściągę w pustym polu. W szkicu dopisał się do tekstu. Shift+Tab zmienił high na xhigh, następnie na sesyjne max, a potem na off. Sprawdzono zarówno pole wyboru, jak i settings.json. Pierwsza próba błędnie oczekiwała zapisu max na dysku. Test poprawiono, zachowując sesyjny zakres max.
- KEY-28. Cycle559, `workkey28`, `serve-worktrees.e2e.ts`, 1/1. Cmd+Shift+B w polu sesji CLI otworzyło listę worktree. Enter zmienił gałąź na spare, co potwierdził git branch. Szkic pozostał w polu. Poza tym polem skrót zachowuje działanie panelu szczegółów.

## Cofanie rozmowy

KEY-30. Na Studio Rewind559.app (SHA-256 ade-tauri `89d6698ee6c58aa3060bd1aefb907ff7d7a118685f547bbec9470c48ef143499`) i powyższy CLI przeszły 3/3 scenariusze `bun run e2e e2e/serve.e2e.ts -g 'KEY-30|SES-10|switching model keeps context'` (rew30/log). Dwukrotny Escape w bezczynnym edytorze otwiera listę poprzednich promptów od najnowszego. Test sprawdza nawigację, anulowanie, wybór i komunikat „Rewound the conversation. No files to restore.”. Sąsiednie próby obejmują cofnięcie samej rozmowy, przywrócenie plików i ochronę późniejszych zmian przed nadpisaniem.

## Skróty pola tekstowego

Na Studio użyto Page559.app (SHA-256 ade-tauri `f95ee305bccce3953ac610288b6f03b61fea863c81f899e59580e001d04eb8fd`) i CLI `e8727e5908e24dd141c8ed2475839aeff97d9ddc590e2da7f6b8eff47a3ca5ed`.

- KEY-17. `serve-model-keys.e2e.ts -g KEY-17` (page17/log, 1/1) sprawdza zaznaczenie, usunięcie niezaznaczonego szkicu, dodatkowy Shift i brak wysyłki. `dictation.e2e.ts -g 'Escape and the discard'` (pagevoice17/log, 1/1) sprawdza anulowanie przy Ctrl+C, Esc i przyciskiem, niezmieniony szkic i rozpoczęcie następnego nagrania na symulowanym źródle mowy.
- KEY-26. `serve.e2e.ts -g 'KEY-25|KEY-30'` (page26/log, 2/2) sprawdza odległość od końca po przewinięciu o dwa ekrany, powrocie o jeden oraz po Option+↓. Pole zachowuje fokus i szkic.

## Ustawienia transkryptu w aktywnej sesji

Na Studio `Scroll559.app` (SHA-256 ade-tauri `c492966d86dfdc252cce76e433cad1971351a9ac85d392805a10ba63548929cc`) i CLI `4b924d0f8e287963813f3c0e98f553796f18892c19343cab543dabb401a8fd0f` przeszły 5/5 scenariuszy `bun run e2e e2e/serve.e2e.ts -g 'KEY-25|KEY-21|KEY-16'` (scroll25/log). W `endcli559/cli` dodatkowo przeszło 65/65 prób `cargo test --locked --bin agent -- tui::tests::app:: a_terminal_line_becomes_input_an_image_or_a_failure requests_between_frames_reach_this_computer` (input559.log). W `scrollbindings559/ade` test `transcript_preferences_are_optional_and_replaced_as_a_unit` potwierdził zgodność ze starym dziennikiem i pominięcie niepoprawnego zestawu preferencji.

- KEY-21. Odpowiedź testowego modelu zawiera blok myślenia i wykonanie narzędzia. Przy `expand_tools=true` wynik jest od razu rozwinięty. Dwa Ctrl+O kolejno zwijają i rozwijają go ponownie. Obie wartości `expand_thinking` sprawdzono przy starcie i po ponownym otwarciu, z zachowaniem szkicu.
- KEY-25. Pomiar przesunięcia wierszowego zdarzenia WheelEvent przy `scroll_lines=7` dał siedem wysokości wiersza. PageUp i PageDown przewijają po jednym ekranie. Zdarzenia pikselowe zachowują natywną płynność i bezwładność. Test terminala sprawdza krok myszki i brak przewijania ukrytego transkryptu.

- KEY-16. Próby wyboru pojedynczego słowa z włączonym i wyłączonym `copy_on_select` sprawdzają brak kopiowania przy pustym wyborze. Na Escape559.app (SHA-256 ade-tauri `4a2ef75c890f0d62444794d5f57f99d5e745fbe45fcf79845b49b2766b275ac0`) obie próby dodatkowo przechwyciły natywne zdarzenie Cmd+C z wybranym słowem. Dziennik esc29/log zawiera też nieudaną próbę odrębnego KEY-29. Testy przeglądarki używają pamięciowego schowka. W `copycli559/cli` 66/66 prób z powyższym filtrem (`window2.log`) obejmuje dwa terminale podłączone do jednej sesji. Żądanie kopiowania znaków spoza ASCII otrzymał wyłącznie terminal piszący, potwierdzenie wróciło do interfejsu. Sprawdzono też nieudaną odpowiedź klienta. Nie nadpisywano systemowego schowka użytkownika.

## Wklejanie i anulowanie tury

Na Studio `Paste559.app` (SHA-256 ade-tauri `28e0ebab5752fa91b0ea237a3a0d837f98d1cdb1a8bf4bc0298ab7d753dafab3`) i CLI z próby Scroll559 przeszły 4/4 testy `serve-model-keys.e2e.ts -g 'KEY-08|KEY-17'` (paste08/log) oraz 4/4 `serve.e2e.ts -g 'KEY-29|KEY-16|SES-11'` (paste29/log). W tym wydaniu sprawdzono ponownie kopiowanie Cmd+C. Vitest 2667/2667, TypeScript i oxlint bez błędów (pastecheck559.log).

- KEY-08. W ADE na macOS Ctrl+V przy pustym schowku pokazuje „No image in the clipboard”, po czym dwie kolejne operacje dodają dwa PNG do szkicu pod kolejnymi numerami. Zwykłe wklejanie tekstu przez Cmd+V pozostaje natywne. Test CEF korzysta z kontrolowanych odpowiedzi Clipboard API. Test CLI `clipboard_requests_follow_the_typing_terminal_and_number_only_successful_images` w copycli559/window2.log potwierdza routing do właściwego z dwóch klientów, numerację i brak utraty szkicu po błędzie.
- KEY-29. Wczesne Esc kończy turę i zwraca prompt do pustego pola. Kolejna próba z nowszym szkicem zachowuje go. Pierwsze bezczynne Esc wyświetla podpowiedź, drugie otwiera listę poprzednich promptów, trzecie zamyka ją bez zmiany szkicu. Po pierwszych próbach uwzględniono komunikat anulowania obok wpisu o zakończeniu tury i przerwanie pracy z niepustym polem. Przypadek otwartej ściągi sprawdzono oddzielnie przy KEY-20.
