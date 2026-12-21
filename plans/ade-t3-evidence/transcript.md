# Transkrypt rozmowy: Markdown, narzędzia, wyszukiwanie i akcje wiadomości

Zakres: CHAT-45…CHAT-62, CHAT-65…CHAT-69 (akcje UI) i CHAT-77 z `plans/ade-t3-parity.md`. Pliki: `ade/web/src/thread-view.tsx`, `ade/web/src/thread.ts`, `ade/web/src/thread.test.ts`, nowe `ade/web/src/transcript-*` i `ade/web/e2e/transcript*.e2e.ts`. Wpięcia w `tab-content.tsx`, kompozytor, ustawienia, `keys.ts`, Rust i zależności robi integrator. Wynik jest w sekcji „Wynik”, dowody w „Dowody”, kontrakt w „Kontrakt dla integracji”, a to, czego brakuje, w „Braki”.

## Wzorzec

- T3 Code 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, źródła na Studio w `/tmp/ade-t3-6517.S7fUck/registry/t3` (bez `.git`; ścieżka `/tmp/ade-t3-6517.S7fUck/t3` z polecenia nie istnieje).
- Zrzuty i geometria: `/tmp/ade-t3-6517.S7fUck/reference-data/shots/{long,stream,stream-finished,deny-pending,deny-result,error}-{720x620,1100x780,1440x900}-{dark,light}.{png,json}`.
- Pliki T3 Code: `apps/web/src/components/chat/MessagesTimeline.tsx`, `MessagesTimeline.logic.ts`, `TimelineAssistantRows.tsx`, `TimelineUserMessageRow.tsx`, `TimelineWorkGroupRows.tsx`, `TimelineRowParts.tsx`, `TimelineMinimap.tsx`, `ThreadFindBar.tsx`, `AssistantSelectionToolbar.tsx`, `MessageCopyButton.tsx`, `MarkdownCodeBlock.tsx`, `MermaidDiagram.tsx`, `ThreadErrorBanner.tsx`, `ThreadStatusLine.tsx`, `ThreadNow.tsx`, `apps/web/src/components/ChatMarkdown.tsx`, `apps/web/src/index.css` (`.chat-content-lane`, `--chat-content-max-width: 46rem`), `packages/contracts/src/settings.ts`, `docs/user/activity-log.md`, `docs/user/composer.md`, `docs/user/thread-sidebar.md`.

## Geometria z pomiarów T3 Code (1100 × 780, ciemny, skala 2×)

Z `long-1100x780-dark.json` (obszar `main` od x = 257, szerokość 843):

| Element | Pomiar T3 Code | Agent po zmianach |
|---|---|---|
| Kolumna treści | 736 px (`--chat-content-max-width: 46rem`), x = 310,5; kompozytor tej samej szerokości | Wiersz `px-3 sm:px-12`, w nim pas `mx-auto max-w-[46rem]` (było `max-w-[800px] px-6`) |
| Tekst odpowiedzi | x = 314,5, szerokość 728 (`px-1` wewnątrz pasa) | Odpowiedź, wiadomość `send_to_user` i linia stanu mają `px-1` |
| Nagłówek Markdown h3 | 16 px, interlinia 20,8 px, waga 600 | Style `Markdown` z `@rokartur/ui` bez zmian |
| Wiersz „Worked for 63ms” | przycisk x = 310,5, wysokość 22,75, 14 px, kolor muted, z chevronem; pod nim linia `border-b` | Nagłówek zakończonej tury jest przyciskiem z chevronem (`aria-expanded`) i ma `border-b border-border/60` |
| Akcje odpowiedzi | „Copy message”, „Fork from this response”, „Reply to this response”, 24 × 24, rozstaw 32 px, start x = 314,5 | Te same nazwy, przyciski `size-6` (24 × 24) z ikoną 14 px, od lewej krawędzi pasa; do tego „Read aloud” i „More actions” |
| Akcje promptu | „Edit from here”, „Copy message”, „Copy prompt link”, 24 × 24, rozstaw 26 px, wyrównane do prawej (koniec x = 1042,5) | Do prawej: „Rewind to here”, „Edit as a new prompt”, „Copy message”, „Copy prompt link” |
| Dymek promptu | prawa strona, `rounded-2xl`, tło `secondary`, 14 px | Bez zmian: `max-w-[80%] rounded-2xl` do prawej krawędzi pasa |
| Blok kodu | „Language: ts” 14 × 14 przy x = 327,5; pasek „Code block actions” z „Disable line wrap” (aria-pressed) i „Copy code”, 24 × 24 | `CodeBlock` z `@rokartur/ui/code-viewer`: ikona języka, „Wrap lines” (aria-pressed), pobranie, „Copy code” (etykiety biblioteki, patrz „Decyzje”) |
| Minimapa | lewy margines pasa: „Previous turn” 20 × 20 przy x = 283, kreski tur, „Next turn” | Szyna `w-5` przy lewej krawędzi pasa (`left: max(0.25rem, calc(50% - 23rem - 1.75rem))`), „Previous turn” u góry, „Next turn” u dołu, między nimi `navigation "Turns"` (była po prawej) |

`stream-1100x780-dark`: trwająca tura ma nagłówek „Working for 4s” nad odpowiedzią (tekst, nie przycisk); prompt ma wtedy tylko „Copy message” i „Copy prompt link”. `deny-result`: zakończona tura jest zwinięta pod „Worked for 9.2s ›”, odmówione narzędzie jest w środku. `error`: wiersz „Provider error” z ikoną, treścią i czasem po prawej oraz baner „Provider turn failed.” z przyciskiem zamknięcia nad pasem (`role=alert` x = 572, y = 64; „Dismiss error” x = 746, y = 77).

## Stan przed zmianami (drzewo robocze 20 grudnia 2026)

- `ThreadView` (`thread-view.tsx`, sha256 `f1bbb3c1511fbebf…`): lista wirtualna `@tanstack/react-virtual`, pas `max-w-[800px] px-6`, `Markdown` z `@rokartur/ui` bez nadpisań, wiersz narzędzi z rozwijaniem grupy i wywołań, minimapa po prawej (`navigation "Turns"`), `mod+f` przez `FindBar`, pigułka „Scroll to bottom”, akcje „Copy”, „Read aloud”, „Edit as a new prompt”, „Rewind to here”.
- `thread.ts` (sha256 `dd06e6cee19c97e1…`): zwijanie rekordów do wierszy, stopka tury pod odpowiedzią w trakcie i jako nagłówek po końcu, linia wizyty (`VISIT`).
- Brak: ustawień transkryptu, `Copy prompt link`, forka, paska zaznaczenia, cytatów, menu linku, „Open diff”, ponowienia z wiersza błędu, KaTeX, Mermaid, `<details>`, widoku `send_to_user`, przycisków poprzedniej i następnej tury, banera błędu tury, otwarcia na ostatnim prompcie.
- KaTeX, `pele` i DOMPurify nie były zainstalowane. T3 Code używa `katex@^0.18.2`, `pele@^1.8.0`, `dompurify@^3.4.17`. Po zgłoszeniu potrzeb integrator dodał `pele@1.8.0` i `dompurify@3.4.17` do `ade/web/package.json`; KaTeX nadal nie jest zależnością.

## Oczekiwane zachowanie i przypadki brzegowe

Spisane przed zmianami; komórki poprawione po implementacji są opisane w „Decyzje i różnice wobec T3 Code”.

| ID | Oczekiwany rezultat | Przypadek brzegowy | Test |
|---|---|---|---|
| CHAT-45 | Ustawienie `streaming`: `live` (dotychczasowe ADE, domyślne, dopóki integrator nie zmieni), `paragraph` (T3: w trakcie tury widać tylko skończone akapity i bloki kodu), `turn` (T3: tekst tury pojawia się po jej końcu, do tego czasu widać wiersz trwającej tury „Working N s”). | Tryb jest przypinany na początku tury: zmiana w trakcie działa od następnej tury. Zakończona tura zawsze pokazuje cały tekst. Akapit urwany przez koniec tury pojawia się po `turn_end`. | `transcript-model.test.ts` (`visibleText`, `pinMode`, `shownRows`) |
| CHAT-46 | Blok kodu: podświetlenie (Shiki przez `code-viewer` biblioteki), ikona języka, „Copy code” i przełącznik zawijania „Wrap lines” (`aria-pressed`), domyślnie z ustawienia `wordWrap` (T3: `true`). | Kopiowanie bloku kopiuje sam kod bez numerów linii i bez znacznika języka; blok `diff` zachowuje znaki `+`/`-`; meta `title=`/`filename=`, `startLine=`, `showLineNumbers` trafiają do `CodeBlock`. | `transcript-markdown.test.tsx`, `transcript.e2e.ts` |
| CHAT-47 | Tabela: menu „Copy table” (Markdown i CSV); komórka ze wzorem eksportuje surowy TeX. `<details><summary>` w odpowiedzi rysuje się jako zwijana sekcja. Blok ` ```mermaid ` rysuje diagram (`pele`, sanityzacja DOMPurify jak w T3). | Błędny diagram pokazuje „Unable to render diagram: …” i źródło, nie puste miejsce; w trakcie rysowania „Drawing the diagram…” i źródło; blok jeszcze płynący lub niezamknięty zostaje blokiem kodu. `<details>` w bloku kodu zostaje tekstem; zagnieżdżone `<details>` zamykają się na swoim `</details>`. | `transcript-markdown.test.tsx`, `thread.test.ts` (`splitBlocks`), `transcript.e2e.ts` |
| CHAT-48 | Ustawienie `math`: `$…$`, `$$…$$`, `\(…\)`, `\[…\]` i blok ` ```math ` jako wzór (KaTeX po dodaniu zależności, do tego czasu TeX jako tekst w `role="math"`). | Kwoty `$5 i $10` zostają tekstem (reguła Pandoca); `math: false` w ogóle nie uruchamia parsera wzorów; kopiowanie zaznaczonego wzoru i eksport tabeli dają TeX; wzór w kodzie inline zostaje kodem; `\$` jest znakiem dolara. | `transcript-math.test.ts`, `transcript-markdown.test.tsx` |
| CHAT-49 | Linki URL, plików i sesji są klikalne; kliknięcie przekazuje adres do `onLink` (Rust `open_link`), `ade://session/<id>` otwiera sesję. | Ścieżkę względną rozwiązuje Rust względem folderu sesji (`open_local`), dokument otwiera, inny plik pokazuje w Finderze; `javascript:`, `vbscript:`, `data:`, `blob:` i kotwice `#` nie są przekazywane; znaki sterujące w adresie nie omijają tej blokady. | `transcript-links.test.ts`, `transcript.e2e.ts` |
| CHAT-50 | Menu kontekstowe linku `http`/`https`: „Open in integrated browser” (gdy jest `openBrowser`), „Open in system browser” (`onLink`), „Copy Link”. | Jak w T3 menu dostają tylko linki WWW: `mailto:`, pliki, sesje i `javascript:` nie mają menu; `javascript:` nie jest też otwierany kliknięciem. | `transcript-links.test.ts`, `transcript.e2e.ts` |
| CHAT-51 | Kolejne wywołania narzędzi tworzą zwijaną grupę z ikoną typu ostatniego; wywołanie pokazuje komendę, wejście, diffy, ogon wyjścia (ostatnie 40 linii, na żywo) i kod wyjścia. | Wpis przycięty przez Rust (`…[truncated 12.3 MB]`, mechanika 4: 64 KiB wywołanie, 256 KiB inny wpis) pokazuje widoczne „Truncated: 12.3 MB of this record was cut to keep the session small”. | `thread.test.ts`, `transcript-model.test.ts` (`truncation`), `transcript.e2e.ts`, istniejący `thread.e2e.ts` |
| CHAT-52 | Zmiana pliku (diff w wywołaniu) ma przycisk „Open diff” wywołujący `onOpenDiff(path)`. | Plik usunięty później: przycisk nadal działa, bo diff jest w rekordzie; bez `onOpenDiff` albo bez ścieżki przycisku nie ma. | po wpięciu `onOpenDiff` (patrz „Braki”) |
| CHAT-53 | Ustawienie `toolCalls` (`Settings.tool_calls`): `all` (T3 `showAll`), `failed` (`hideSuccessful`: wywołanie widać w trakcie, po sukcesie znika), `none` (`hideAll`: bez narzędzi), `zen` (też bez pośrednich odpowiedzi, myślenia i planu; zostaje prompt i ostatnia odpowiedź zakończonej tury). | Zgody, pytania, błędy, bramki, raporty i `send_to_user` widać w każdym trybie; otwarty pasek wyszukiwania tymczasowo odsłania ukryte odpowiedzi; ukryte wiersze nie dają trafień, gdy wyszukiwanie jest zamknięte; w `zen` tur się nie zwija. | `transcript-model.test.ts` |
| CHAT-54 | Separatory (`divider`), notatki i wiersz błędu (`role="alert"`, bez zmian); wiersz błędu kończący ostatnią turę ma przycisk „Retry”, który ponawia prompt tej tury przez `onRetry(prompt, nth)`. | Ponowienie nie kopiuje promptu do schowka i nie zmienia szkicu; błąd sprzed `/clear` (`id < 0`), błąd, po którym przyszedł nowy prompt, błąd w trwającej turze i błąd bez promptu nie mają „Retry”. | `transcript-model.test.ts` (`retryOf`) |
| CHAT-55 | `openAtLastPrompt`: wątek otwiera się z ostatnim promptem użytkownika u góry widoku zamiast na końcu. | Wątek bez promptu otwiera się na końcu; prompty sprzed `/clear` (`id < 0`) się nie liczą; po otwarciu nowe zdarzenia nie przewijają, dopóki użytkownik nie wróci na koniec. | `transcript-model.test.ts` (`openingRow`) |
| CHAT-56 | Lista wirtualna ponad 2000 wierszy, Markdown blokami (skończone bloki renderują się raz), obrazy, zwijane myślenie i karta planu. | Długa historia nie rysuje więcej niż ekran plus overscan; strumień nie powoduje odczytu układu przy każdym commicie (przypięcie w następnej klatce); wiersz przefiltrowany przez tryb narzędzi zostaje tym samym obiektem, dopóki rekord go nie zmieni. | istniejący `thread.e2e.ts`, `transcript-model.test.ts` |
| CHAT-57 | Wiersz czasu tury (`data-row="footer"`): w trakcie tury „Working N s” pod odpowiedzią, po końcu nagłówek tury „Worked for 5 s” z tokenami i kosztem. | Przerwana tura („Cancelled after …”, „Interrupted: the app closed during this turn”) też dostaje nagłówek; nagłówek zakończonej tury jest przyciskiem (`aria-expanded`) zwijającym jej pracę. | `thread.test.ts`, `transcript.e2e.ts`, istniejący `thread.e2e.ts` |
| CHAT-58 | Rozwinięcie lub zwinięcie wiersza trzyma kliknięty wyzwalacz na tej samej wysokości; przewinięcie w górę pokazuje „Scroll to bottom”. | Nowe zdarzenia nie przewijają widoku odklejonego; pigułka wraca do śledzenia końca. | istniejący `thread.e2e.ts` |
| CHAT-59 | `mod+f` (i `ThreadViewHandle.find()` dla skrótu `chat.find`), Enter/Shift+Enter, Esc; przejście po trafieniach także w jednym wierszu i poza ekranem; podświetlenie CSS Highlights. | Ukryte wywołania narzędzi nie dają martwych trafień; otwarty pasek odsłania ukryte odpowiedzi, więc każde trafienie da się pokazać; podpisy akcji i znaczniki `sr-only` nie dają trafień (`data-find-ignore`). „Starsze niezaładowane strony” (`orchestration.searchThreadStream`) nie dotyczą Agenta: okno ładuje cały dziennik sesji. | `thread.test.ts`, istniejący `thread.e2e.ts` |
| CHAT-60 | Minimapa reaguje na kliknięcie i przeciąganie; `previousTurn()`/`nextTurn()` (przyciski „Previous turn”/„Next turn” i skróty `thread.previousTurn`/`thread.nextTurn`) skaczą do poprzedniej i następnej tury względem górnego wiersza widoku. | Krótki wątek (mniej niż 3 tury) nie ma minimapy ani przycisków; na pierwszej turze „Previous turn” jest wyłączony, na ostatniej „Next turn”; prompty `id < 0` nie są turami. | `transcript-model.test.ts` (`turnStarts`, `stepTurn`), `transcript.e2e.ts`, istniejący `thread.e2e.ts` |
| CHAT-61 | Separator „New since your last visit” przed pierwszym pokazanym zdarzeniem po ostatnio widzianym; aktualizuje się po opuszczeniu wątku (`mark_seen` w `tab-content.tsx`). | Nowa sesja (bez `seen`) nie ma znacznika. | istniejący `thread.test.ts`, `thread.e2e.ts` |
| CHAT-62 | Baner błędu ostatniej tury nad pasem (`data-turn-error`, przycisk „Dismiss error”); linie stanu wątku (`TranscriptStatusLine`, `TranscriptNow`) w geometrii T3 do wpięcia nad kompozytorem. | Baner ma szerokość kolumny kompozytora (`max-w-[min(48rem,calc(100%-2rem))]`); zamknięty baner nie wraca dla tego samego błędu w tym oknie; błąd limitu (`rateLimit`), błąd sprzed `/clear` i błąd trwającej tury nie dają banera. | `transcript-model.test.ts` (`lastTurnError`), `transcript.e2e.ts` |
| CHAT-65 | Zaznaczenie tekstu w odpowiedzi, wiadomości `send_to_user`, raporcie lub karcie planu pokazuje pasek „Selection actions” z „Cite” (i `citeSelection()` dla `chat.citeSelection`); cytat trafia do `onCite`. | Zaznaczenie dłuższe niż 8000 znaków (`CITATION_MAX`) pokazuje wyłączone „Shorten selection” i nie cytuje; zaznaczenie w prompcie użytkownika, przez dwa wiersze albo w kodzie narzędzia nie daje paska; wiersze `id < 0` nie mają „Cite”; cytat zawiera TeX wzoru, nie jego rysunek; Esc zamyka pasek, Tab z zaznaczenia przechodzi do paska. | `transcript-model.test.ts` (`citationOf`), `transcript.e2e.ts` |
| CHAT-66 | „Ask in side chat” w pasku zaznaczenia wywołuje `onAskInSideChat(citation)`; nic nie jest wysyłane. | Pozycja pojawia się tylko, gdy integrator poda `onAskInSideChat`; zbyt długie zaznaczenie ją wyłącza. | po wpięciu `onAskInSideChat` |
| CHAT-67 | „Read from here” (czytanie odpowiedzi od początku zaznaczenia) i „Copy” (zaznaczenie jako tekst, wzór jako TeX). | Kopiowanie zaznaczenia ze wzoru kopiuje TeX (także zwykłym mod+c); bez głosu w oknie „Read from here” się nie pokazuje. | `transcript.e2e.ts` |
| CHAT-68 | Pod promptem: „Copy message” i „Copy prompt link” (`promptLinkFor`, `agent://new?prompt=…`); „Edit as a new prompt” i „Rewind to here” zostają. | Link promptu nie zawiera wartości sekretów ani ukrytych znaków; prompt pusty po oczyszczeniu albo dłuższy niż limit `promptLinkFor` nie ma przycisku linku. | `transcript.e2e.ts`, istniejący `desktop-prompt-link.test.ts` |
| CHAT-69 | Pod odpowiedzią: „Fork from this response” wywołuje `onFork({ turns, summary: false })`; menu „More actions” dodaje „Fork from here with a summary” (`summary: true`), jak w ADE GPUI. `turns` liczy prompty (`id ≥ 0`) do tej odpowiedzi włącznie, jak `ThreadView::turns_through` i `Session::fork_events`. | Odpowiedź w trwającej turze i wiersze `id < 0` nie mają forka; zdarzenia po odpowiedzi nie trafiają do forka (backend tnie rekordy po `turns`). | `transcript-model.test.ts` (`forkTurns`) |
| CHAT-77 | Wywołanie narzędzia `send_to_user` (tytuł kończący się na `send_to_user`, wejście `{ message }`) jest wierszem `sent` z dosłownym Markdown, bez zwijania i bez akcji narzędzia, z akcjami odpowiedzi. | Wiersz zostaje po końcu tury i po ponownym dołączeniu, bo powstaje z zapisanego rekordu; późne wejście w `tool_update` uzupełnia tekst; nieudane wysłanie wraca do zwykłego wywołania z błędem; `send_to_user_draft` nie jest wiadomością; tryb `zen` go nie ukrywa. | `thread.test.ts`, `transcript.e2e.ts` |

Dodatkowe wymaganie integratora (CMD-02 `/clear`): wiersze poprzedniej rozmowy powyżej separatora mają `id < 0` i żyją tylko w pamięci. Dla nich nie ma żadnej akcji modelu (rewind, edycja, fork, odpowiedź, cytat, side chat, ponowienie); nie liczą się w `promptsBefore`, w turach minimapy, w `turns` forka, w otwarciu na ostatnim prompcie ani w banerze błędu. Kopiowanie, czytanie na głos i wyszukiwanie działają. `tab-content.tsx` szuka promptu do cofnięcia w `current.thread.rows`, które mają tylko `id ≥ 0`, więc `nth` z `promptsBefore` wskazuje ten sam prompt bez dodatkowego filtra.

## Decyzje i różnice wobec T3 Code

- Zakończona tura w T3 Code jest domyślnie zwinięta pod „Worked for”. Istniejący test `ade/web/e2e/thread.e2e.ts` („a stored session's thread shows its rows…”) wymaga widocznych wierszy myślenia i narzędzi zakończonej tury, a polecenie zabrania zmiany dotychczasowych zachowań. Nagłówek jest więc przyciskiem zwijania jak w T3, ale domyślnie rozwiniętym; stała `FOLD_FINISHED_TURNS` w `transcript-model.ts` przełącza domyślne zwinięcie, gdy integrator to zatwierdzi.
- CHAT-57: wiersz trwającej tury zostaje pod odpowiedzią („Working N s”), jak w tabeli parytetu i w teście `thread.test.ts` („the turn row sits under the reply while it runs and heads the turn once it ends”); nie przechodzi na pozycję nagłówka jak na zrzucie `stream` T3 i nie ma osobnego wiersza „Thinking”. W trybach `streaming: "turn"` i `toolCalls: "none"` ten wiersz jest jedynym znakiem pracy. Wcześniejsza wersja tego dokumentu zapowiadała przeniesienie; zostało odrzucone, bo zmieniłoby dotychczasowe zachowanie.
- Czas w nagłówku zostaje w formacie ADE („Worked for 5 s”), bo sprawdza go istniejący test e2e; T3 pisze „Worked for 4s”.
- `streaming: "paragraph"` jako domyślne ukryłoby urwany akapit w zatrzymanej turze, na który czekają `serve.e2e.ts` („Working without the window.”) i `serve-worktrees.e2e.ts`; domyślne zostaje `live` do decyzji integratora.
- Nazwy dotychczasowych przycisków zostają („Edit as a new prompt”, „Rewind to here”, `navigation "Turns"` z jednym przyciskiem na turę), bo używają ich testy e2e; nazwy T3 („Copy prompt link”, „Fork from this response”, „Reply to this response”, „Previous turn”, „Next turn”) dochodzą obok i leżą poza `navigation "Turns"`.
- Dotychczasowe „Copy” zmienia nazwę na „Copy message”, jak w T3 Code. `thread.e2e.ts` szuka `getByRole("button", { name: "Copy" })` bez `exact`, więc dopasowuje podciąg i nadal trafia w ten przycisk; dwa przyciski „Copy” i „Copy message” w jednym wierszu złamałyby tryb ścisły Playwrighta. Wiersz odpowiedzi nie ma innych przycisków z „Copy” w nazwie, dopóki odpowiedź nie zawiera bloku kodu („Copy code”) ani tabeli („Copy table”).
- Blok kodu: etykiety pochodzą z `@rokartur/ui` 6.0.1 („Wrap lines” z `aria-pressed`, „Copy code”, pobranie), nie z T3 („Disable line wrap”/„Enable line wrap”); `CodeBlock` nie przyjmuje własnych etykiet. Bloki przy lewym marginesie odpowiedzi rysuje `transcript-markdown.tsx` z `defaultWrap` z ustawienia `wordWrap`; blok kodu zagnieżdżony w liście rysuje `Markdown` biblioteki swoim `Fence`, którego nie da się nadpisać, więc zawija według domyślnego `false`.
- Linki: kontrakt nie ma `cwd`. `open_link` w `ade/tauri/src/thread.rs` już rozwiązuje ścieżki względne względem folderu sesji, otwiera dokumenty i pokazuje inne pliki w Finderze, więc widok przekazuje adres pliku bez zmian. Menu kontekstowe mają tylko linki WWW, jak `externalLinkContextMenu` w T3.
- Baner błędu (`TurnErrorBanner`) nie ma `role="alert"`: wiersz `banner` na liście jest już alertem, a drugi alert z tym samym tekstem czytnik ogłosiłby dwa razy i `getByRole("alert")` w testach e2e znalazłby dwa elementy.
- Ikony z zestawu ADE (`icons.ts`), bo nie ma w nim `quote`, `reply`, `link`, `git-fork` ani `x`: „Cite” `paperclip`, „Reply to this response” i „Ask in side chat” `message-circle`, „Copy prompt link” `external-link`, fork `git-branch`, „Dismiss error” `close`.
- Matematyka bez KaTeX: wzór jest elementem `role="math"` z `aria-label` i `data-tex`, którego tekstem jest TeX; `registerMathRenderer` z `transcript-math.ts` przyjmuje funkcję `(tex, display) => html` (np. `katex.renderToString`) i od tej chwili wzory rysują się w shadow root, a TeX zostaje tekstem elementu dla wyszukiwania, kopiowania i eksportu tabeli.
- Mermaid: `pele/lazy` i DOMPurify ładują się dynamicznie (osobne paczki 38,4 kB i 29,0 kB), sanityzacja jak w T3 (`FORBID_ATTR` `href`, `xlink:href`, `src`, `srcset`; `FORBID_TAGS` `a`, `image`, `foreignObject`, `style`).
- Minimapa przeszła z prawej na lewą stronę pasa jak w T3, ale zostaje szyną na całą wysokość (T3 ma zwartą), bo test przeciągania w `thread.e2e.ts` liczy pozycję z wysokości szyny.
- Pasek zaznaczenia ma poza pozycjami T3 („Cite”, „Ask in side chat”, „Read from here”) także „Copy”, które kopiuje zaznaczenie z TeX zamiast rysunku wzoru.

## Wynik

| ID | Stan | Gdzie |
|---|---|---|
| CHAT-45 | gotowe w widoku; ustawienie do wpięcia | `TranscriptSettings.streaming`, `pinMode`, `visibleText`, `shownRows` |
| CHAT-46 | gotowe | `transcript-markdown.tsx` `Fence` → `CodeBlock` |
| CHAT-47 | gotowe | tabela biblioteki, `segments` (`details`, `mermaid`), `MermaidDiagram` |
| CHAT-48 | gotowe bez KaTeX (TeX jako tekst); rysunek po dodaniu zależności | `transcript-math.ts`, `MathView` |
| CHAT-49 | gotowe | `clickTarget`, `linkKind`, `withoutControls` |
| CHAT-50 | gotowe | `linkMenu`, `ContextMenuRoot label="Link actions"` |
| CHAT-51 | gotowe | dotychczasowe wiersze narzędzi, `truncation` |
| CHAT-52 | gotowe w widoku; `onOpenDiff` do wpięcia | `DiffPreview` |
| CHAT-53 | gotowe w widoku; `Settings.tool_calls` do wpięcia | `shownRows`, `visibleCalls` |
| CHAT-54 | gotowe w widoku; `onRetry` do wpięcia | `retryOf`, przycisk „Retry” w wierszu `banner` |
| CHAT-55 | gotowe w widoku; ustawienie do wpięcia | `openingRow` |
| CHAT-56 | gotowe | lista wirtualna, bloki Markdown, `shownRows` z pamięcią podręczną |
| CHAT-57 | gotowe (zachowanie z tabeli) | `FooterRow` |
| CHAT-58 | bez zmian, działa | dotychczasowy kod |
| CHAT-59 | gotowe; skrót `chat.find` do wpięcia | `ThreadViewHandle.find` |
| CHAT-60 | gotowe; skróty do wpięcia | `TurnRail`, `turnStarts`, `stepTurn` |
| CHAT-61 | bez zmian, działa | `thread.ts` `VISIT` |
| CHAT-62 | gotowe w widoku; linie stanu do wpięcia nad kompozytorem | `TurnErrorBanner`, `TranscriptStatusLine`, `TranscriptNow` |
| CHAT-65 | gotowe w widoku; `onCite` i skrót do wpięcia | `transcript-selection.tsx`, `citeSelection` |
| CHAT-66 | gotowe w widoku; `onAskInSideChat` do wpięcia | `SelectionToolbar` |
| CHAT-67 | gotowe | `SelectionToolbar`, `onCopy` z TeX |
| CHAT-68 | gotowe | `promptLinkFor`, `CopyAction` |
| CHAT-69 | gotowe w widoku; `onFork` i backend do wpięcia | `forkTurns`, menu „More actions” |
| CHAT-77 | gotowe w widoku; serwer MCP `send_to_user` po stronie integratora | `thread.ts` wiersz `sent` |
| CMD-02 | gotowe | `isCurrent`, `promptsBefore`, `turnStarts`, `forkTurns`, `retryOf`, `lastTurnError`, `openingRow` |

## Dowody

Na Studio przez `ssh studio`, scratch `/tmp/ade-t3-6517-transcript-S7fUck` (`$S`), kopia `ade/web` z lustra `/tmp/ade-t3-6517.S7fUck/src/ade/web` z moimi plikami, `HOME=$S/home`, zainstalowane `node_modules`, logi w `$S/logs`.

1. Przed zmianami: `baseline-vitest.log`, `thread.test.ts` 26, `page-view-card.test.tsx` 3, `mcp-app-frame.test.tsx` 4: 33 z 33.
2. Baza odtworzona w `$S/base/ade/web`: lustro zawierało już moje pierwsze wersje, więc `$S/unpatch.py` cofa w nim moje zmiany; wynik ma sumy bazy z początku pracy (`thread.ts` `dd06e6cee19c97e1…`, `thread-view.tsx` `f1bbb3c1511fbebf…`), a pliki `transcript-*` są usunięte.
3. Na czerwono, nowe testy na bazie: `red-vitest.log`. `thread.test.ts`: 3 nieudane, 26 udanych. „a send_to_user call shows its message…”: zamiast `tools: ls (pending)`, `sent: **Halfway** there` jest `tools: ls (pending), mcp__ade__send_to_user (completed)`. „a send_to_user message that comes late…”: zamiast `sent: late` i nieudanego wywołania jest jedna grupa `tools: send_to_user (pending), t3-code.send_to_user (failed), send_to_user_draft (pending)`. „a <details> section is one block…”: sekcja rozpada się na `<details>\n<summary>Log</summary>`, `line 1`, `line 2`, `</details>`. Pliki `transcript-model`, `transcript-math`, `transcript-links`, `transcript-markdown` (testy): `Cannot find module`. Problem CMD-02 odtworzył integrator testem `serve-picker.e2e.ts:17` na nav13 (dwa aktywne „Rewind to here” w wierszach sprzed `/clear`).
4. Formatowanie: `oxfmt` na 14 moich plikach, `oxfmt-check-2.log`: „All matched files use the correct format”. Formatowanie objęło też 44 linie kodu MCP Apps w `thread.ts` i 18 w `thread.test.ts`, które w bazie nie przechodziły `oxfmt --check`.
5. Na zielono, cały pakiet: `vitest-all-5.log`, 115 plików, 1190 testów, 1170 udanych. Moje i sąsiednie: `thread.test.ts` 29, `transcript-model.test.ts` 18, `transcript-math.test.ts` 7, `transcript-markdown.test.tsx` 8, `transcript-links.test.ts` 3, `thread-canvas.test.ts` 2, `page-view-card.test.tsx` 3, `mcp-app-frame.test.tsx` 4, `mcp-app.test.ts` 15, `mcp-app-host.test.ts` 13, `mcp-app-link.test.ts` 6, `media-view.test.tsx` 16, `read-aloud.test.ts` 24, `read-aloud-bar.test.tsx` 6, `desktop-prompt-link.test.ts` 17, `fresh-session.test.ts` 2, `tab-content.test.ts` 1, wszystkie zielone. 20 nieudanych jest w 4 obcych plikach (`internationalization.test.ts` 3, `settings-page.test.tsx` 17, `project-settings.test.tsx` i `project-settings-model.test.ts` bez testów z powodu importu); żaden nie importuje `thread*` ani `transcript-*`, a na bazie padają tak samo (`base-others.log`: 4 pliki, 24 z 37 nieudanych).
6. `tsc --noEmit` (`tsc-5.log`, `tsconfig` obejmuje `e2e`): 17 błędów, wszystkie obce (`cli-sessions.tsx` 14, `project-settings-model.test.ts`, `project-settings.test.tsx`, `settings-page.test.tsx` po 1), 0 w moich plikach.
7. `oxlint`: cały katalog `oxlint-all-4.log` 466 plików, 0 ostrzeżeń, 0 błędów; moje 14 plików `oxlint-4.log` 0 i 0 (`withoutControls` zastąpiło wyrażenie regularne ze znakami sterującymi, bez wyciszeń).
8. `oxfmt --check` całego katalogu (`oxfmt-all-3.log`) wymienia 104 obce pliki, żadnego mojego.
9. `vite build` (`vite-build-2.log`): wynik 0, 2,27 s; `index` 566,61 kB (gzip 180,12 kB), `lazy` (pele) 38,37 kB i `purify.es` 29,02 kB w osobnych paczkach. Ostrzeżenie o paczce ponad 500 kB jest także w buildzie lustra (634,8 kB, `vite-build-base.log`).
10. `e2e/transcript.e2e.ts` (8 testów: Markdown, menu linku, `send_to_user`, akcje promptu i odpowiedzi, pasek zaznaczenia, poprzednia i następna tura, zwijanie tury z „Truncated”, baner błędu) przechodzi `tsc` i `oxlint`; nie uruchamiałem go, bo wymaga paczki Tauri. Uruchamia integrator.

Sumy sha256 plików po formatowaniu: `thread-view.tsx` `b74db9acaca08e3d…`, `thread.ts` `6e3c9340f9ed1a11…`, `thread.test.ts` `053badbd86b131e3…`, `transcript-model.ts` `4a80f3372e901939…`, `transcript-model.test.ts` `641c87a7f04df4c0…`, `transcript-markdown.tsx` `ddbcee9fbfdfe855…`, `transcript-markdown.test.tsx` `a5c2c3f3db3d7b16…`, `transcript-math.ts` `7a71671f74607394…`, `transcript-math.test.ts` `e20f9d5d85cabe77…`, `transcript-links.ts` `e97bfac134d50b88…`, `transcript-links.test.ts` `36fecb252c62580a…`, `transcript-selection.tsx` `432d251b6cd1a8d5…`, `transcript-status.tsx` `d94a92e0136a8878…`, `e2e/transcript.e2e.ts` `1e4f27846f157695…`.

## Kontrakt dla integracji

`ThreadView` z `thread-view.tsx`; dotychczasowe props bez zmian znaczenia, nowe są opcjonalne:

```ts
type Props = {
  openBrowser?: (url: string) => void;
  session: string;
  rows: Row[];
  live: boolean;
  onLink: (url: string) => void;
  onEditPrompt?: (text: string) => void;
  onRewind?: (nth: number, prompt: string) => void; // nth liczy tylko prompty id >= 0
  ref?: Ref<ThreadViewHandle>;
  settings?: TranscriptSettings;
  onFork?: (fork: ForkRequest) => void;
  onCite?: (citation: Citation) => boolean | void; // false: kompozytor nie przyjął, zaznaczenie zostaje
  onAskInSideChat?: (citation: Citation) => void;
  onReply?: (citation: Citation) => void;
  onRetry?: (prompt: string, nth: number) => void;
  onOpenDiff?: (path: string) => void;
};
type ThreadViewHandle = {
  find(): void; // chat.find
  previousTurn(): void; // thread.previousTurn
  nextTurn(): void; // thread.nextTurn
  citeSelection(): boolean; // chat.citeSelection; false, gdy nie ma czego cytować
  reveal(id: number): boolean; // powrót z chipa cytatu do wiersza
};
type TranscriptSettings = {
  toolCalls?: "all" | "failed" | "none" | "zen"; // Settings.tool_calls
  streaming?: "live" | "paragraph" | "turn"; // domyślnie "live"
  wordWrap?: boolean; // domyślnie true
  math?: boolean; // domyślnie false
  openAtLastPrompt?: boolean; // domyślnie false
};
type Citation = { session: string; row: number; turns: number; text: string; markdown: string };
type ForkRequest = { turns: number; summary: boolean };
```

- `Citation.row` to `id` wiersza dla `reveal`, `turns` to liczba promptów do cytowanej odpowiedzi włącznie, `markdown` to tekst z `> ` na początku każdej linii. `ForkRequest.turns` liczy jak `Session::fork_events`.
- `onRewind` dostaje drugi argument z tekstem promptu; obecne `onRewind(nth)` w `tab-content.tsx` pasuje do typu bez zmian.
- Z `transcript-math.ts`: `registerMathRenderer((tex, display) => html)`; z `transcript-status.tsx`: `TranscriptStatusLine`, `TranscriptNow`, `TurnErrorBanner`, `duration`; z `thread.ts`: `isSendToUser(call)` i wiersz `{ kind: "sent"; call; text }`.

Wpięcia po stronie integratora:

1. `tab-content.tsx`: `settings` z `Settings.tool_calls` i nowych ustawień (zawijanie kodu, matematyka, tryb strumieniowania, otwarcie na ostatnim prompcie), `ref` i komendy `keys.ts`: `chat.find` (mod+f), `thread.previousTurn`, `thread.nextTurn`, `chat.citeSelection` (bez klawisza).
2. `onFork` do backendu forka, `onCite` i `onReply` do chipa cytatu w kompozytorze (powrót przez `reveal(citation.row)`), `onAskInSideChat` do side chatu, `onRetry` do wysłania promptu, `onOpenDiff` do panelu diffu.
3. KaTeX: `katex@^0.18.2` i `registerMathRenderer` z `katex.renderToString(tex, { displayMode: display, throwOnError: false })`; styl KaTeX musi trafić do shadow root wzoru (renderer zwraca HTML razem z `<style>` albo `<link>`).
4. Serwer MCP z narzędziem `send_to_user` (`{ message: string }`), którego tytuł kończy się na `send_to_user`.
5. `TranscriptStatusLine` i `TranscriptNow` nad kompozytorem, jeśli linia stanu ma być jak w T3.

## Braki w pierwszej wersji

Poniższa lista opisuje stan przed integracją. [Nowsze próby na paczkach](transcript-nav45.md) obejmują transkrypt, cytaty, Retry i Open diff. W nav45 podłączono KaTeX.

- Testy e2e z `transcript.e2e.ts` nie były uruchomione w tej pracy; wynik da przebieg integratora na paczce.
- Bez wpięć nie ma testów e2e forka, cytatu, side chatu, ponowienia, „Open diff”, ustawień (`toolCalls`, `streaming`, `wordWrap`, `math`, `openAtLastPrompt`) ani skrótów; logika ma testy jednostkowe w `transcript-model.test.ts`.
- KaTeX nie jest zależnością: wzory pokazują TeX jako tekst. Kopiowanie wzoru jako TeX sprawdza tylko test statyczny i kod; testu w przeglądarce nie ma.
- Zawijanie bloku kodu zagnieżdżonego w liście nie słucha ustawienia `wordWrap` (ograniczenie `@rokartur/ui`), a etykiety bloku kodu są etykietami biblioteki.
- Wiadomości nie mają znaczników czasu jak w T3, bo `Row` nie ma czasu zdarzenia.
- Gdy tura wybudzona doklejona do starszych wierszy zaczyna się przed ostatnim promptem, `runningFrom` przyjmuje początek po ostatnim prompcie, więc wcześniejsze odpowiedzi tej tury mogą dostać akcje zakończonej tury.
- CHAT-59 „starsze niezaładowane strony” nie dotyczy Agenta (okno ma cały dziennik sesji).
- Minimapa nie jest zwarta jak w T3 (szyna na całą wysokość, patrz „Decyzje”); zakończone tury nie są domyślnie zwinięte (`FOLD_FINISHED_TURNS = false`); domyślny tryb strumieniowania to `live`.
