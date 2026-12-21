# Wzorzec T3 Code Nightly 6517: odtwarzalne stany okna Agent

Dotyczy: SES-01 oraz stanów porównawczych „długi wątek, strumień, odmowa, błąd, menu, diff, terminal”. Ten plik opisuje stronę wzorca. Porównanie z ADE nie zostało jeszcze wykonane, więc żaden wiersz tabeli w `plans/ade-t3-parity.md` nie zmienia stanu na podstawie tego dokumentu i celowo nie ma tu linii `Wiersz:`.

Data: 2026-12-20. Wzorzec: T3 Code (Nightly) 0.1.18-nightly.20261220.6517, commit 3f4e5a218213c8885d9fe10f2c4478829385e5fc, prawdziwa podpisana aplikacja `/tmp/ade-t3-6517.S7fUck/T3 Code (Nightly).app` (`app.asar` SHA-256 `c4f767011e5ae13277b0397760de0b70cb724655f36ae7cb96e8b23a657528af`). Agent: rewizja `5361bbe1` z lokalnymi zmianami, niezmieniana.

## Stan prac

| Stan | Skrypt | Zrzuty | Status |
|---|---|---|---|
| SES-01 (Blue i Red, wpisano „Violet”) | `ses01.cjs` | `ses01-*` | uruchomione na prawdziwym oknie, 6 zrzutów i 6 plików JSON |
| Strumień w toku | `states.cjs stream` | `stream-*`, `stream-finished-*` | uruchomione, każdy zrzut w trakcie tury (skrypt przerywa, gdy nie ma przycisku Stop generation) |
| Odmowa zgody | `states.cjs deny` | `deny-pending-*`, `deny-result-*` | uruchomione |
| Błąd dostawcy | `states.cjs error` | `error-*` | uruchomione |
| Długi wątek (14 tur) | `states.cjs long` | `long-*` | 6 obrazów i 6 pomiarów po przewinięciu na koniec |
| Uprawnienia i akcje wątku | `states.cjs menu` | `menu-permissions-*`, `menu-thread-actions-*` | 12 obrazów i 12 pomiarów |
| Diff | `states.cjs diff` | `diff-*` | 6 obrazów i 6 pomiarów, dwa rozwinięte pliki, 3 dodane wiersze |
| Terminal | `states.cjs terminal` | `terminal-*` | 6 obrazów i 6 pomiarów, potwierdzony wynik powłoki |
| Czysty przebieg całości | `all.sh`, `bootstrap.cjs` | osobny, czysty katalog | skrypty do powtórki od pierwszego startu |

Na Studio dokończono scenariusze 20 grudnia 2026 r. W profilu z adapterem ACP wybór uprawnień jest dostępny przed pierwszą wiadomością wątku. Po niej mierzono menu akcji wątku. Pierwsze otwarcie prawego panelu pokazuje przyciski wyboru powierzchni. „Diff D” oraz „Expand all files” ujawniły rzeczywiste zmiany w obu plikach. Ten stan po pierwszym nieudanym wyszukaniu karty uzyskano przez CDP bez ponawiania edycji. Odpowiadające mu selektory zapisano w skrypcie. Terminal początkowo gubił znaki wysłane przed pojawieniem się monitu. Skrypt czeka na gotową powłokę i weryfikuje jej wynik odczytem osobnego pliku poza repozytorium.

## Gdzie są pliki

| Co | Gdzie |
|---|---|
| Narzędzia (źródło) | repozytorium: `ade/scripts/reference-6517/` |
| Narzędzia (kopia robocza) | Studio: `/tmp/ade-t3-6517.S7fUck/reference-data/tools/` (kopiuje je `push.sh`) |
| Zrzuty i geometria | Studio: `/tmp/ade-t3-6517.S7fUck/reference-data/shots/` (`<stan>-<szer>x<wys>-<light\|dark>.png` i `.json`) |
| Wynik SES-01 i odpowiedź agenta | `shots/ses01-result.json`, `logs/agent.jsonl.elicitation` |
| Dziennik ACP (bez tokenów) | `logs/agent.jsonl` |
| Prywatny HOME, git testowy | `reference-data/home`, `reference-data/workspace/colours-demo` |
| Źródła T3 6517 (bez `.git`) | `/tmp/ade-t3-6517.S7fUck/registry/t3`. Katalog `/tmp/ade-t3-6517.S7fUck/t3` z zadania nie istnieje. |

Każdy `.json` zawiera: rozmiar okna, `devicePixelRatio`, motyw, rozmiar PNG w pikselach CSS, drzewo dostępności (`ariaSnapshot`) oraz geometrię widocznych elementów (prostokąt, rodzic w hierarchii, krój i rozmiar pisma, kolory, promień, obramowanie, odstępy). Strona jest tylko czytana. Nic nie jest wstawiane do DOM.

## Jak to działa

- Aplikacja startuje poleceniem z zadania (`launch.zsh`, porty 26171 i 26173, prywatny `HOME`). Pracuje jedna kopia. Port 26153 i `ref-home` rodzica nie były dotykane. Po przebiegu aplikacja jest zatrzymana (`stop.sh`).
- Połączenie: Playwright przez CDP z `$d/src/ade/web/node_modules`. `$d/cdp.cjs` nie był zmieniany, `lib.cjs` ma własny łącznik.
- Rozmiar i skala: `Emulation.setDeviceMetricsOverride` z `deviceScaleFactor: 2` dla 720×620, 1100×780 i 1440×900. Zrzut `page.screenshot({scale:'css'})`. Skrypt przerywa, gdy PNG ma inne wymiary niż okno w pikselach CSS.
- Motyw: ustawienie T3 `system` (`localStorage t3code:theme`) i `Emulation.setEmulatedMedia prefers-color-scheme`. Przeładowanie następuje raz na początku scenariusza (`ensureSystemTheme`). Zmiana motywu w trakcie nie kasuje szkicu ani zaznaczeń. Pierwsza wersja przeładowywała stronę w połowie i traciła zaznaczenie. Poprawiono ją przed ostatnim przebiegiem SES-01.

## Dostawca syntetyczny: dlaczego Antigravity

T3 6517 łączy wielokrotny wybór z własnym tekstem w jednym pytaniu tylko w wariancie Antigravity. Zwykły sterownik ACP (`acpRegistry`, „Local command”) ustawia dla pola tablicowego `allowCustomAnswer: false` (`packages/provider-acp/src/server/elicitationForm.ts`). Komentarz w `packages/provider-acp-registry/src/server/opencodeAcp.ts` mówi wprost, że klienci nie potrafią wysłać wyborów i własnego tekstu jednym wynikiem. Pierwsza próba na `acpRegistry` pokazała pole wiadomości z podpowiedzią „Choose an option above” i brak możliwości wpisania „Violet”. Wariant `extractAntigravityElicitationForm` (`apps/server/src/provider/acp/AntigravityProtocol.ts`) składa `q1` z towarzyszącym polem `q1_other` (tytuł „Other”) w jedno pytanie z `allowCustomAnswer: true`.

Dlatego `setup.sh` instaluje atrapę `agy` (`bin-agy/agy`, `--version` zwraca `1.5.12`) i instancję `antigravity` z kluczem-atrapą `synthetic-not-a-real-key`. Atrapa uruchamia `acp-agent.mjs`, agenta ACP bez zależności i bez sieci. Klucz nie opuszcza maszyny, a ustawienia T3 pokazują go jako zapisany sekret (aplikacja działa z `--use-mock-keychain`). Codex i Claude są w tym środowisku niedostępne („Timed out while checking Codex app-server”, „`claude` was not found on PATH”). Żadne prawdziwe konto ani usługa nie były używane. T3 Connect nie był używany.

Scenariusz wybiera pierwsze zdanie wiadomości. T3 owija wiadomość w `<t3_code_instructions>`, a tekst użytkownika jest w `<user_request>`, i agent czyta go stamtąd:

| Zdanie | Zachowanie agenta |
|---|---|
| „Pick two colours…” | `elicitation/create` z polem `q1` (tablica, opcje Red/warm, Blue/cold, Green/neutral) i `q1_other` |
| „Stream slowly…” | porcje akapitów co 150 ms, dopóki istnieje plik `logs/stream.hold` |
| „Run the tests…” | `session/request_permission` na `bun test`, potem tekst o odmowie albo wyniku |
| „Edit the file…” | prawdziwa zmiana `src/palette.ts` i nowy `src/violet.ts` w repozytorium testowym (diff T3 pochodzi z gita) |
| „Fail now…” | błąd JSON-RPC `-32603` na `session/prompt` |
| inne | odpowiedź w Markdownie (lista, blok kodu, kod w linii) i jedno narzędzie „Read” |

Symulacja dotyczy wyłącznie dostawcy modelu. Okno, serwer, kolejka żądań, zapis stanu i git to prawdziwy T3 6517.

## SES-01: co zmierzono na wzorcu

Wiadomość „Pick two colours and suggest one more.”, pytanie „Which colours?”, nagłówek „Colours”, `multiSelect`, opcje Red (warm), Blue (cold), Green (neutral).

| Krok | Wynik na T3 6517 |
|---|---|
| Po wysłaniu | Baner nad kompozytorem: przycisk nagłówka „Colours” (`aria-expanded`), akapit „Which colours?”, grupa „Which colours?” z trzema przyciskami `aria-pressed`. Każdy przycisk ma etykietę, opis i skrót. Żadna opcja nie jest zaznaczona. Wątek w pasku bocznym ma znacznik „Input”. |
| Skróty | W polu wiadomości skróty mają postać „⌥1”, „⌥2”, „⌥3”. Przy fokusie poza polem postać „1”, „2”, „3”. |
| Blue, potem Red | Zaznaczone Red i Blue (kolejność zaznaczenia nie zmienia kolejności opcji). Podpowiedź pola: „Type your own answer, or leave this blank to use the selected option”. |
| Wpisano „Violet” | **Własny tekst zastępuje zaznaczenie.** Obie opcje stają się niezaznaczone, pole zawiera „Violet”, a Submit pozostaje aktywny (`pendingUserInput.ts`: `isPendingUserInputOptionSelected` zwraca false przy niepustym tekście). |
| Submit | Agent dostaje `{"action":"accept","content":{"q1_other":"Violet"}}`. Nie ma pola `q1`. |

Ta ostatnia różnica jest najważniejsza dla ADE. W ADE (`serve.e2e.ts`, test SES-01) zaznaczenia zostają obok własnego tekstu, a CLI dostaje `Red, Blue, Violet`. T3 6517 wysyła sam tekst. Zgodność „1:1” wymaga decyzji, którą z dwóch semantyk przyjąć. Zapis w [questions.md](questions.md) nazywa to zamierzoną różnicą („T3 traktuje tekst jako zastąpienie”).

Geometria baneru z `ses01-*.json` (piksele CSS, jasny motyw, różnice między motywami dotyczą tylko kolorów):

| Okno | Formularz (x, y, szer.×wys.) | Nagłówek | Opcja | Pole wiadomości | Submit |
|---|---|---|---|---|---|
| 720×620 | 48, 255,25, 624×344,75 | 572×36, promień 12 | 540×50, promień 6 | 598×54 | 70,77×28, 14 px/500 |
| 1100×780 | 310,5, 415,25, 736×344,75 | 684×36 | 652×50 | 710×54 | 70,77×28 |
| 1440×900 | 380, 535,25, 736×344,75 | 684×36 | 652×50 | 710×54 | 70,77×28 |

Formularz ma stałą wysokość 344,75 px we wszystkich trzech oknach, a pole wiadomości zachodzi na jego dół (zakładka pod kartą).

## Pozostałe stany: obserwacje

- **Błąd.** Błąd JSON-RPC agenta daje w aktywności wpis „Provider error” z tekstem „Provider turn failed.” Treść błędu z agenta („Synthetic provider failure…”) nie jest pokazana. Pole wiadomości zostaje aktywne.
- **Zgoda.** W trybie Supervised (menu „Permissions: …” w kompozytorze) pojawia się grupa „Command approval” z kodem `bun test` i przyciskami „Allow once”, „Deny”, „More approval options”. Podpowiedź pola: „Send a message to decline and redirect the agent”. Tura wisi, a wątek ma „Working”. Pełny dostęp („Full access”, ustawienie domyślne) zatwierdza bez pytania.
- **Strumień.** Wiersz „Working for Ns” i przycisk „Stop generation” w trakcie tury. Po zakończeniu pojawia się wiersz „Done”.
- **Zaproszenie „Enjoying T3 Code?”** zasłania prawy dolny róg, dopóki nie zostanie odrzucone. `setup.sh` ustawia `githubStarPromptDismissed: true`, a `states.cjs` zamyka je, gdy się pojawi.
- **Obciążenie.** Podczas przebiegów Studio miało średnie obciążenie 30–70, a T3 pokazywał „artur’s Mac Studio is overloaded”. Czasy oczekiwania w skryptach są hojne, a zrzuty nie zależą od czasu.

## Jak uzyskać te same stany w ADE

Do porównania z oknem ADE ustaw te same parametry: okno 720×620, 1100×780, 1440×900, skala 2, `scale:'css'`, jasny i ciemny motyw.

| Stan | Punkt wyjścia w ADE | Uwaga |
|---|---|---|
| SES-01 | `ade/web/e2e/serve.e2e.ts`, test „SES-01: the CLI receives several GUI choices…”. Z `ADE_SERVE_SHOTS=<katalog>` zapisuje `question-<szer>-<motyw>.png`. Ten test już wybiera Blue i Red i wpisuje „Violet”. | Test powstał przy formularzu CLI, a w ADE tekst nie zastępuje wyborów. Zestawiaj najpierw stan przed wpisaniem „Violet”, a stan po wpisaniu traktuj jako znaną różnicę. |
| Uniwersalny formularz ACP | `ade/web/e2e/question.e2e.ts` i `question-agent.ts` (skryptowany agent) | Nie odtwarza wariantu Antigravity. |
| Strumień, zgoda, kolejka | `serve.e2e.ts` (`shared.model.pause`, testy „Stop closes a pending …”) | Fikstura modelu z realnym `agent serve`. |
| Błąd, menu, diff, terminal | do wskazania: potrzebne nowe testy lub rozszerzenie `serve-panels.e2e.ts`, `diff-large.e2e.ts`, `thread.e2e.ts` | Nie sprawdzano, które z nich już pokrywają te stany. |
| Długi wątek | 14 tur z `Describe the palette module, turn N.` | Ta sama treść musi trafić do ADE, żeby łamanie wierszy było porównywalne. |

## Odtworzenie na Studio

```sh
cd ade/scripts/reference-6517 && ./push.sh                 # kopiuje narzędzia na Studio
ssh studio bash -s < setup.sh                               # prywatny HOME, git testowy, atrapa agy
ssh studio bash -s < start.sh                               # jedna aplikacja: CDP 26173
./run.sh ses01.cjs                                          # SES-01 + macierz zrzutów
./run.sh states.cjs stream|deny|error|long|menu|diff|terminal
ssh studio bash -s < stop.sh                                # zamyka tylko tę kopię
```

Po `setup.sh` i `start.sh` na pustym HOME projekt i połączenie z dostawcą trzeba dodać raz (`bootstrap.cjs`). W tym przebiegu wykonano te kroki ręcznie przez CDP: „Add project” → „Local folder” → ścieżka `…/workspace/colours-demo` → „Add”, potem Ustawienia → Providers → Antigravity → „Connect” (model „Synthetic 1”).

## Ograniczenia i następne kroki

1. `bootstrap.cjs` i cały `all.sh` wymagają jeszcze osobnego przebiegu na nowym profilu. Stanów z bieżącego katalogu nie należy nadpisywać.
2. Przy powtórce diffu użyć świeżego repozytorium testowego. Po pierwszej edycji Git pokazywał `M src/palette.ts` oraz `?? src/violet.ts`.
3. Zestawić pary zrzutów z ADE (nałożenie i różnica, np. przez `compare.sh` z `$d`) i dopiero wtedy aktualizować wiersze tabeli.
4. Zdecydować, czy ADE ma przyjąć semantykę „tekst zastępuje wybór” z T3 6517 (patrz SES-01).
