# Ustawienia i narzędzia na Studio

## Próba z rzeczywistym CLI

Mac Studio, macOS 27.3 (26C62), CLI 0.1.142, SHA-256 `16a3bff07e8cb419d190740b2ea5d9a98379cfb2703562d7556581d6658dd554`. W katalogu `/tmp/ade-t3-6517.S7fUck/nav43-set` wykonano [settings-nav43.py](settings-nav43.py) poleceniem `HOME=$PWD/home python3 settings-nav43.py ../src/cli/target/debug/agent`. Wynik `PASS 17` oznacza jeden przebieg z 17 wywołaniami narzędzi. SHA-256 `run.log` wynosi `d83c33aad440d462d4e76257eaec5ec40baebca2ddc5781c5a460bd7acfee9ab`.

Test tworzy nowy HOME i katalog pracy. Lokalny serwer HTTP symuluje odpowiedzi dostawcy Messages, czyta następne żądanie i sprawdza identyfikator wyniku. CLI samodzielnie wybiera dostawcę z ustawień, wykonuje operacje i przekazuje wyniki. Asercje badają również zawartość pliku po operacji. Test nie otwiera okna ADE.

| ID | Oczekiwanie i wynik |
|---|---|
| SET-02, SET-49 | W każdym żądaniu do lokalnego dostawcy działał wybór `fixture/first` jako `first`. Nie sprawdzono pozostałych API, presetów ani zapisu przez picker. |
| TOOL-03, TOOL-05 | 1–4. Write utworzył trzy wiersze. Dwa trafienia dały `E_AMBIGUOUS`. Brak drugiej frazy w pakiecie dał `E_NO_MATCH` i zachował nawet pierwszy wiersz objęty zmianą. Jednoznaczna edycja zmieniła wyłącznie `green` na `lime`. |
| TOOL-01, TOOL-04, TOOL-06 | 5–15. Read zwrócił czteroliterową kotwicę. Po zewnętrznej zmianie pliku obie próby zapisu dały `E_STALE_ANCHOR` i pozostawiły plik bez zmian. Po ponownym Read udało się wstawić tekst przed linią, usunąć wstawioną linię, dopisać tekst po linii i zastąpić cały zakres jednym wierszem `merged`. |
| SET-10, TOOL-01 | 16. Reguła `Read(.env*)` odmówiła odczytu `.env.test`. Wynik dla modelu nie zawierał znacznika z pliku. |
| SET-48, TOOL-02 | 17. Hook Bash odczytał nazwę narzędzia, argumenty i katalog z `{call}`. Kod 1 zwrócił modelowi `hook-refused` i plik `blocked` nie powstał. W powtórce kod 0 przepuścił polecenie, a po 10,027 s hook bez wyniku zablokował drugie. Kolejne wywołania Edit sprawdziły zamianę w zakresie kotwic i dwie udane edycje naraz. |

W pierwszej próbie z `--accept-edits` po odrzuceniu InsertLines kolejna kotwica nie wskazywała już pliku. Tryb drukowania zakończył operację, bo nie mógł zapytać o zgodę. Powyższy przebieg używa `--full-access` na profilu tymczasowym do sprawdzenia obu błędów kotwic oraz niezależnej od trybu odmowy przez regułę i hook.

## Powtórzenie na Studio

W `nav43-hooks-modes.log` przeszły 22 wywołania w pierwszym scenariuszu oraz po dwa odczyty dla ask, accept edits, auto i full access. W każdym trybie model dostał wynik hooka dla pasującej ścieżki, a drugi plik odczytał bez hooka. W `nav43-cli-rust.log` zaliczono 68 testów CLI. [Bieżące wyniki okna i ustawień](sessions-nav43.md).

## Dowody okna z wcześniejszych paczek

Poniższe wyniki dotyczą wskazanych paczek. Nowsze próby na nav42 opisano oddzielnie. Wzorzec T3 Code Nightly 6517, SHA `3f4e5a218213c8885d9fe10f2c4478829385e5fc`.

| ID | Dowód i granice |
|---|---|
| SET-04, SET-05, SET-19 | [nav15-picker i nav15-context](serve-e2e.md#L440), [wybór](../../ade/web/e2e/serve-picker.e2e.ts#L117), [kompakcja](../../ade/web/e2e/serve-context.e2e.ts#L28). Po tymczasowej zmianie na second i high nowa sesja użyła first i low. Przy 80 tokenach zapisano `cut: 3` i zachowano końcówkę po restarcie. To nie sprawdza edytora wartości domyślnych. |
| SET-14, SET-15 | [Wyniki Voice 6/6 i voice-settings 1/1](media.md#L282), [wybór głosu](../../ade/web/e2e/voice-settings.e2e.ts). Panel pokazał domyślny model i zapisał tiny oraz pl bez utraty wcześniejszych kluczy. Silnik i bajty modelu były symulowane. Brakuje tu Windows i rzeczywistej transkrypcji Video. |
| SET-22, SET-27, SET-28, SET-37 | [nav8, zrzuty i wyniki](serve-e2e.md#kontekst-i-ustawienia-rozmowy), [test](../../ade/web/e2e/serve-commands.e2e.ts). Sprawdzono okno modelu 100k–1M i auto, oba zestawy poziomów stylu i błędny poziom. Dla SET-37 potwierdzono cały cykl bez Code → Code → bez Code w żądaniach z trzech tur oraz plik ustawień. Dostęp przez `/code-mode`. |
| SET-01, SET-24, SET-25, TOOL-21 | [nav14-side-skills](serve-e2e.md#L371), [test](../../ade/web/e2e/serve-controls.e2e.ts#L259). Obie kolejności konfliktów wskazały właściwą umiejętność. Wyłączenie i przywrócenie zmieniło tylko wybrany klucz. Pełną listę kluczy i prompt po wyłączeniu sprawdzono w [kolejnej serii](sessions-nav43.md). |
| SET-26 | [Testy strony Tools i CLI](tool-settings.md#dowody) sprawdzają plik i IPC. [Test UI](../../ade/web/e2e/tool-settings-ui.e2e.ts) przełącza Code i MCP, nie sprawdza ustawień pojedynczej wtyczki. |

## Dalsze sprawdzenia

- SET-03, SET-06–09, SET-11–13, SET-16–18, SET-20–21, SET-23, SET-29–36, SET-38–47, SET-50–53 wymagają oddzielnych prób skutku ustawienia. [settings.e2e.ts](../../ade/web/e2e/settings.e2e.ts) sprawdza plik `.agents/app/settings.json`. Wyniku nie można przenieść na `.agents/settings.json`.
- TOOL-01–03 wymagają jeszcze kontroli kart sesji i zmian w oknie. Dla TOOL-04–06 w nav44 dodano próbę edycji z potwierdzeniem w oknie i odczytem /changes. Dla TOOL-07–18 częściowe pokrycie dają [panele](../../ade/web/e2e/serve-panels.e2e.ts), [cele](../../ade/web/e2e/serve-controls.e2e.ts), [zadania](../../ade/web/e2e/serve-tasks.e2e.ts) i [workflow](../../ade/web/e2e/serve-workflows.e2e.ts). Operacja w panelu nie sprawdza automatycznie kontraktu każdego narzędzia modelu.
- TOOL-19–31 wymagają oceny osobnych wyników Page, pytań, umiejętności, worktree, wyszukiwania, mediów, skryptów i MCP. Sam wpis na liście narzędzi nie potwierdza wykonania. Żadnego z tych wierszy nie zamyka ten przebieg.
