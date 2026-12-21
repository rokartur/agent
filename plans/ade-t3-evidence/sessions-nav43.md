# Sesje, historia i narzędzia na Studio

Wiersze: SES-01, SES-16, SES-17, SES-22, SESO-03, SESO-04, SESO-12, SESO-13, CMD-27, CMD-40, KEY-06, KEY-22, SET-19, SET-37, CMD-02, SET-01, SET-04, SET-05, SET-22, SET-48, SET-24, SET-25, KEY-05, KEY-09, KEY-15, TOOL-04, TOOL-05, TOOL-06, SESO-06, CHAT-19, CHAT-10, SESO-07

Data: 2026-12-21

Rewizja: kopia robocza na Studio na bazie `0f671972cccd99a23e75447e19194781da4b5e05`, paczki nav42 oraz Linux nav44 z lokalnymi zmianami, ADE 0.1.138, Agent CLI 0.1.142. T3 Code Nightly 0.1.18-nightly.20261220.6517 na `3f4e5a218213c8885d9fe10f2c4478829385e5fc`. Nowsze zmiany CLI spoza kopii są poza wynikiem.

Test: aplikacja z paczki, Playwright przez CDP, osobne katalogi domowe, rzeczywisty proces CLI i sterowany lokalny serwer odpowiedzi modelu. Pliki w [ade/web/e2e](../../ade/web/e2e). W katalogu Studio `/tmp/ade-t3-6517.S7fUck` logi `nav43-sessions.log` i `nav43-linux-sessions.log` dotyczą pierwszej serii, `nav43-verify.log` i `nav43-linux-verify.log` drugiej. Pakiety mają następujące SHA-256.

- macOS arm64 `a422d947dc6fab649b9b6e554af4b77fb7e0e699df238328db0c85c3a9fc6d28`
- Linux aarch64 `dcf9641294d6643a68850de7da050430ceca6ea19cd23a32b295c3c352128a3e`

Wynik: wymienione niżej przypadki funkcjonalne okna przeszły na obu systemach. Pierwsze pełne przebiegi dały po 37/38. Błędy dotyczyły otwierania sesji przed próbą zapisu workflow na macOS i jednoczesnej obecności dwóch kart przed przejściem do szczegółów harmonogramu na Linuksie. Zachowano pierwotne logi. Wynik pojedynczego testu nie oznacza odbioru całego obszaru.

## Rozmowa i wznowienie

| ID | Próba i zaobserwowany wynik |
|---|---|
| SES-01 | `serve.e2e.ts:125,645`. Wybór w terminalu zamknął formularz w oknie. Spóźniona odpowiedź nie zmieniła decyzji. W drugą stronę dwie opcje wybrane w odwrotnej kolejności wraz z własnym tekstem dotarły do CLI raz, w kolejności schematu. Porównanie karty, własnego tekstu i rozmieszczenia opcji zawiera [opis pytań](questions.md) i [zestawienie CLI](serve-e2e.md). |
| SES-16 | `serve-answer.e2e.ts:35`. Po zatrzymaniu pierwszej odpowiedzi na pośredniku i przerwaniu połączenia pole odzyskało edycję i tekst. Po ponownym połączeniu licznik wysyłek nadal wynosił jeden. Dopiero dwuklik po zmianie treści dał drugą wysyłkę, jedno rozstrzygnięcie i wyłącznie nową odpowiedź w modelu. |
| SES-22 | `serve-answer.e2e.ts:76`. Pośrednik opóźnił samo potwierdzenie przez rzeczywisty limit 60 s. Kolejne pingi utrzymały połączenie. Komunikat o niepewnym stanie pozostawił tekst i odblokował pole. Po dostarczeniu potwierdzenia karta zniknęła, licznik odpowiedzi pozostał równy jeden. |
| SES-17 | `migration.e2e.ts:226`. Dla nieznanego formatu odczyt zwrócił komunikat o zgodnej wersji Agenta. Przy czytelnym początku pokazano tylko zgodne rekordy. Próba dopisania do każdego z trzech plików została odrzucona. Po wyjściu wszystkie bajty były identyczne i nie utworzono pliku .corrupt. |
| SESO-03 | `serve.e2e.ts:60,186,245,308`. Indeks okna zachował ID sesji oraz lokalny szkic, który nie trafił do historii CLI. Po przerwaniu w połowie odpowiedzi kolejne powitanie zawierało poprzedni PID, generację i ostatni seq. Zaległa zgoda pojawiła się raz, wszystkie trzy fragmenty pozostały w kolejności. Potwierdzono ponowne otwarcie aktywnej i zapisanej sesji. |
| SESO-04 | `serve.e2e.ts:60,125,559` oraz SES-16. Dwaj klienci wysłali decyzję dla tego samego ID. Obaj dostali dokładnie jedno resolved i plik zawierał jeden wpis. Po restarcie nie było ponownej karty zgody. |
| SESO-12 | `serve.e2e.ts:60` zachowuje działający serwer po wyjściu z aplikacji. W teście `the_session_does_not_inherit_the_windows_open_descriptors` uruchomiony przez ten sam mechanizm proces nie odziedziczył celowo przekazanego do próby deskryptora bez CLOEXEC, mimo że rodzic mógł nadal z niego korzystać. |
| SESO-13 | `permissions::only_local_workspace_windows_can_call_the_registered_commands` sprawdził dokładną równość zbioru komend i ACL, okna main i pop-*, lokalny zakres oraz brak reguł remote i webviews. Test oblicza osobno brakujące i nadmiarowe nazwy. [Wcześniejsza próba importu i korekta ACL](serve-e2e.md). |

Testy Rust na macOS w `nav43-rust.log` obejmują 37/37 testów `cargo test --locked -p ade-core agents::attach::` oraz 1/1 test uprawnień w ade-tauri. Obejmują też pomijanie powtórzonego fragmentu po wznowieniu i pełne odtworzenie od zera.

## Kompozytor i ustawienia

| ID | Próba i zaobserwowany wynik |
|---|---|
| CMD-27, SET-19 | `serve-context.e2e.ts:6,28`. Tab uzupełnił /compact z menu. Pusta sesja zwróciła „Nothing to compact yet.” w terminalu i oknie bez zapytania do modelu. W trakcie pracy kompakcja poczekała, przekazała notatkę do streszczenia i zapisała jeden rekord z cut równym 3. Przy limicie 80 po restarcie w kolejnym żądaniu odczytano streszczenie i dosłowną końcówkę, bez oryginalnego początku i notatki. Domyślne 20 000 potwierdzają [ustawienia](../../cli/src/settings.rs) i [schemat](../../cli/src/settings.schema.json). |
| CMD-40, KEY-06 | Pięć prób `serve-history.e2e.ts` i `serve.e2e.ts:464`. Ctrl+R otworzył ten sam panel co /history. Escape zachował szkic. Wyszukiwanie objęło starsze strony i inne projekty. Enter przywrócił prompt z podziałem wierszy. Strzałki w polu odtwarzały wiadomości tego wątku ze wzmiankami. Po edycji szkic nie był zastępowany. [Porównanie historii](serve-e2e.md). |
| SET-37 | `serve-commands.e2e.ts:520`. Przed zmianą model nie otrzymał Code. Po włączeniu i wyłączeniu sprawdzono zapis w settings.json i obecność, potem brak narzędzia w kolejnych żądaniach. Sama komenda nie trafiła do wiadomości. Uzupełnienie w [próbach ustawień](settings-nav43.md). |
| KEY-22 | W terminalu macOS po Ctrl+L pojawił się ponownie wcześniejszy prompt. Próba czytała wyłącznie dane PTY po skrócie. Wiersz dotyczy wyłącznie terminala. |

[Skrypt PTY](keys-nav43.py) uruchomiono na Studio przez `python3 -Bu plans/ade-t3-evidence/keys-nav43.py "$PWD/cli/target/debug/agent"`. CLI miało SHA-256 `16a3bff07e8cb419d190740b2ea5d9a98379cfb2703562d7556581d6658dd554`. Log `nav43-keys1.log` potwierdza także cofanie, ruch po słowach i liniach, usuwanie, edycję ż🍐ab, ściągę i wyjście z terminala. Wiersze KEY-10–14 i KEY-18–20 pozostają otwarte do osobnego sprawdzenia zachowania okna.

## Ustawienia i nowa sesja

Na Studio przeszło 68/68 wybranych testów CLI w `nav43-cli-rust.log`. Polecenie w katalogu cli to `cargo test --locked --bin agent -- settings::tests:: tools::hashline::tests:: tui::editor::tests:: a_before_tool_hook_that_fails_refuses_the_call_in_every_mode`.

- CMD-02, SET-04, SET-05. Próby `serve-picker.e2e.ts:17,81,117` w drugiej serii pokazały anulowanie, oczekiwanie na koniec aktywnej tury, nowy identyfikator przy niezmienionym katalogu, przywrócenie modelu first i wysiłku low po wyborze second i high. Nowy plik zawierał dwa komunikaty. Poprzedni kontekst nie trafił do żądania, a /resume otworzyło stary wątek z poprzednim modelem. Na zrzucie `nav43-verify/shots/clear-boundary-1100-light.png` linia „New session” jest wyśrodkowana nad pierwszym nowym promptem, jak w [próbie wzorcowej T3](serve-e2e.md#L430). Obecność poprzednich wiadomości nad linią potwierdza test kolejności DOM. Na starcie CLI wczytuje ustawienia przez reset_to_defaults przed flagami. Test `with_defaults_set_model_and_thinking_changes_stay_out_of_the_file` potwierdził zachowanie obu kluczy podczas zapisu.
- SET-01. Test `a_trusted_project_layers_its_allowed_keys_and_can_only_tighten_permissions` sprawdził nadpisanie ustawień w podkatalogu i pliku lokalnym, odrzucenie permissions.allow i pozostałych niedozwolonych kluczy wraz z pełnym tekstem ostrzeżeń. Zestaw kluczy kontroluje parity.py. W `serve-controls.e2e.ts:308` z pierwszej serii odmowa, zaufanie i jego cofnięcie zmieniały rzeczywiste instrukcje, komendy i wykonywanie hooków.
- SET-22. Test `model_window_beats_provider_window_beats_catalog` zwrócił kolejno 1 000 000 z katalogu, 200 000 dla modelu z własną wartością i 400 000 dla drugiego modelu tego dostawcy. W `serve-commands.e2e.ts:435` sprawdzono granice w oknie i usunięcie nadpisania przez auto.
- SET-48. W `tool-settings.e2e.ts:73,130` zapis odczytano z pliku, a błędna reguła nie zmieniła bajtów. W [próbie CLI](settings-nav43.py) wykonano 22 wywołania i cztery pary dodatkowych odczytów. Hook otrzymał plik z nazwą narzędzia, argumentami i katalogiem. Kod 0 pozwolił na utworzenie pliku. Kod 1 i przekroczenie limitu po 10,027 s zapobiegły wykonaniu polecenia. W ask, accept edits, auto i full access pasujący odczyt zwrócił modelowi wynik hooka bez treści pliku. Drugi odczyt przeszedł bez wywołania hooka. Log `nav43-hooks-modes.log`.

## Umiejętności i prompty

Test `serve-controls.e2e.ts:267` w `nav44-mac-retry.log` na paczce macOS nav42 porównał domyślną kolejność i jawne pierwszeństwo katalogu domowego. W obu przypadkach okno pokazało jeden wiersz orchard. Wyłączenie usunęło tę nazwę z komend udostępnianych oknu i jej opis z rzeczywistego promptu systemowego następnego żądania. Pozostałe umiejętności były dostępne. Włączenie przywróciło nazwę i opis. Przy takim samym identyfikatorze w obu źródłach sprawdzono obecność wybranej treści i brak treści konkurencyjnej zarówno dla /skill:orchard, jak i /prompt:harvest. CMD-34 nadal wymaga osobnego sprawdzenia ukrywania w konkretnym projekcie i środowisku.

## Edycja tekstu i plików w nav44

- KEY-05, KEY-09, KEY-15. Po próbach w PTY i nawigacji historii oraz menu na Studio uruchomiono dodatkowo [edycję szkicu](../../ade/web/e2e/serve-history.e2e.ts#L211). Z drugiej linii kursor przeszedł do pierwszej i z powrotem bez zmiany tekstu. Dwa ruchy w lewo i Backspace usunęły całe 🍐 z ż🍐ab. Cmd+Z przywróciło tekst. Delete, ruch w prawo i wpisanie ł dały żałb. Historia i liczba żądań modelu nie zmieniły się.
- TOOL-04, TOOL-05, TOOL-06. [Próby CLI](settings-nav43.md) obejmują zakres, pusty zamiennik, obie strony kotwicy, odrzucenie po zmianie pliku, brak lub wiele trafień i wycofanie całej paczki. Dodatkowo [test panelu zmian](../../ade/web/e2e/serve-worktrees.e2e.ts#L563) przeprowadził Read, InsertLines, ReplaceLines i Edit z rzeczywistym CLI. Sprawdził zawartość przed zgodą, po zezwoleniu i wspólną różnicę w /changes. Wyniki obu testów na macOS są w nav44-mac-retry.log.

## Niezawodność serii

W nav43-verify.log przeszło 59/66 prób macOS. W powtórkach nav44-mac-retry.log i nav44-voice.log przeszło 11/11 oraz 2/2, w tym import, ponowne nadanie tytułu, pamięć, przeładowanie umiejętności, RTK i dwie próby głosu. Zachowano pierwotne limity czasu. Powtórka nie rozstrzyga przyczyny opóźnień. Z 61/66 na Linuksie trzy błędy przypadły na oczekiwanie końca tury w serve-command-fixture.ts, jeden na brak mikrofonu testowego i jeden na SIGTRAP Chromium. Dla próby układu przycisku ustawiono symulowane dyktowanie tylko w jej środowisku. Dostępność urządzenia ma osobny test.

## Formularze i zatrzymywanie kolejki

Na macOS nav44-forms.log miał 16/18. W [question.e2e.ts](../../ade/web/e2e/question.e2e.ts) wybór wszystkich przycisków aria-expanded obejmował także menu. Ograniczono go do kontrolki zwijania pytania. Na 580 × 440 trzeba najpierw rozwinąć kompozytor przyciskiem Expand composer. W nav44-questions.log przeszło 13/13, w tym 10 prób z tego pliku.

- SESO-06. Sprawdzono dokładne pola odpowiedzi ACP, wybór pojedynczy i wielokrotny, treść własną, pominięcie, odmowę i anulowanie. Dwa identyczne ID w innych sesjach nie mieszały odpowiedzi. Kontrolowano stan następnego kroku, prywatne pola po powrocie, zapis na dysku, błędne dane i ponowienie po niedostarczeniu odpowiedzi. Na małej szerokości obie akcje pozostają dostępne. [Porównanie z T3](questions.md).
- CHAT-19. [Próba zimnego startu](../../ade/web/e2e/thread.e2e.ts#L389) blokuje proces przed uzgodnieniem ACP. Po Stop i zwolnieniu blokady sprawdza jedną wiadomość w rozmowie i drugą nadal w kolejce. Dopiero Resume thread uruchamia następną turę. Pierwotne oczekiwanie automatycznej wysyłki dwukrotnie nie przeszło. Odpowiadało opisowi SES-15, sprzecznemu z CHAT-19 i docs/user/composer.md wzorca. Zachowano zachowanie T3. SES-15 pozostaje otwarte.

## Szkice po ponownym uruchomieniu i odmowie wysyłki

W nav44-drafts3.log na macOS przeszły [obie próby](../../ade/web/e2e/thread.e2e.ts#L448). W CHAT-10 zapisywano różne teksty w dwóch sesjach. Sprawdzono indeks pierwszej, pusty edytor drugiej, powrót i oba teksty po zamknięciu procesu i ponownym uruchomieniu. W SESO-07 użyto ścieżki do nieistniejącego agenta. Samo otwarcie pokazywało już błąd startu, więc sprawdzono przyrost liczby komunikatów po Enter. Po odrzuceniu pozostał tekst i jeden gotowy załącznik notes.md.

## Linux ARM64 nav44

Obie kolejności /skills i /prompt przeszły także na Linuksie w nav44-linux.log. W nav44-linux-retry.log przeszły testy KEY-05, KEY-09, KEY-15 (Ctrl+Z), TOOL-04–06, obie próby wyboru sesji oraz odrzucanie i dodawanie plików. Sprawdzono osobno rzeczywistą dostępność dyktowania i układ z mikrofonem testowym. W obu seriach po 7/7.

## SESO-06 po wyłączeniu autouzupełniania

Na Linuksie w nav44-linux-menu.log test question.e2e.ts:317 wykrył w pliku sesji CEF niewysłaną testową odpowiedź tekstową. Wyłączono autouzupełnianie również dla zwykłych odpowiedzi w question-form.tsx. Zachowano kontrolę plików po zamknięciu procesu w UTF-8 i UTF-16 oraz dodano sprawdzenie atrybutu pola. Próby 317 i 373 przeszły na Linuksie w nav47-linux2.log i nav48-linux.log oraz na macOS w nav48-accept.log. W nav48-retest.log na macOS pierwsza próba przeszła jeszcze trzykrotnie. Wynik dotyczy badanych profili i tej wersji CEF.
