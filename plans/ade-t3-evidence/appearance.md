# Wygląd, motywy i typografia — dowody (T3-143, T3-144, T3-145)

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (źródła tylko do odczytu: `/tmp/ade-t3-6517.S7fUck/t3`).
- **UI:** `@rokartur/ui` 6.0.1, TanStack (Hotkeys, Query, Router) bez zmian wersji.
- **Zakres plików:** nowe `ade/web/src/appearance*.ts(x)`, `ade/web/src/appearance*.css`, `ade/web/e2e/appearance*.ts`, ten dokument; edycje `ade/web/src/theme.ts` i `theme.test.ts` (zachowane zachowanie dawne).
- **Weryfikacja:** wyłącznie na Studio w scratchu `/tmp/ade-t3-6517.S7fUck/appearance` (`cp -cR` z `/tmp/ade-t3-6517.S7fUck/src/ade/web`, autorskie pliki synchronizowane `rsync`). Nic nie uruchamiano lokalnie.

> Stan: oczekiwania z sekcji 1 zostały zapisane przed pierwszą zmianą kodu; stan każdego wiersza i dowody są w sekcji 3.

## 1. Oczekiwania i przypadki brzegowe (zapisane przed zmianami)

### 1.1 Ustawienia i trwałość (T3-143)

| ID | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| A-01 | Domyślne: schemat `system`, kontrast 100, szkło 80, szerokość czatu `comfortable`, wspólna szerokość panelu wyłączona, animacja paneli 0 ms, identyfikacja środowiska `artwork`. | Brak zapisu = domyślne bez błędu. |
| A-02 | Kontrast 50–200 i szkło 40–100 są przycinane do zakresu i zaokrąglane do liczb całkowitych; animacja paneli 0–400 ms. | `NaN`, ciąg, `Infinity`, ujemne, ułamki w zapisie → wartość domyślna lub przycięta, nigdy wyjątek. |
| A-03 | Zapis w `localStorage` pod jednym kluczem z wersją; zmiana jest widoczna po ponownym wczytaniu strony (restart okna) i w drugim oknie (zdarzenie `storage`). | Uszkodzony JSON → domyślne, stan `damaged`, następny zapis nadpisuje tylko własne pola; nieznane pola najwyższego poziomu przeżywają zapis. |
| A-04 | Zapis w nowszej wersji formatu (`version` > obsługiwanej) nie jest nadpisywany; interfejs pokazuje komunikat, a zmiany obowiązują do końca sesji. | Znane pola z nowszego zapisu są użyte, jeśli mają poprawny typ. |
| A-05 | Zapis nieudany (pełna/zabroniona pamięć) zwraca błąd widoczny w interfejsie (`role=alert`); wartość obowiązuje w sesji. | Nic nie jest zgłaszane po cichu. |
| A-06 | Schemat jasny/ciemny/systemowy ustawia `data-theme` przed pierwszym malowaniem (hak startowy synchroniczny); zmiana systemu przy `system` przemalowuje. | Zmiana OS podczas ustawionego `light`/`dark` niczego nie zmienia. |
| A-07 | Niezależne motywy dla trybu jasnego i ciemnego; slot jasny przyjmuje tylko motyw z paletą jasną, ciemny — z ciemną. | Usunięty/nieznany motyw w slocie → motyw domyślny Agenta, bez wyjątku; zastrzeżone ID (`system`, `light`, `dark`, `agent`, wbudowane) odrzucane przy imporcie. |
| A-08 | Kontrast: przy <100 teksty i obramowania są mieszane w stronę tła, przy >100 w stronę koloru tekstu (obramowania 4× słabiej); 100 nie zmienia niczego (żadnych nadpisań). | Zmiana motywu przemalowuje kontrast na nowej bazie (nie kumuluje się). |
| A-09 | Wysoki kontrast: `system` podąża za `prefers-contrast: more`, `on` wymusza; efektywny kontrast ≥150 i mocniejszy obrys fokusu. | `forced-colors: active` — kolory nie są nadpisywane (system wygrywa), ustawiony tylko atrybut. |
| A-10 | Ograniczenie ruchu: `system` podąża za `prefers-reduced-motion`, `on` wymusza; wtedy czas animacji paneli = 0 niezależnie od suwaka, a przejścia/animacje CSS skrócone. | Podgląd animacji paneli nie rusza się przy ograniczonym ruchu i mówi o tym tekstem. |
| A-11 | Szerokość czatu `comfortable`/`wide`/`full` ustawia atrybut i zmienną CSS; wspólna szerokość panelu i tryb identyfikacji środowiska są widoczne dla konsumentów (migawka + atrybuty). | Nieznana wartość w zapisie → domyślna. |
| A-12 | Szkło 40–100 steruje przezroczystością powierzchni wyskakujących i paska bocznego (zmienna `--appearance-glass`). | 100 = pełna nieprzezroczystość, bez `backdrop-filter`. |

### 1.2 Typografia (T3-144)

| ID | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| T-01 | Rozmiary: interfejs 12–20 (dom. 16), kompozytor 12–20 (14), kod/diff 10–18 (13), terminal 8–20 (12); wartości poza zakresem przycinane. | Ułamki zaokrąglane; `NaN` → domyślna. |
| T-02 | Rodziny czcionek: interfejs, kompozytor, kod, terminal; puste = domyślny stos Agenta; niepuste = własne nazwy z domyślnym stosem jako zapasowym. | Wstrzyknięcie (`;`, `{}`, `url(`, `\`, `<`, nawiasy) jest odrzucane/czyszczone, wynik nie zawiera tych znaków; maks. 200 znaków, maks. 8 rodzin. |
| T-03 | „Separate fonts” (zaawansowane): wyłączone → kompozytor dziedziczy interfejs, terminal dziedziczy kod (rodzina i rozmiar); włączone → niezależne. | Włączenie/wyłączenie nie gubi wpisanych wartości. |
| T-04 | Wygładzanie czcionek tylko macOS (`-webkit-font-smoothing`), wiersz ukryty na innych systemach. | Na innych systemach zapis zachowany, ale nieużywany. |
| T-05 | Ustawienia typografii są widoczne dla konsumentów: zmienne CSS `--font-sans/--font-mono/--appearance-font-*` oraz migawka (`terminal.family/size`) do xterm/CodeMirror. | Zmiana zmienia migawkę i wywołuje subskrybentów dokładnie raz. |
| T-06 | Wskaźnik dostępności czcionki (sonda canvas) dla wpisanej rodziny: „Installed”/„Not found”; brak blokady zapisu. | Pusta/generyczna rodzina = „default”. |

### 1.3 Motywy, edytor, import, CSS (T3-145)

| ID | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| M-01 | Wbudowane motywy Agenta (domyślny, Grove, Ocean, Ember, Iris), każdy z paletą jasną i ciemną; wybór podgląda się po fokusie/najechaniu i wraca po opuszczeniu; zatwierdzenie jest jednym wpisem historii. | Podgląd nie zapisuje do `localStorage`. |
| M-02 | Import JSON: format Agenta (`name`, `mode`, `colors`), plik motywu T3 (`version`, `appearance`, `colors`, `variants`, `css`, `syntax`) i motyw VS Code (JSONC z komentarzami, końcowymi przecinkami, `type`, `colors`, `tokenColors`). | Plik >512 KiB, nie-JSON, brak kolorów, kolory nieliteralne (`url()`, `var()`), nazwa >48 znaków, zastrzeżone ID, duplikat ID — odrzucone z konkretnym komunikatem, nic nie zmienia stanu. |
| M-03 | Kolory są literalne (`#rgb[a]`, `#rrggbb[aa]`, `rgb()/hsl()/oklch()/oklab()/lab()/lch()/color-mix()` bez `var`/`url`) lub `ACCENT[aa]` (kompatybilność z `ade/src/ui/themes.rs`). | `ACCENT` zastępowany akcentem systemu przy malowaniu. |
| M-04 | Edytor palety (`mod+alt+shift+t`): edycja kolorów na żywo, podgląd bez zapisu, Zapisz/Anuluj; nazwa ≤48 znaków; powielanie, zmiana nazwy, usuwanie (cofalne); edycja wbudowanego tworzy kopię. | Anulowanie wraca do dokładnego stanu sprzed edycji, w tym DOM. |
| M-05 | Eksport JSON (kopiuj do schowka i pobierz) odtwarzalny: eksport → import daje równoważny motyw. | Eksport motywu z CSS zawiera CSS po oczyszczeniu. |
| M-06 | Własny CSS: domyślnie **wyłączony** (zgoda w ustawieniach); po włączeniu stosowany tylko z aktywnego motywu, po oczyszczeniu. Odrzucane: `@import`, `@namespace`, `url()` poza `data:image/*` i `#id`, `image-set()`/`image()`/`src()`/`cross-fade()`/`element()`/`paint()`/`expression()`, `javascript:`, `-webkit-app-region`/`app-region`, `behavior`, `-moz-binding`, reguły celujące w selektory zgód/pytań/sekretów, nieznane at-reguły, zagnieżdżenie >8, rozmiar >64 KiB. | Obejścia przez ucieczki CSS (`\75rl(`), komentarze, wielkość liter, `var()` z URL w zmiennej własnej, zagnieżdżone `@media` — wszystkie odrzucone. Lista usuniętych elementów widoczna w edytorze. |
| M-07 | Odzyskiwanie: `mod+alt+a` zawsze (także przy ukrytym UI) wyłącza własny CSS i przywraca motyw domyślny trybu; `mod+alt+shift+a` przełącza system→jasny→ciemny. | Skrót działa w polu tekstowym; nie koliduje z IME (pomija kompozycję). |
| M-08 | Motyw może nieść kolory składni (VS Code `tokenColors`, T3 `syntax`), udostępniane jako `--appearance-syntax-*` i w migawce. | Nieobsługiwane zakresy pomijane z raportem w komunikacie importu. |

### 1.4 Cofanie, klawiatura, dostępność

| ID | Oczekiwany wynik |
|---|---|
| U-01 | Każda zmiana ustawienia/motywu to jeden wpis historii (maks. 50); „Undo”/„Redo” w stronie i `mod+z`/`mod+shift+z` poza polami tekstowymi; cofnięcie przywraca DOM i zapis. |
| U-02 | „Reset section” przywraca domyślne sekcji jednym, cofalnym krokiem. |
| K-01 | Cała strona obsługiwana klawiaturą: suwaki strzałkami/Home/End/PageUp/PageDown, grupy segmentowane strzałkami, `Esc` zamyka stronę (gdy brak otwartego dialogu), Tab porusza się w logicznej kolejności; fokus trafia na nagłówek po otwarciu. |
| K-02 | Dostępność: nagłówki h1/h2, wszystkie kontrolki mają nazwy, suwaki `aria-valuetext`, komunikaty `role=status`/`alert`, kontrast tekstu ≥4.5:1 (axe bez naruszeń w jasnym i ciemnym). |

## 2. Kontrakt integracji (dla właściciela montażu)

Pełny opis jest w nagłówku `ade/web/src/appearance.ts`. W skrócie:

- `main.tsx`: wywołać `installAppearance({ openPage })` zamiast `showTheme()`, **przed** `createRoot`. Maluje zapisany motyw, czcionki i rozmiary synchronicznie, śledzi system (schemat, ograniczony ruch, kontrast, `forced-colors`), drugie okno (zdarzenie `storage`) i dwa skróty. Zwraca funkcję wyłączającą. Wywołanie dwukrotne jest bezpieczne.
- Strona: `<AppearancePage close={…} />` z `./appearance-page` (`<section aria-label="Appearance">`, fokus na `h1` po otwarciu, `Esc` zamyka, gdy nie ma otwartego dialogu).
- Konsumenci: `useAppearance()` w React; `appearanceSnapshot()` / `subscribeAppearance()` poza Reactem (xterm, CodeMirror).
- Skróty (rejestracja w `keys.ts` należy do właściciela): `mod+alt+shift+a` przełącza system → jasny → ciemny, `mod+alt+a` wyłącza własny CSS, a gdy go nie ma — woła `openPage` i wysyła zdarzenie `appearance:select-theme`. Obie działają w każdym polu. Skróty strony: `mod+z`, `mod+shift+z` (`Ctrl+Y` poza macOS), `mod+alt+shift+t` (edytor motywu).
- Zmienne CSS na `:root`: `--appearance-font-{sans,code,composer,terminal}`, `--appearance-font-size-{ui,prompt,code,terminal}`, `--appearance-panel-duration`, `--appearance-glass`, `--appearance-syntax-*`. Atrybuty: `data-chat-width`, `data-env-identification`, `data-shared-panel-width`, `data-reduced-motion`, `data-high-contrast`, `data-forced-colors`, `data-glass`, `data-code-font`.
- Arkusz `appearance.css` jest importowany przez `appearance.ts`; `index.css` nie wymaga zmian (suwaki są natywnym `<input type=range>` ze stylem z tokenów kitu).

## 3. Wyniki

Wszystkie polecenia uruchamiano na Studio w `/tmp/ade-t3-6517.S7fUck/appearance/web` (kopia `cp -cR`, pliki autorskie przez `rsync`); lokalnie nic nie uruchamiano, nic nie zatwierdzano.

### 3.1 Kolejność: czerwone → zielone

1. Oczekiwania (sekcja 1) i testy jednostkowe powstały przed implementacją. Pierwszy przebieg `vitest run src/appearance` zakończył się czerwono (brak modułów) — `appearance/red-1.log`.
2. Po implementacji: 5 plików, 93 testy zielone — `appearance/green-1.log`.
3. Błędy znalezione w trakcie e2e i naprawione (każdy ma teraz test):
   - **CSS zapisany w otwartym edytorze nie działał**: podgląd edycji trzymał kopię motywu sprzed zapisu CSS. Teraz podgląd nakłada tylko paletę edytowanego trybu na aktualnie zapisany motyw. Dodany test w `appearance-store.test.ts` (94. test).
   - **Esc w polu czcionki cofał do podglądu, nie do zapisu** i zostawiał podgląd. Teraz wraca do wartości z chwili wejścia w pole, nie zatwierdza przy blurze i zdejmuje podgląd.
   - **Lista wyboru motywu bez nazwy dostępnej** (przycisk `combobox` miał tylko wartość). Teraz nazwa to „Dark theme: Agent”.
   - Rząd ustawień nie zawijał się w wąskim oknie; karty motywów rozciągały się przez regułę rzędu; nieaktywne segmenty kitu miały kontrast 4.39:1 w jasnym motywie (axe `color-contrast`) — poprawione w `appearance.css` tylko na tej stronie.
   - Edytor pokazywał „inherited” bez wartości dla motywów wbudowanych; teraz pole i próbka pokazują kolor odczytany z interfejsu przy otwarciu edytora.
   - Test własny: kolor `Focus ring` bywa równy `Text`, więc inspektor podaje oba tokeny (to dane, nie błąd).

### 3.2 Bramka końcowa (ostatni przebieg)

| Sprawdzenie | Wynik |
|---|---|
| `vitest run src/appearance src/theme` | 5 plików, **94 testy zielone** (css 19, themes 20, model 23, store 29, theme 3) |
| `oxlint` na plikach autorskich | 0 ostrzeżeń, 0 błędów |
| `oxfmt --check` na plikach autorskich | wszystkie poprawnie sformatowane |
| `tsc --noEmit` | 0 błędów w `appearance*` i `theme*`; pozostałe 21 błędów jest w plikach spoza zakresu (istniały przed zmianą) |
| e2e `e2e/appearance.e2e.ts` (Playwright, Chromium headless, strona-uprząż z prawdziwym `installAppearance` i `AppearancePage`) | **32 testy zielone** (`appearance/e2e-5.log`) |
| pełne `vitest run` w scratchu | 605 zielonych, 3 czerwone w `src/thread.test.ts`: brakuje katalogu `tests/` obok `web/` w scratchu (ENOENT na `acp-events.jsonl`), czyli artefakt kopii, nie zmiana kodu |

Zakres e2e (32 testy): schemat systemowy/wybrany i restart; podgląd motywu po najechaniu bez zapisu, wybór, restart; wybór motywu samą klawiaturą; osobne motywy jasny/ciemny; kontrast klawiaturą z wpływem na obliczone kolory tekstu i obramowań oraz cofnij/ponów (przyciski i `mod+z`); przycinanie wartości spoza zakresów z zapisu; wysoki kontrast systemowy (`prefers-contrast: more`) i wymuszony; `forced-colors`; ograniczony ruch systemowy i ustawiony (zerowe przejścia); szerokość czatu i szkło (okno listy); rozmiar interfejsu z klawiatury z cofnięciem i restartem; rodzina czcionki (podgląd, Enter, Esc, odporność na `;{}`); osobne czcionki (kompozytor); reset typografii jako jeden krok; import Agenta z zapisem po restarcie, duplikat, zmiana nazwy, usunięcie i cofnięcie; eksport→import; import T3 i VS Code oraz nota o nieznanym kolorze; odrzucenie plików (nie-JSON, `url()`, `var()`, zastrzeżone ID, wersja 9) bez zapisu; edytor (podgląd na żywo, kolor nieprawidłowy blokuje zapis, Anuluj przywraca DOM, Zapisz robi kopię „Agent 2”); inspektor; własny CSS (domyślnie wyłączony, obrys działa po włączeniu, karta zatwierdzenia nietknięta, zdalny `url()` i `@import` odrzucone — sprawdzone w arkuszu, nie tylko w kodzie); klawisz ratunkowy; cykl schematu; nowsza wersja zapisu nietknięta; uszkodzony zapis; nieznane pola zachowane; fokus na `h1`, `Esc`; Tab przez wszystkie kontrolki z nazwami; axe (z `color-contrast`) w jasnym i ciemnym dla strony, edytora i dialogu; pułapka fokusu dialogu.

### 3.3 Stan wierszy oczekiwań

Legenda: ✔ potwierdzone testem (jednostkowym `U` i/lub e2e `E`), ◐ zaimplementowane, nie sprawdzone osobno w przeglądarce, ✘ różnica (sekcja 3.4).

| ID | Stan | Dowód / uwaga |
|---|---|---|
| A-01 | ✔ U | `appearance-model.test.ts`; w e2e nic nie jest zapisane przed zmianą. |
| A-02 | ✔ U E | Przycinanie i `NaN` w teście modelu; e2e „wartość poza zakresem w zapisie”. |
| A-03 | ✔ U E ◐ | Zapis, restart, uszkodzony JSON, nieznane pola — e2e. Odświeżenie drugiego okna (`storage` → `reload`) pokryte tylko testem sklepu; e2e drugiego okna (`session.another`) przygotowane w hoście, nie użyte. |
| A-04 | ✔ U E | Zapis w wersji 99 nietknięty po zmianie ustawienia. |
| A-05 | ✔ U | Błąd zapisu zwracany i pokazywany jako `role=alert` (test sklepu z pamięcią rzucającą `QuotaExceededError`); bez e2e. |
| A-06 | ✔ E ◐ | `data-theme` i przemalowanie przy zmianie systemu — e2e. „Przed pierwszym malowaniem” wynika z synchronicznego `installAppearance` przed `createRoot`; moment pierwszego malowania nie był mierzony. |
| A-07 | ✔ U E | Sloty i wracanie do motywu domyślnego; lista wyboru pokazuje tylko motywy z paletą trybu. |
| A-08 | ✔ U E | Obliczone kolory tekstu i obramowania zmieniają się z kontrastem i wracają po cofnięciu do dokładnie pierwotnych. |
| A-09 | ✔ U E | `prefers-contrast: more`, wymuszenie, `forced-colors`. |
| A-10 | ✔ U E | `prefers-reduced-motion` i ustawienie; przejścia ≈0 s. |
| A-11 | ✔ E ◐ | Atrybuty ustawiane; spożycie przez właściciela układu (`.chat-body`, panel, środowisko) — poza moimi plikami. |
| A-12 | ✔ E ◐ | `--appearance-glass` ustawiane, reguła dla `[role=menu|listbox|dialog]` sprawdzona na wyskakującej liście; pasek boczny nie został sprawdzony (nie ma go w uprzęży). |
| T-01…T-03 | ✔ U E | Rozmiary, rodziny, wstrzyknięcie, dziedziczenie przy wyłączonych osobnych czcionkach (kompozytor w e2e). |
| T-04 | ✔ U ◐ | Wiersz tylko na macOS; nie sprawdzano na innym systemie. |
| T-05 | ✔ U | Migawka i zmienne; terminal/CodeMirror muszą ją odczytać (patrz 3.4). |
| T-06 | ◐ | Sonda canvas i opis „Installed/Not found” działają w stronie; brak osobnego testu wartości (zależy od czcionek urządzenia). |
| M-01 | ✔ E | Podgląd bez zapisu, zatwierdzenie jednym krokiem historii. |
| M-02 | ✔ U E | Agent, T3 (z wariantami, `css`, `syntax`), VS Code (JSONC); odrzucenia. |
| M-03 | ✔ U | Literalne kolory i `ACCENT[aa]`. |
| M-04 | ✔ E ◐ | Edytor, podgląd, Anuluj, Zapisz→kopia, duplikat, nazwa, usunięcie z cofnięciem. Skrót `mod+alt+shift+t` zaimplementowany, bez osobnego testu. |
| M-05 | ✔ U E | Eksport→import w jednostkowym i e2e. Przyciski Kopiuj/Pobierz bez testu schowka. |
| M-06 | ✔ U E | Zestaw obejść (ucieczki, komentarze, `var()` z URL, zagnieżdżone at-reguły) w `appearance-css.test.ts`; w e2e skutek w przeglądarce. |
| M-07 | ✔ U E | Ratunek i cykl schematu z pola spoza strony. |
| M-08 | ✔ U ◐ | Kolory składni w migawce i `--appearance-syntax-*`; nikt ich jeszcze nie czyta. |
| U-01 | ✔ U E | Historia 50 kroków, `mod+z`, `mod+shift+z`, przyciski. |
| U-02 | ✔ E | „Reset color settings” i „Reset typography” — jeden krok cofania (e2e dla typografii). |
| K-01 | ✔ E | Suwaki strzałkami/Home/End, segmenty, siatka motywów strzałkami i Spacją, `Esc`, Tab. |
| K-02 | ✔ E | axe z `color-contrast` bez naruszeń (jasny i ciemny; strona, edytor, dialog); suwaki z `aria-valuetext`. |

### 3.4 Pozostałe różnice i otwarte punkty (jawnie)

1. **Trwałość w `localStorage`** (`agent.appearance.v1`), nie w `settings.json` Rusta ani w ustawieniach serwera — te pliki nie są moje. Skutek: ustawienia są per profil okna, bez synchronizacji między urządzeniami.
2. **Brak wyszukiwania motywów w Open VSX**: CSP okna (`connect-src ipc: http://ipc.localhost`) blokuje sieć z webview. Import jest z pliku lub wklejenia.
3. **Brak obrazów tła motywu** i brak publikowania motywów na serwer.
4. **Konsumenci poza moimi plikami**: terminal (`terminal-view.tsx` rysuje 13 px JetBrains Mono, nie czyta `terminal.family/size`), CodeMirror/diff, kolory składni, wspólna szerokość panelu i znacznik środowiska. Udostępnione jako migawka, zmienne i atrybuty; wpięcie należy do właściciela.
5. **Domyślny stos mono** pozostaje stosem Agenta; domyślne rozmiary: interfejs 16, kompozytor 14, kod 13, terminal 12 (T3), ale terminal Agenta renderuje dziś 13 px.
6. **Skróty** `mod+alt+a`, `mod+alt+shift+a` działają przez własny nasłuch w `installAppearance`; rejestracja w `keys.ts` (lista skrótów w interfejsie) i `index.css` (nie jest potrzebna) — decyzja właściciela.
7. **`useReducedMotion` z kitu** podąża tylko za media query, nie za ustawieniem strony; animacje kitu sterowane JS nie zatrzymają się samym ustawieniem (CSS-owe tak).
8. **Brak** polecenia CLI `theme set/clear/show`, narzędzi agenta `t3_theme_set/read` i skoku z wyszukiwarki ustawień (poza moimi plikami).
9. **Strona nie była uruchomiona w prawdziwym oknie aplikacji** (CEF/Tauri): brak montażu w migawce `nav8` (w `nav8` brak `AppearancePage`), a Studio zostało zwolnione na prośbę właściciela. Host e2e ma tryb aplikacji (`ADE_APP`, trasa `#/appearance`, `ADE_APPEARANCE_HASH`) — **nieprzetestowany**; wszystkie 32 testy przeszły w trybie przeglądarkowym (`ADE_APPEARANCE_URL`).
10. **Szkło**: selektory `[role=menu|listbox|dialog]` zostały sprawdzone tylko na liście kitu; inne wyskakujące powierzchnie aplikacji mogą wymagać własnej klasy.
11. **Kolory kitu poza stroną**: kontrast nieaktywnych segmentów kitu (4.39:1) poprawiłem tylko na tej stronie; w pozostałych miejscach aplikacji pozostaje wartość kitu.
12. W `theme.ts` dodano `setThemeLayer`, `onThemePainted` i pusty `catch` dla odrzuconego `systemAccent()` (łagodna zmiana wobec wersji dawnej). `themeOf`, `Appearance` i `VARIABLES` bez zmian; test w `theme.test.ts` pilnuje zgodności `KIT_TOKENS` z `VARIABLES`.

### 3.5 Pliki i scratch

- Nowe: `ade/web/src/appearance{,-apply,-controls,-css,-inspector,-model,-page,-store,-themes,-themes-panel}.ts(x)`, `appearance.css`, testy `appearance-{css,model,store,themes}.test.ts`, `ade/web/e2e/appearance.e2e.ts`, `ade/web/e2e/appearance-host.ts`, ten dokument. Zmienione: `ade/web/src/theme.ts`, `theme.test.ts`.
- Scratch na Studio: `/tmp/ade-t3-6517.S7fUck/appearance/` (`web/`, `assets/`, logi `red-1.log`, `green-1.log`, `e2e-1..5.log`, `shots/`). Uprząż (`web/appearance-harness.html`, `web/src/appearance-harness.tsx`, sondy `probe-appearance-*.mjs`, `shot-appearance-views.mjs`) jest tylko w scratchu, nie w repozytorium. Serwer Vite (port 5391) zatrzymany po ostatnim przebiegu.
- Uruchomienie e2e w uprzęży: `ADE_APPEARANCE_URL=http://127.0.0.1:5391/appearance-harness.html APPEARANCE_CHROMIUM=<chrome-headless-shell 1260> npx playwright test e2e/appearance.e2e.ts`.
