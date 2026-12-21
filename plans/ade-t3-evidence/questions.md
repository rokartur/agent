# Formularze pytań agenta w oknie (SES-06)

SES-06 oznacza tu wiersz „Formularze pytań” z [sessions.md](sessions.md), a nie wiersz o tym samym numerze w `plans/ade-t3-parity.md`. Punktem odniesienia jest T3 Code Nightly 0.1.18-nightly.20261220.6517, 3f4e5a218213c8885d9fe10f2c4478829385e5fc, czytany z publicznego kodu w `apps/web/src/components/chat/ComposerPendingUserInputPanel.tsx`, `ComposerBanner.tsx`, `ComposerPrimaryActions.tsx`, `apps/web/src/pendingUserInput.ts` i `packages/provider-acp/src/server/elicitationForm.ts`. Komponenty pochodzą z @rokartur/ui 6.0.1: `Button`, `Input`, `Kbd`, `Markdown`, `ScrollArea`, `Textarea`.

Stan wyjściowy: `singleChoice` w `ade/web/src/thread.ts` przyjmował formularz z jednym polem, a CLI wysyła co najmniej dwa (`q0` i `q0_typed`). Pytanie CLI było więc w oknie widoczne tylko jako przycisk Decline.

## Wyniki oczekiwane zapisane przed implementacją

Przed drugą rundą, 20 grudnia na Studio, zestawiono `nav16` z działającym T3 Code 6517. W obu oknach wybrano Blue i Red, po czym wpisano Violet. Oczekiwane są poniższe zachowania.

- Pytanie otwiera jeden edytor odpowiedzi. Przy 720 × 620, 1100 × 780 i 1440 × 900 px karta z trzema opcjami ma 344,75 px wysokości i kończy się 20 px nad dolną krawędzią. Pole ma 54 px wysokości, każdy wiersz opcji 50 px, a przyciski Submit i Stop po 28 px. Gdy wąskie okno albo długie pytanie wymaga przewijania, żadna akcja nie może zostać zasłonięta.
- Szkic głównej rozmowy jest zachowany. Osobny przycisk pozwala pisać wiadomość do kolejki bez odrzucania pytania. Po powrocie do odpowiedzi jej tekst i wybory pozostają. Przejście do pytania o stałych odpowiedziach odsłania główny edytor.
- Agent CLI obsługuje kilka wyborów i tekst równocześnie. Zachowujemy wszystkie trzy wartości pomimo odznaczenia przez T3 obu opcji podczas wpisywania Violet. Dane wychodzą dopiero po wysłaniu, raz, w kolejności ze schematu.
- Pytanie z własnym tekstem przyjmuje pliki i obrazy osobno dla każdego kroku. Limit 100 sztuk dotyczy całego zestawu. Obowiązuje 10 MiB na obraz i 50 MiB na plik. Wysyłka czeka na zakończenie przesyłania. Błąd, usunięcie niechcianego pliku, zmiana pytania i odłączenie nie mogą gubić pozostałych danych.
- Nie pokazujemy możliwości dołączenia plików do zgody, sekretu ani odpowiedzi bez pola tekstowego. Starszy host musi wyjaśnić brak obsługi. Zwykła odpowiedź pozostaje dostępna. Prywatne dane nie mogą trafić na dysk. Rezygnacja i rozstrzygnięcie w terminalu kończą oczekiwanie i nie przekazują plików z niedokończonego szkicu.

| Ścieżka | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| Pytanie CLI z jednym wyborem (`q0`, `q0_typed`) | Opcje z opisami, nic nie jest zaznaczone ani sfokusowane. Wybór wysyła `q0` z etykietą opcji. | Własny tekst wygrywa z wyborem i trafia do `q0_typed` bez spacji na końcach. Wybór po wpisaniu tekstu odkłada tekst i nie wysyła formularza sam. |
| Pytanie wielokrotne (`q1` jako tablica) | Zaznaczenia zostają obok własnego tekstu. `q1` niesie etykiety w kolejności opcji ze schematu, `q1_typed` tekst. | Drugie naciśnięcie odznacza opcję. Przytrzymany klawisz przełącza raz. |
| Kilka pytań w jednym formularzu | Jedno pytanie naraz z licznikiem `1/3`, Previous wraca do wcześniejszych odpowiedzi. | Następne pytanie zaczyna z pustym polem i od góry przewijanego obszaru. |
| Pominięcie | Pytanie bez odpowiedzi nie ma wpisu w `content`. Wszystkie pominięte dają `{action: "accept", content: {}}`, co CLI czyta jako odmowę. | Pole wymagane przez schemat blokuje przejście dalej. |
| Decyzja o planie (`next`, wymagane) | Żadna opcja nie jest domyślna, przycisk wysyłania jest wyłączony, Enter niczego nie wysyła. | Brak pola własnej odpowiedzi, bo schemat go nie ma. |
| Decline i zamknięcie | Decline wysyła `{action: "decline"}`, krzyżyk `{action: "cancel"}`. | Zaczęta odpowiedź nie trafia ani do agenta, ani do historii. |
| Pola ACP i MCP | Tekst, liczba, liczba całkowita, e-mail, URI, data, data z czasem, boolean, `enum` z `enumNames`, `oneOf`, tablica z `anyOf` lub `enum`. Wartości wychodzą w typie pola. | Błąd nazywa, co wpisać, zostaje na swoim pytaniu i nie cytuje odpowiedzi. Domyślna wartość schematu nie zaznacza wyboru, zgody ani sekretu. |
| Sekret (`writeOnly` albo `format: "password"`) | Pole maskowane, wartość wychodzi dokładnie tak, jak ją wpisano. | Wartości nie ma w atrybutach ani w tekście strony, w stanie Reacta, w magazynach przeglądarki ani w dzienniku sesji. |
| Zgoda (boolean) | Yes i No bez zaznaczenia, wymagana zgoda czeka na wybór. | `default: true` nie odpowiada za użytkownika. |
| Wysyłka | Jedno kliknięcie, Enter lub cyfra daje jedną odpowiedź. | Podwójne kliknięcie i przytrzymany Enter nie wysyłają drugiej. |
| Nieudana wysyłka | Formularz zostaje otwarty z odpowiedziami i komunikatem, co się stało i co zrobić. | Ponowienie wysyła raz. |
| Zmiana pytania | Nowe żądanie agenta pokazuje własny formularz bez niczego z poprzedniego. | Dotyczy także formularza o tej samej treści pod innym kluczem żądania. |
| Pola, których okno nie pokaże | Formularz wymienia je z nazwy i daje tylko Decline. | Zagnieżdżony obiekt, tablica bez listy wartości, pole bez typu. |

## Najpierw test

Oba zestawy jednostkowe powstały przed kodem i zawiodły na jego braku:

- `bunx vitest run src/question.test.ts` → `Error: Cannot find module './question'`
- `bunx vitest run src/question-form.test.ts` → `Error: Cannot find module './question-form'`

Jedna poprawka przyszła później tą samą drogą. Test „a default the field cannot show is not sent unseen” zawiódł, bo domyślna wartość pola daty trafiała do odpowiedzi, choć pole przeglądarki pokazywało pusty prostokąt. Po zmianie data i data z czasem nie biorą wartości domyślnej.

W pierwszej próbie oba moduły przeszły 33 testy. Stan po dodaniu obsługi przełączeń i testów spakowanej aplikacji opisano poniżej.

## Pliki

| Plik | Zawartość |
|---|---|
| [question.ts](../../ade/web/src/question.ts) | Schemat → pytania, szkic odpowiedzi, walidacja, wynik ACP. Bez Reacta. |
| [question-form.tsx](../../ade/web/src/question-form.tsx) | `QuestionForm({ owner, requestKey, message, schema, onReply, enterSends? })`. Identyfikator sesji i klucz żądania oddzielają szkice, nawet gdy dwa procesy numerują swoje pytania od 1. |
| [question.test.ts](../../ade/web/src/question.test.ts), [question-form.test.ts](../../ade/web/src/question-form.test.ts) | 25 i 8 testów. Komponent jest renderowany do statycznego HTML, bo vitest działa tu bez DOM. |
| [question-drafts.ts](../../ade/web/src/question-drafts.ts), [question-drafts.test.ts](../../ade/web/src/question-drafts.test.ts) | Pamięć odpowiedzi na czas oczekiwania, wymiana między oknami i usuwanie po zakończeniu pytania. |
| [question.e2e.ts](../../ade/web/e2e/question.e2e.ts) | Osiem testów ze skryptowanym agentem i jeden test z rzeczywistym procesem `agent serve`. |
| [question-agent.ts](../../ade/web/e2e/question-agent.ts) | Skryptowany agent ACP dla tych testów. |

## Schemat a pytania

| Pole schematu | Pytanie | Co wychodzi w `content` |
|---|---|---|
| `string` z `oneOf` albo `enum` | Jeden wybór | Wartość opcji pod nazwą pola. |
| Sąsiednie `<pole>_typed`, `<pole>__other`, `<pole>_other` (zwykły, niewymagany `string`) | Pole własnej odpowiedzi tego pytania, nie osobne pytanie | Tekst pod nazwą pola towarzyszącego; przy jednym wyborze zamiast wyboru, przy wielu obok niego. |
| `array` z `items.anyOf`, `items.oneOf` albo `items.enum` | Wiele wyborów | Tablica wartości w kolejności opcji; pusta tylko dla pola wymaganego. |
| `boolean` | Yes i No | `true` albo `false`. |
| `number`, `integer` | Pole liczby | Liczba; `minimum` i `maximum` sprawdzane. |
| `string` z `format` `email`, `uri`, `date`, `date-time` | Pole jednej linii | Tekst; `date-time` jako ISO 8601. |
| `string` | Pole tekstu | Tekst; `minLength` i `maxLength` sprawdzane. |
| `writeOnly: true` albo `format: "password"`, także na polu towarzyszącym | Pole maskowane | Tekst bez przycinania. |
| Bez `properties` | Potwierdzenie z przyciskiem Accept | `{}`. |
| Inne | Wymienione jako nieobsługiwane | Tylko Decline. |

Nagłówkiem pytania jest `title`, tekstem `description`, a gdy jej brak, wiadomość żądania. Wiadomość pojawia się osobno tylko wtedy, gdy pytania mają własne opisy i nie jest ona ich złączeniem, jak w formularzu CLI.

## Odwzorowanie T3 Code

Z kodu T3 przeniesione są liczby i zachowania:

- Baner nad kartą odpowiedzi: wcięcie 22 px z obu stron, górne narożniki 16 px, zakładka 17 px pod kartę, wiersz nagłówka 36 px, treść 26 px od krawędzi banera, przewijanie do `min(24rem, 40dvh)`.
- Opcja: odstęp 10 px, znacznik 16 px, etykieta 14 px pogrubiona, opis 11/16 px, skrót w polu 20 × 24 px po prawej.
- Opcje są przyciskami z `aria-pressed`, a nie grupą radio, bo strzałka w grupie radio zaznacza, a zaznaczenie jednego wyboru przechodzi dalej.
- Jeden wybór przechodzi dalej po 200 ms, z ostatniego pytania wysyła formularz. Fokus zostaje przy opcjach albo przy polu, zależnie od tego, gdzie był.
- Cyfry 1–9 zaznaczają opcje. Z pola odpowiedzi i z kompozytora potrzebny jest Option (na macOS także Control), a podpowiedzi klawiszy pokazują wtedy modyfikator. Powtórzenia przytrzymanego klawisza są pomijane.
- Nagłówek zwija pytanie; zwinięte nie przyjmuje cyfr. Teksty przycisków i podpowiedzi są te same: „Next question”, „Submit answer”, „Submit answers”, „Submitting...”, „Previous”, „Dismiss question without answering”.

Zamierzone różnice:

- Pole odpowiedzi zajmuje miejsce głównego edytora. Własny szkic głównej rozmowy pozostaje zamontowany i wraca po użyciu „Write a follow-up” lub po zamknięciu formularza.
- Tekst odłożony przez wybór opcji wraca przyciskiem „Use it instead”. T3 przenosi go do szkicu kompozytora.
- Wiele wyborów zachowuje zaznaczenia razem z własnym tekstem, bo tak czyta je `form_answers` w CLI. T3 traktuje tekst jako zastąpienie.
- Decline (odmowa ACP) i krzyżyk (anulowanie ACP) to dwa osobne przyciski.
- Cyfry bez modyfikatora działają w tym wątku, w którym jest fokus. Okno pokazuje wątki obok siebie, więc każdy formularz bierze tylko swoje klawisze; poza wątkami odpowiada pierwszy widoczny.
- Błąd na karcie odpowiedzi ma kolor o zmierzonym kontraście 5,6:1 w jasnym i 6,3:1 w ciemnym motywie. Sam `text-danger` daje na jej tle 4,3:1 w jasnym motywie, poniżej progu 4,5:1.

Pierwsze pomiary opierały się na kodzie T3. Drugą rundę przeprowadzono w rzeczywistych oknach T3 Code 6517 i ADE na Studio.

## Klawiatura i dostępność

Formularz niczego nie fokusuje przy otwarciu. Tab przechodzi przez nagłówek, zamknięcie, przewijany obszar (nazwany „Question and its options”), opcje, pole, Decline, Previous i wysyłkę. Strzałki w górę i w dół przenoszą fokus między opcjami bez zaznaczania. Enter w polu przechodzi dalej; gdy kompozytor ma ustawione łamanie linii Enterem, wysyła Cmd lub Ctrl z Enterem, a Shift z Enterem zawsze łamie linię. Enter w trakcie kompozycji IME jest pomijany.

Sekcja ma nazwę „Question from the agent” i `aria-busy` w trakcie wysyłki. Zmianę pytania ogłasza region `aria-live` („Question 2 of 3”). Grupa opcji jest opisana tekstem pytania, błąd ma `role="alert"` i jest powiązany z polem przez `aria-describedby`, pole dostaje `aria-invalid` i `aria-required`. axe-core nie zgłasza niczego w 12 stanach: pierwsze pytanie, wiele wyborów z tekstem, błąd pola, plan, formularz nieobsługiwany i potwierdzenie, każdy w jasnym i ciemnym motywie, oraz z komunikatem o nieudanej wysyłce.

## Sekrety

Pole sekretu jest niekontrolowanym `input type="password"` z `autocomplete="off"`. React zapisuje wartość pola kontrolowanego do atrybutu `value`, więc wpisany tekst żyje tylko w referencji; stan trzyma znak zastępczy. Referencja jest czyszczona po udanej wysyłce i przy odmontowaniu. Wybór opcji zamiast wpisanego sekretu usuwa go bez możliwości przywrócenia. Komunikaty walidacji nie cytują odpowiedzi.

Po stronie Rusta `event::without_secrets` zapisuje `[secret]` dla pól `writeOnly` i `format: "password"`. Test E2E sprawdza oba oznaczenia: dziennik sesji, HTML strony, `localStorage`, `sessionStorage` i każdy plik w katalogu domowym testu, także profil przeglądarki, po zamknięciu aplikacji.

## Zakres symulacji

[Skrypt Node](../../ade/web/e2e/question-agent.ts) uruchamiany przez aplikację jako dostawca ACP obsługuje `initialize`, `session/new`, `session/prompt` i `elicitation/create` przez stdio. Formularze CLI i planu pochodzą z `question_form` i `approve_plan` w `cli/src/acp.rs`. Testowane są rzeczywiste okno CEF, IPC, `ade-core`, kolejka żądań, redakcja sekretów oraz dziennik sesji. Dane i odpowiedzi agenta są syntetyczne. Każdy test używa oddzielnego profilu. Ostatni test otwiera rzeczywistą sesję `agent serve` ze skryptowanym modelem i odłącza transport okna. Jego wyniki należą do [zestawu integracji sesji](serve-e2e.md).

Skrypt agenta został uruchomiony osobno pod Node i pod Bun z liniami ACP na wejściu: dziesięć sprawdzeń, wszystkie zgodne.

## Powrót do niedokończonego formularza

Szkic pytania istnieje w pamięci, dopóki żądanie czeka na odpowiedź. Okno przechowuje identyfikator sesji, klucz żądania, schemat i treść pytania, numer kroku oraz zwykłe odpowiedzi. Przy odłączeniu karty drugie okno pobiera bieżącą kopię przez `BroadcastChannel`. Po zmianie schematu, odpowiedzi z innego klienta lub zakończeniu tury poprzednia kopia jest usuwana. Wpisy z pól oznaczonych `writeOnly` lub `format: "password"` nie wchodzą do kopii. Po opuszczeniu formularza należy je wpisać ponownie. Zamknięcie całej aplikacji usuwa z pamięci wszystkie niewysłane odpowiedzi na pytania.

Próby wykonano na Mac Studio z macOS 27.3 arm64 i Bun 1.5.0. Sumy kontrolne pakietów C, D, E i F są w [wykazie wersji i testów migracji](migration.md). Zachowanie klawiatury porównano z kodem `ComposerPendingUserInputPanel.tsx` i `pendingUserInput.ts`. Poniższe wyniki dotyczą działania.

| ID | Źródło | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |
|---|---|---|---|---|---|
| QST-01 | `ComposerPendingUserInputPanel.tsx` | Zmień sesję w drugim kroku i wróć. Klawisze strzałek zmieniają fokus, Enter i spacja potwierdzają wybór. Własny tekst i wybory pozostają w tej samej sesji. | Pytanie nad edytorem | zweryfikowane | Na C po powrocie widoczny był pusty krok 1. Na D `two sessions with the same request id` przeszedł, obejmując też klawiaturę, kontrolę zaznaczeń, kolejne żądanie o tym samym formularzu i brak poważnych zgłoszeń axe po odtworzeniu. |
| QST-02 | `question.ts`, `ade/core/src/event.rs` | Wpisz zwykły tekst i sekret. Po zmianie sesji wróć do pola prywatnego. Pole jest puste, pozostałe odpowiedzi nadal czekają. | Pytanie nad edytorem | zweryfikowane | Na C znikał też zwykły tekst. Na D `a private answer must be retyped` potwierdził przywrócenie adresu testowego, pusty PIN i brak zapisu obu wartości w profilu po odmowie. |
| QST-03 | `pendingUserInput.ts` | Odłącz kartę w trakcie wyboru wielu odpowiedzi. Dokończ wpisywanie w drugim oknie i po jego zamknięciu wyślij odpowiedź jednokrotnie. | Karta czatu | zweryfikowane | Na C odłączone okno otwierało początek formularza. Na D `popping the chat out and back` potwierdził krok, tekst i wybory w obie strony. Skrypt ACP oraz dziennik dostały dokładnie jeden wynik. |
| QST-04 | `ComposerPendingUserInputPanel.tsx`, `composer.tsx` | Przejdź do poprzedniego kroku i kliknij Dalej. Przy długiej treści sprawdź też zwijanie wierszy i przewijanie w wąskim oknie. | Układ kompozytora | zweryfikowane | W wersji `nav3` przy 1100×780 formularz wiadomości zasłaniał środek przycisków kroku 2 przy y = 644,7 px. Na E `the CLI's questions` przeszedł w 4,8 s. Na D `long narrow questions` przeszedł w 580×440. |
| QST-05 | `ComposerPendingUserInputPanel.tsx` | Podczas składania znaków i przy przytrzymanym klawiszu cyfra nie wybiera odpowiedzi. Zwinięcie jednego kroku nie ukrywa kolejnego kroku. | Formularz, klawiatura | zweryfikowane | Na D `composing and repeating digits` potwierdził ignorowanie obu rodzajów zdarzeń i odtworzył błąd `aria-expanded=false` po przejściu dalej. Na E błąd nadal występował. Na F test przeszedł w 3,2 s. Zdarzenia składania znaków są syntetyczne. Próba z systemowym IME pozostaje osobnym sprawdzeniem. |
| QST-06 | `question-drafts.ts` | Otwórz dwa widoki tego samego pytania. Drugi odbiera wyłącznie zwykłe odpowiedzi. Po zmianie formularza spóźniona wiadomość z poprzednim schematem jest ignorowana. | Pamięć bieżącego okna | zweryfikowane | Przed zmianą `a second view of a request` otrzymał pustą listę. Po zmianie otrzymał właściwy wybór bez hasła ani PIN-u. Spóźnionej kopii nie można pobrać dla żadnego z obu schematów. To test jednostkowy pamięci formularza. |

## Wyniki uruchomień

| Co | Wynik |
|---|---|
| Testy jednostkowe pytań | 37 z 37 na Mac Studio, w tym 4 dla pamięci szkiców i wymiany między oknami |
| Komponent w Chromium na stronie roboczej, sterowany Playwrightem | 119 sprawdzeń w 16 scenariuszach, wszystkie zgodne |
| axe-core na tej stronie | 12 stanów bez zgłoszeń |
| Kroki i selektory czterech testów E2E odtworzone na stronie roboczej z formularzami ze specyfikacji | zgodne |
| E2E na zbudowanej aplikacji | Pierwsze trzy testy programu ACP na C i E potwierdzają wysyłkę formularzy, składnię Option z cyfrą, odmowę, anulowanie, brak utrwalenia obu sztucznych sekretów i skan plików profilu. Na E przeszło 8 z 9 scenariuszy, z błędem opisanym w QST-05. Na F wszystkie 9 scenariuszy przeszło w 38,0 s. Ostatni trwał 7,2 s i użył rzeczywistego procesu CLI o SHA-256 `997cdf28717fd10b9413667d9e17017ae9baa78989e77f8bbcbd381fadad6a93`. |

Strona robocza montuje ten sam `question-form.tsx` w układzie kompozytora (`[data-thread]`, `composer-wrap`, `[data-slot="prompt-input"]`) i podstawia `onReply`, który zapisuje odpowiedzi, odrzuca je albo wstrzymuje. Leży poza repozytorium, w `/tmp/ade-t3-6517.S7fUck/questions/harness`, razem z dziennikami i zrzutami; ten katalog nie jest trwały.

## Załączniki w formularzu

- Wiersz: CHAT-37
- Data: 2026-12-20, Mac Studio, macOS 27.3 arm64.
- Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z [lokalnymi zmianami nav17](serve-e2e.md#mac-studio), ADE 0.1.138, SHA-256 ZIP `99b46870877b69ab08596991546e0dec9794f68c0e988d3bb256946223b6bcb8`. Agent CLI 0.1.142, SHA-256 `b61483b0dc9c745cf3d9114c531672e6871387401b2da842e4ea33dd6e9652c8` w próbie zapisu, `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2` w pięciu pozostałych.
- Test: [zgodność ze starszym hostem](../../ade/web/e2e/serve-question-files.e2e.ts#L75), [dwa pytania i cofnięcie](../../ade/web/e2e/serve-question-files.e2e.ts#L91), [rozmowa prywatna](../../ade/web/e2e/serve-question-files.e2e.ts#L170), [utrata połączenia](../../ade/web/e2e/serve-question-files.e2e.ts#L201), [odpowiedź w terminalu w trakcie przesyłania](../../ade/web/e2e/serve-question-files.e2e.ts#L234) i [odpowiedź z samym załącznikiem](../../ade/web/e2e/serve-question-files.e2e.ts#L260).
- Wynik: W `nav16-answer-files-red` brakowało przycisku dołączenia plików. Po zmianie na `nav17` przeszło 6/6 prób. Pierwsza grupa `nav17-answer-files` zajęła 11,4 s, pozostałe pięć w `nav17-answer-batch` 49,1 s. W `nav17-question-preview-green-b` przeszło 98/98 testów, w tym 44 dotyczące formularza pytań i transferu. Testy liczą 100 załączników w całym zestawie, ograniczają pojedynczy obraz do 10 MiB i plik do 50 MiB. Kontrola 80 MiB na obrazy w całym zestawie jest w web po migawce `nav17` i w CLI `a00bda08…`.
- Porównanie: W T3 Code 6517 (`3f4e5a218213c8885d9fe10f2c4478829385e5fc`) i ADE spinacz jest po lewej stronie dolnego paska pod polem własnej odpowiedzi. Przy 1100 × 780 px w obu motywach dla drugiego pytania w ADE widać licznik 2/2, nad tekstem kartę `packing.png` z oznaczeniem „Uploaded” i krzyżykiem, a po prawej Previous, Submit i Stop. Po powrocie do pierwszego pytania przywracany jest jego własny plik tekstowy. Źródła wzorca to `ComposerPendingUserInputPanel.tsx`, `docs/user/question-attachments.md` i `packages/contracts/src/chatAttachment.ts`. Wykaz dwóch zrzutów `serve-tests/runs/nav17-answer-files.screens.sha256` na Studio ma SHA-256 `4f9cdc337d43552a6f29943fed2670ecc2d5f17bc9ac4463a2f233277c75d8f9`. Dla rozmowy prywatnej ADE dodatkowo ogranicza całość do 64 MiB i przyjmuje wyłącznie obrazy oraz do 1 MiB tekstu UTF-8. Dla zapisywanej rozmowy limit całego zestawu wynosi 256 MiB.

1. W dwóch pytaniach wybrano odpowiednio dokument przesyłany w kilku porcjach i obraz wklejony za pomocą testowego zdarzenia. Wstrzymanie odpowiedzi CLI zablokowało wysyłkę. Zmiana kroku przywróciła odpowiedni szkic. Podwójne wywołanie Submit dało jedno rozstrzygnięcie i jedno nowe żądanie do dostawcy. Usunięty plik nie trafił do żądania.
2. Na dysku pozostały dwa pliki o uprawnieniach `0600`. Test porównał bajty dokumentu z wejściem i obraz z żądaniem do lokalnego dostawcy. Inne połączenie zobaczyło etykiety, bez ścieżek czy zawartości obrazu. Po cofnięciu tej tury katalog nie zawierał załączników.
3. W prywatnym wątku sprawdzono brak zapisu znaczników w profilu także po zakończeniu procesów. Po utracie połączenia okno zachowało plik do świadomego ponowienia. Kiedy wcześniej odpowiedział terminal, nie wykorzystano niedokończonego przesyłania. Przy starszym hoście spinacz wyjaśnił ograniczenie i nie otworzył wyboru pliku. Zwykła odpowiedź tekstowa działała.

Powtórzenie tych samych sześciu prób z CLI `2fc8b6258eb057e2898727c4c20c6ffee9178854bdc2878cf75c61925475733b` po zmianach obsługi kopii rozmowy zakończyło się wynikiem 6/6 w 33,9 s. Log `nav17-answer-final-cli.log` leży w tym samym katalogu, a SHA-256 wykazu dwóch zrzutów `nav17-answer-final-cli.screens.sha256` to `8a16c15fc9ac8308f6ea511aa28f7acc3d9f324105813a230ca8f6aa4d847964`.

W [teście stu plików](../../ade/web/e2e/serve-question-files.e2e.ts#L322) wysłano 99 małych załączników do pierwszego pytania i dodano dwa do drugiego. Drugi plik z tej pary przekraczał limit. Okno wyjaśniło przyczynę, zachowało pierwsze sto plików i oba szkice. W nowej karcie kompozytor był pusty. Po powrocie do pytania można było zmienić krok i odpowiedzieć. CLI przechował 100 plików, dostawca dostał tylko zaakceptowane nazwy i potwierdzono pojedyncze rozstrzygnięcie. Próba `nav17-question-files-100` przeszła w 14,0 s z CLI `2fc8b625…`. Osobno potwierdzono, że podgląd wklejonego obrazu dekoduje dwa piksele szerokości zgodnie z wejściem.

Obsługę limitów, zmian plików, wycofania po błędzie, rozłączenia i usunięcia dziennika potwierdzają również [testy po stronie CLI](window-controls.md#załączniki-do-odpowiedzi). Usunięcie samego odnośnika z listy ADE nie usuwa nadal istniejącej rozmowy CLI ani plików niezbędnych przy jej wznowieniu.

## Powtórzenie

```sh
cd ade/web
bun run test src/question.test.ts src/question-form.test.ts src/question-drafts.test.ts src/question-files.test.ts
export ADE_APP="$PWD/../dist/tauri/Agent.app/Contents/MacOS/ade-tauri"
export ADE_AGENT_CLI="$PWD/../../cli/target/debug/agent"
export ADE_E2E_PORT=29810
bun run e2e question.e2e.ts serve-question-files.e2e.ts --workers=1
bun run e2e 'e2e/serve.e2e.ts' --grep 'SES-01' --workers=1
```

## Braki

- `pattern` ze schematu nie jest sprawdzany, bo wyrażenie od agenta mogłoby zawiesić okno. `minItems` i `maxItems` są sprawdzane, `uniqueItems` nie ma znaczenia przy liście opcji.
- Zagnieżdżone obiekty, tablice bez listy wartości, `$ref` i `allOf` nie mają formularza; zostaje Decline.
- W `nav17` odpowiedź nie przyjmuje dyktowania. Podgląd opcji (`preview`) nie występuje w schemacie CLI.
- `answerLabel` w `thread.ts` pokazuje w historii pierwszą wartość z `content`. Dla formularza z kilkoma polami to skrót, nie cała odpowiedź.
- Warianty interakcji `agent serve` z terminalem i powtórnego dołączenia dokumentuje [zestaw integracji sesji](serve-e2e.md).
