# Pakowanie `ade/web`: rozmiar chunków, zimny start, edytor, galeria (NAV-20), gramatyki

- **Wiersze tabeli głównej:** NAV-20 (galeria `@rokartur/ui` poza produkcją), gotowość produkcyjna z sekcji 8–9
  planu (wydajność startu, „nie wyciszaj ostrzeżeń, nie rozluźniaj limitów”). Tabeli parytetu ten pas nie zmienia.
- **Autor pasa:** podagent „bundling”. Pliki pasa: `ade/web/vite.config.ts`, `ade/web/src/components-page.tsx`,
  `ade/web/src/components-page.css` (bez zmian), nowe: `ade/web/bundling.ts` (wtyczka Vite i grupy chunków),
  `ade/web/src/bundling.test.ts`, `ade/web/src/gallery.d.ts`, `plans/ade-t3-evidence/bundling-contracts.py` (zapis
  kontraktów K1–K8 jako skrypt), ten plik. Pas **nie zmienia** `main.tsx`, `index.css`, `router.tsx`,
  `workspace.tsx`, `files-tab.tsx`, `file-editor.tsx`, `terminal-view.tsx`, `tab-content.tsx`, `composer.tsx`,
  `e2e/*`, `package.json`, `bun.lock`, `icons.ts`, `pdf-assets.ts`, `tsconfig.json`, CI, `node_modules`. Zmiany w nich
  są niżej jako kontrakty; K1–K8 włączył rodzic 2026-12-20 18:58 UTC (nav16) skryptem, po próbie na Studio.
- **Pomiary:** wyłącznie na Studio, w lustrach `/tmp/ade-t3-6517-bundling-S7fUck/<nazwa>/` (rsync drzewa bez `dist`,
  `node_modules` i `target`), jedna kompilacja naraz. Godziny niżej w UTC (Studio i Mac: UTC+1). Lustra:
  `base` = drzewo z 17:38 przed zmianami pasa; `w7o` / `w7` = drzewo z 18:43 bez pasa / z pasem i K1–K8; `w7p` = z
  plikami pasa, bez K1–K8; `w7l` = `w7` bez submodułu (Lucide); `w7m` = `w7` z drugim wejściem (`mobile.html`); `w7g`
  = `w7` z `ADE_GALLERY=1`; `w8` / `w8p` / `w8m` = drzewo z 18:53 z K1–K8 / bez nich / z drugim wejściem.
  `node_modules`: `bun install --frozen-lockfile` na klonie APFS poprzedniego lustra. `ade/assets/iconly` to dowiązanie
  do prywatnej kopii `/tmp/ade-t3-6517.S7fUck/iconly-parent/ade/assets/iconly` (SVG Iconly nie trafiają do
  repozytorium ani do lustra). Narzędzia: Vite 8.4.2, Rolldown 1.4.0, Shiki 4.6.1, `@rokartur/ui` 6.0.1, Node 26.15.1,
  Bun 1.5.0. HEAD `5361bbe1` plus niezatwierdzone zmiany drzewa z podanej godziny.
- **Narzędzia pomiaru (poza repozytorium, w `/tmp/ade-t3-6517-bundling-S7fUck/`, logi w `logs/`):**
  `report-build.mjs` uruchamia `vite build` z dodatkową wtyczką, która zapisuje każdy plik wyjściowy (rozmiar po
  minifikacji, gzip, wejście, importy statyczne i dynamiczne, arkusze CSS chunku, moduły z długością przed
  minifikacją) i graf modułów; `pages.mjs` (co strona ładuje przed pierwszą klatką, obcy i przedwczesny kod, kolejność
  CSS według `<link>`), `savings.mjs` i `cut.mjs` (ile kodu opuści start po zamianie importu na dynamiczny),
  `css-diff.mjs` (klasy CSS z galerią i bez, szukane w źródłach bundla), `fmtcheck.sh` (czy kod kontraktów jest
  zgodny z oxfmt), `build.sh`. Starsze: `analyze.mjs`, `srcmods.mjs`, `chains.mjs`, `reach.mjs`, `grammar.mjs`.
  Rozmiary w tabelach z `report-build.mjs` (kod w `generateBundle`); wtyczka `bundling.ts` mierzy kod zapisany na dysk
  i podaje dla startu o 0,3% mniej (`w7`: 1956,7 wobec 1962,3 kB).

## Stan przed (Studio, `base`, drzewo z 17:38, `logs/base-build.log`, `logs/base-report.json`)

Porównanie przed/po na tym samym, nowszym drzewie jest w „Wynikach”.

`vite build` 4,5–5,7 s, 1295 plików wyjściowych (1267 chunków JS, 28 zasobów), razem 34,9 MB: JS 27,4 MB, CSS 5,1 MB.

| Plik | Rozmiar | gzip | Kiedy się ładuje | Co w nim jest |
|---|---|---|---|---|
| `index-*.js` (wejście) | **3035,7 kB** | 918,1 kB | przy starcie | 863 moduły, 0 importów statycznych, 450 dynamicznych; kod aplikacji 880 kB przed minifikacją, pakiety 4399 kB: `@rokartur/ui` 563, `react-dom` 537, `@ui-sdk/core` 443, `@xterm/xterm` 413, `@codemirror/view` 334, `motion-dom` 194, `virtual:icons` 178, `@xterm/addon-webgl` 153, `@tanstack/router-core` 114, … |
| `index-*.css` | **2544,5 kB** | 312,2 kB | przy starcie | style aplikacji **plus klasy wszystkich 412 dem**: `index.css` importuje `@rokartur/ui/sources/demos.css` (`@source "../demos/*.tsx"; @source "../components/ui/*.{ts,tsx}"`) |
| `components-page-*.css` | **2532,9 kB** | 309,8 kB | galeria | `index.css` jeszcze raz plus `demos.css` |
| `cpp-*.js` | **785,5 kB** | 53,3 kB | na żądanie | gramatyki `cpp` (moduł 534 kB) i `cpp-macro` (304 kB) w jednym chunku; importują go statycznie `julia`, `org`, `rst`, `ruby`, `typst` (osadzają C++), dynamicznie wejście (`cpp`, `c++`) |
| `emacs-lisp-*.js` | **790,0 kB** | 199,3 kB | na żądanie | jedna gramatyka; reguła `stdlib` (lista funkcji Emacsa w wyrażeniach regularnych) to 752 z 789 kB JSON |
| `pdf.worker.min-*.mjs` | **1264,3 kB** | — | otwarcie PDF | gotowy, zminifikowany worker PDF.js jako zasób (`?url`): Vite go **nie** liczy do ostrzeżenia, choć to JS |
| `pdf-view-*.js` | 470,4 kB | 140,1 kB | otwarcie PDF | `pdfjs-dist` 765 kB przed minifikacją |

Ostrzeżenie Vite: `(!) Some chunks are larger than 500 kB after minification` (wejście, `cpp`, `emacs-lisp`).
Galeria: 420 chunków z modułami dem, 9,97 MB, plus jej CSS 2,5 MB — wszystko w paczce produkcyjnej, choć trasa
`#/components` nie ma pozycji w menu. Gramatyki Shiki: 242 chunki, 7,99 MB, wszystkie przez `import()`.

Skąd biblioteki w wejściu (najkrótszy łańcuch importów statycznych z `src/main.tsx`, `chains.mjs`):

- xterm: `main.tsx → router.tsx → workspace.tsx → terminal-view.tsx` (`workspace.tsx` bierze z niego tylko
  `closeTerminalsBut`, `detachTerminal`, `returnTerminal`, `terminalRunning`; `dock.tsx` `useTerminalTitle`;
  `project-action.tsx` `prepareCommandTerminal`).
- CodeMirror: `main.tsx → router.tsx → workspace.tsx → file-editor.tsx` (`workspace.tsx` bierze z niego tylko
  `flushEditorDrafts`; edytor rysuje `files-tab.tsx`).
- Shiki (rdzeń i silnik JS): `… → thread-view.tsx → @rokartur/ui/markdown → code-viewer.tsx` (biblioteka importuje
  `shiki/core` statycznie; transkrypt potrzebuje Markdown od pierwszej klatki).
- `@ui-sdk/core`, `motion`, `@tanstack/hotkeys`: `main.tsx → memory-editor.tsx → @rokartur/ui/button …` (rdzeń UI).

## Zakres

1. **Ostrzeżenie o rozmiarze chunków.** Usunąć przyczyny, nie objawy: `build.chunkSizeWarningLimit` zostaje 500, bez
   `onwarn`, filtrów logów, `logLevel` ani przenoszenia kodu do zasobów nie-JS, które Vite pomija. Podział tylko
   wzdłuż granic pakietów i modułów, nigdy cięcie jednego modułu na kawałki. Żadna grupa nie dzieli plików, które
   zawsze ładują się razem, tylko po to, by każdy z nich zmieścił się w limicie.
2. **Zimny start.** Mniej JS i CSS przed pierwszą klatką: CSS bez klas dem, edytor i terminal poza ścieżką startu.
   Koszt startu mierzony zawsze w całości (wejście plus wszystkie jego importy statyczne plus CSS z `index.html`), a
   nie tylko największy chunk.
3. **Edytor.** CodeMirror ładuje się przy pierwszym otwarciu pliku do edycji; karta plików pobiera go w tle, gdy
   staje się widoczna, więc plik wybrany z niej otwiera się bez czekania. Zapis szkiców przy zamykaniu działa bez
   załadowanego edytora.
4. **Galeria (NAV-20).** Paczka produkcyjna nie zawiera trasy, dem, ich zależności ani CSS galerii. Kontrolowane
   testowanie: `ADE_GALLERY=1` przy `bun run build` / `bun run tauri build` i serwer deweloperski (`bun run dev`).
5. **Gramatyki.** Każda gramatyka i motyw Shiki poza ścieżką startu; duża gramatyka ładuje się tylko z językiem, który
   jej potrzebuje. Gramatyk, których nie da się rozdzielić wzdłuż granic modułów, nie ukrywać: osobny pomiar.
6. **Raport w każdym buildzie.** Wtyczka `bundling.ts` wypisuje koszt startu i każdy plik ponad limit Vite (także CSS
   i zasoby JS, których Vite nie liczy) i przerywa build produkcyjny, jeśli trafi do niego galeria albo gramatyka
   Shiki wejdzie na ścieżkę startu.

## Przypadki brzegowe (zapisane przed zmianami)

| # | Przypadek | Oczekiwany wynik |
|---|---|---|
| B1 | `ADE_GALLERY` nieustawione lub `0`, `vite build` | brak modułów `@rokartur/ui/demos/*`, brak CSS galerii w `dist`; `#/components` nie pokazuje galerii |
| B2 | `ADE_GALLERY=1 bun run build` / `ADE_GALLERY=1 bun run tauri build` | galeria jak dotąd: 412 dem w jasnym i ciemnym motywie, ikony Iconly albo Lucide, znaki marek |
| B3 | `ADE_GALLERY=true`, `yes`, `2` | build kończy się błędem z poprawną składnią; żadnego zgadywania |
| B4 | `bun run dev` bez zmiennej / z `ADE_GALLERY=0` | galeria dostępna / niedostępna |
| B5 | `bunx rokartur-ui sources` po zmianach | nie dopisuje `sources/demos.css` do `index.css` (galeria importuje dema dynamicznie) |
| B6 | Klasa używana przez aplikację, którą dotąd generował tylko `demos.css` | żadna: porównanie selektorów CSS przed i po oraz wyszukanie usuniętych klas w `src/` |
| B7 | Grupa chunków łapie moduł ładowany leniwie (gramatyka, motyw Shiki, język CodeMirror, demo, PDF.js) | nigdy: grupy dobierają tylko konkretne pakiety; test klasyfikuje przykładowe ścieżki, wtyczka sprawdza wynik buildu |
| B8 | CSS z pakietu (`@xterm/xterm/css/xterm.css`) w grupie JS | zostaje przy module, który go importuje: kolejność kaskady jak przed zmianą |
| B9 | Kolejność wykonania modułów po podziale wejścia | bez zmian efektów: grupy to biblioteki bez efektów zależnych od kolejności względem kodu aplikacji; `installAppearance()` przed renderem; e2e na paczce |
| B10 | Ścieżki Windows (`\`) w identyfikatorach modułów | grupy dopasowują `[\\/]` |
| B11 | Edytor otwierany zanim chunk CodeMirror się załaduje | zastępczy stan ładowania, potem edytor; bez utraty treści i bez podwójnego montowania |
| B12 | Zamknięcie okna, gdy edytor nigdy się nie załadował | `flushEditorDrafts` działa bez CodeMirror (moduł szkiców bez zależności edytora) |
| B13 | Błąd ładowania chunku (uszkodzona instalacja) | terminal: własny komunikat w miejscu terminala, reszta okna działa; leniwe komponenty (edytor, strony, karty): jak 43 istniejące `lazy()` aplikacji, domyślny widok błędu TanStack Router (`router.tsx` nie ma `errorComponent`) |
| B14 | Terminal otwierany przy starcie (przywrócony układ z kartą terminala) | ten sam terminal i PTY; xterm i jego CSS ładują się przed pierwszym pomiarem fontu |
| B15 | `cpp` z `cpp-macro` | jeden plik: `cpp-macro` importuje tylko `cpp`, więc ładują się zawsze razem (C++, Julia, Org, RST, Ruby, Typst); bez grupy, która by je rozdzieliła, z dowodem i osobnym pomiarem |
| B16 | `emacs-lisp` (jedna reguła 752 kB) | bez cięcia modułu: zostaje ponad limitem, z dowodem i osobnym pomiarem, ładuje się tylko dla Emacs Lisp |
| B17 | Drugie wejście (`mobile.html`, kontrakt z `mobile.md`) | grupy i raport liczą każde wejście osobno; konfiguracja przyjmuje `input` bez zmian w grupach |
| B18 | Wtyczki użytkownika: ikony z submodułu i Lucide bez niego, `pdfAssets`, wariant `hover` w `index.css`, CSP | bez zmian; build w obu wariantach ikon |

## Kontrakty (do wykonania przez rodzica)

**K1–K8 włączone** przez rodzica 18:58 UTC (nav16) skryptem `plans/ade-t3-evidence/bundling-contracts.py`, po jego
próbie na Studio (typecheck, testy, build produkcyjny). Skrypt nie zadziała drugi raz: pierwsza kotwica (linia
`sources/demos.css` w `index.css`) już nie istnieje, więc kończy pracę przed jakąkolwiek zmianą. Każda edycja zastępuje
tekst, który występuje dokładnie raz, więc dryf pliku kończy się błędem, a nie zmianą w złym miejscu. Patch do
przeglądu, z tym samym wynikiem co skrypt na drzewie z 18:52 (614 linii):
Studio `/tmp/ade-t3-6517-bundling-S7fUck/final/bundling-contracts.patch`.

| # | Plik | Zmiana | Po co |
|---|---|---|---|
| K1 | `src/index.css` | usuwa `@import "@rokartur/ui/sources/demos.css";`, dopisuje brakujące linie `sources/<id>.css` elementów, które aplikacja importuje (jak `bunx rokartur-ui sources`; o 18:43: `code-viewer`, `menu`, `tabs`) | CSS startu bez klas 412 dem. Bez nowych linii Tailwind pominąłby klasy `tabs` (`cli-sessions.tsx`), `menu` (`sidebar-menu.tsx`, `sidebar-settings.tsx`) i `code-viewer` (`transcript-markdown.tsx`), które dotąd dawał tylko `demos.css` (B6) |
| K2 | `src/router.tsx` | `componentsRoute` jako funkcja; w liście tras `...(__ADE_GALLERY__ ? [componentsRoute()] : [])` | NAV-20: produkcja nie ma trasy `#/components`, jej strony, dem ani ich CSS |
| K3 | `src/workspace.tsx` | `flushEditorDrafts` z `./editor-drafts`; `SettingsPage`, `ProjectsPage`, `ActivityPage`, `ForgePage` przez `lazy()`; `<Suspense fallback={<p role="status">Opening…</p>}>` wokół zawartości kontenera stron (dzieci o 2 spacje dalej) | strony nad panelami (NAV-19) ładują się przy pierwszej wizycie; zamknięcie okna nie ciągnie CodeMirror |
| K4 | `src/file-editor.tsx`, nowy `src/editor-drafts.ts` | `recoveryWrites`, `recoveryWriter`, `flushEditorDrafts` (szkice odzyskiwania) w module bez CodeMirror, tworzonym z kodu wyciętego z `file-editor.tsx`; ten reeksportuje je dla `file-editor.test.ts` | B12 |
| K5 | `src/files-tab.tsx` | `FileEditor` przez `lazy()` (`loadEditor`), pobierany w tle, gdy karta jest widoczna; `Editor` opakowuje go w `Suspense` („Loading…”) | B11, zakres 3 |
| K6 | `src/terminal-view.tsx`, nowy `src/terminal-xterm.ts` | xterm, jego dodatki i `xterm.css` za `import()`, w `terminal-view.tsx` tylko importy typów; `TerminalView` ładuje xterm równolegle z pomiarem fontu i rysuje terminal po obu; przy błędzie `role="alert"` „The terminal could not load: …” | B13, B14 |
| K7 | `src/tab-content.tsx` | `DiffTab`, `FilesTab`, `WorkspaceHtmlDocument` przez `lazy()`, `Suspense` „Opening the diff…”, „Opening files…”, „Opening the document…” | karta różnic, karta plików i dokument HTML ładują się z pierwszą kartą swojego rodzaju |
| K8 | `src/composer.tsx` | `QuestionForm` przez `lazy()`, `Suspense` „Loading the question…” | formularz ładuje się z pierwszym pytaniem agenta |

Kod kontraktów jest ułożony tak, jak układa go oxfmt (`fmtcheck.sh`). Po kontraktach oxfmt przepisuje w każdym pliku
tyle samo linii co przed nimi. Różnice są tylko w niesformatowanym kodzie innych pasów wewnątrz bloków, które K3 i K7
obejmują `Suspense`. Pięć plików było niesformatowanych już przed kontraktami (o 18:43): `composer.tsx` 287 linii,
`index.css` 156, `router.tsx` 25, `tab-content.tsx` 261, `workspace.tsx` 886. Nowe teksty to zwykły tekst JSX, jak
reszta tych plików (`Reading workflows…`). Żaden z nich nie używa jeszcze `t()`, więc `internationalization.test.ts`
ich nie liczy.

**Czekają na decyzję rodzica:**

- **K9: `e2e/app.e2e.ts` i CI (właściciel e2e).** Testy „the component page draws every @rokartur/ui demo in light
  and in dark” i „icons are Iconly's with the submodule and Lucide's without it, beside every brand mark” otwierają
  `/components`. CI (`tauri.yml`) buduje jedną, produkcyjną paczkę (`bun run tauri build` →
  `beforeBuildCommand: bun run build`) i na niej uruchamia `bun run e2e`, więc po NAV-20 oba padną. Propozycja:
  - dodać `const gallery = process.env.ADE_GALLERY === "1";`;
  - w obu testach dodać `test.skip(!gallery, "NAV-20: the gallery is in a build with ADE_GALLERY=1 only")`;
  - dodać nowy test z `test.skip(gallery, …)`: po `show(app, "/components")` jest 0 elementów `[data-demo]` i widać
    „Not Found” (domyślny widok TanStack Router, bo aplikacja nie ma `notFoundComponent`).

  Galeria w e2e: `ADE_GALLERY=1 bun run tauri build`, potem `ADE_GALLERY=1 ADE_APP=… bun run e2e`. Do decyzji:
  osobny przebieg CI z galerią (drugi `tauri build`) albo tylko lokalnie. Zestaw ikon (Iconly/Lucide) e2e sprawdzało
  tylko w galerii: `iconSet` z `virtual:icons` czyta wyłącznie `components-page.tsx`.
- **K10: `vite.config.ts` (plik pasa), drugie wejście z `mobile.md` pkt 1:**
  `input: { main: "index.html", mobile: "mobile.html" }` w `build.rolldownOptions`. Grupy i wtyczka obsługują je
  bez zmian (`w7m`, `w8m`, niżej). Dopiszę na słowo rodzica, razem z integracją pasa mobilnego.

## Wyniki

### To samo drzewo przed i po (18:43, `w7o` wobec `w7`)

| | Przed: konfiguracja sprzed pasa, bez K1–K8 | Po: pas i K1–K8 | Zmiana |
|---|---|---|---|
| JS przed pierwszą klatką | 2 pliki, 3296,2 kB, gzip 1000,5 kB | 10 plików, 1962,3 kB, gzip 612,6 kB | −1333,9 kB (−40,5%), gzip −387,9 kB (−38,8%) |
| CSS przed pierwszą klatką | 2594,6 kB, gzip 319,7 kB | 259,3 kB, gzip 41,3 kB | −90,0%, gzip −87,1% |
| Największy plik startu | `index` 3295,4 kB | `index` 492,0 kB, gzip 162,4 kB | pod limitem |
| Pliki ponad 500 kB | `index` 3295,4, `components-page.css` 2540,5, `cpp` 785,5, `emacs-lisp` 790,0, `file-mermaid.worker` 683,5, `pdf.worker` 1264,3 | `cpp` 785,5, `emacs-lisp` 790,0 (na żądanie), `file-mermaid.worker` 683,5, `pdf.worker` 1264,3 (zasoby na żądanie) | ostrzeżenie Vite tylko dla dwóch gramatyk |
| Chunki z demami | 420 | 0 | NAV-20 |
| Pliki wyjściowe, JS, `dist` | 1375, 28,6 MB, 38 MB | 782, 18,3 MB, 23 MB | |

Przed zmianą `index` niósł przy starcie edytor z CodeMirror, terminal z xterm, strony ustawień, projektów, aktywności
i forge, kartę różnic, kartę plików, dokument HTML i formularz pytania (`w7o-report.json`).

Pliki startu po zmianie (kB): `index` 492,0, `ui-sdk` 275,9, `ui` 249,3, `shiki` 227,8, `react` 219,8,
`tanstack` 193,9, `icons` 177,3, `motion` 123,1, `vite` 2,4, `rolldown-runtime` 0,8. Rozłożenie bibliotek na
pliki nie zmniejsza kosztu startu. Wtyczka zawsze podaje go sumą na stronę, a zmniejsza go przeniesienie kodu na
żądanie (K1–K8, NAV-20). Osobne pliki bibliotek zachowują swoje skróty, gdy zmienia się tylko kod aplikacji, co
przydaje się pamięci podręcznej klienta mobilnego (`immutable`). CSS startu z grupami jest bajt w bajt tym, który
daje build bez grup.

### Drzewo z 18:53: inne pasy przesuwają `index` ponad limit

Między 18:43 a 18:53 inne pasy dodały do pierwszej klatki `desktop-shell.tsx`, `desktop-frontend.tsx`,
`desktop-links.ts`, `desktop-linked-prompt.tsx`, `desktop-copy.ts`, `desktop-ipc.ts`, `desktop-paste.ts`,
`desktop-alt-tap.ts` i `environment-model.ts`, a `desktop-prompt-link.ts` urósł: razem +65,8 kB przed minifikacją.

- **`w8`** (K1–K8, jedno wejście): start 1995,8 kB (gzip 620,3), CSS 268,8 kB, **`index` 533,0 kB, ponad limitem**.
  Build rodzica `nav16-staging` z 18:57 ma `index` 540,0 kB.
- **`w8m`** (z drugim wejściem, K10): okno ładuje 11 skryptów, 1999,1 kB (gzip 622,5). Wśród nich `main` 192,8 kB
  (kod tylko okna) i `index~mobile` 343,6 kB (kod pierwszej klatki, którego telefon używa później). Telefon ładuje 4
  skrypty, 260,8 kB (gzip 83,4). Żaden plik startu nie przekracza limitu, kolejność CSS jest zachowana, wtyczka nie
  zgłasza błędów. Okno ładuje dalej te same ok. 536 kB kodu aplikacji: plik dzieli się na granicy stron, a nie
  dlatego, że kodu ubyło.

Następne cięcia, gdyby pierwsza klatka znów urosła (`cut.mjs`, drzewo z 18:43, kB po minifikacji, szacunek):

- dialogi `window-snapshot` (`annotate-dialog`, `window-snapshot-dialogs`): 16,6. Są zamontowane i zamknięte, więc
  leniwe wymagałyby montowania tylko otwartych, bez animacji zamykania.
- `dictation`: 11,4. Jego przycisk jest widoczny od pierwszej klatki.
- `palette`: 8,2.
- `cli-sessions`: 7,9, plus 13,5 w `ui` i `ui-sdk`.
- `update-pill`: 7,7.
- `thread-details`: 7,4.

Razem ok. 59 kB. Kodu pierwszej klatki, który i tak ładuje się w całości, nie dzielę na pliki pod limit (zakres 1).

### Koszt pierwszego użycia (18:43, `w7`, ponad to, co załadował start)

| Co | Pliki | kB | gzip kB | Uwagi |
|---|---|---|---|---|
| edytor, pierwszy plik do edycji | 6 | 542,5 | 176,1 | `codemirror` 384,1, `codemirror-state` 49,2, `file-editor` 7,8 i moduły wspólne z kartą plików. Gdy karta plików jest już otwarta, zostaje 391,9 kB, które karta pobiera w tle (K5). Język pliku dochodzi osobno |
| terminal, pierwszy | 3 | 497,0 | 127,3 | `xterm` 492,9 (z dodatkami), `xterm.css` 3,9, `terminal-xterm` 0,1 |
| karta plików | 8 | 204,1 | 68,7 | |
| karta różnic | 5 | 187,5 | 60,2 | |
| dokument HTML obszaru roboczego | 5 | 178,0 | 58,7 | |
| forge | 4 | 135,1 | 41,5 | |
| ustawienia | 3 | 118,5 | 32,1 | w tym `settings.css` 21,3 |
| formularz pytania | 4 | 37,5 | 14,3 | |
| aktywność, projekty | 2, 1 | 18,2, 3,3 | 6,8, 1,4 | |

### Warianty buildu (18:43; start według wtyczki `bundling.ts`)

| Build | JS startu | CSS startu | Uwagi |
|---|---|---|---|
| produkcja, Iconly (`w7`) | 10 skryptów, 1956,7 kB, gzip 607,9 | 259,3 kB | bez błędów |
| produkcja, Lucide, bez submodułu (`w7l`) | 10 skryptów, 1911,8 kB, gzip 589,9 | 259,3 kB | `icons` 132,5 kB (Iconly 177,3); bez błędów |
| `ADE_GALLERY=1` (`w7g`) | 10 skryptów, 1979,4 kB, gzip 614,7 | 259,3 kB, ten sam plik co w produkcji | 420 chunków dem, `components-page.css` 2538,9 kB na żądanie. Start większy o 22,7 kB, bo dema używają więcej eksportów wspólnych modułów `@rokartur/ui` (przed minifikacją: `combobox` 0,2→14,7 kB, `radio-cards` 0,1→9,2, `hover-card` 8,5→12,6, `rolling-number` 0→2,7), plus sama trasa |
| dwa wejścia (`w7m`) | okno: 11 skryptów, 1959,5 kB, gzip 609,4; telefon: 4 skrypty, 259,2 kB, gzip 82,8 | okno: 2 arkusze, 259,3 kB; telefon: 0 | kolejność CSS zachowana; żadna strona nie ładuje kodu aplikacji drugiej. Telefon ładuje przy starcie `react` z `react-dom`: `mobile-prefs` i `mobile-runtime` potrzebują `react`, a `boot()` montuje UI zaraz po otwarciu magazynu |

### Gramatyki i inne pliki ponad limitem

- **`cpp-*.js` 785,5 kB (gzip 53,3).** Składa się z dwóch modułów:
  - `@shikijs/langs/dist/cpp.mjs`: 533,9 kB przed minifikacją; JSON 476,1 kB, 169 reguł, największa 17,6 kB;
  - `cpp-macro.mjs`: 303,5 kB.

  `cpp-macro` importuje tylko `cpp`. `cpp` importują statycznie `julia`, `org`, `rst`, `ruby` i `typst`, a dynamicznie
  mapa języków Shiki (`cpp`, `c++`). Wcześniejsza grupa `cpp-macro` dzieliła to na `cpp` 501,4 kB + `cpp-macro`
  284,3 kB, czyli dwa pliki ładowane zawsze razem. Usunąłem ją jako obejście pomiaru; zresztą i tak nie schodziła pod
  limit. Z tego samego powodu `xterm` i `xterm-addons` są jednym plikiem (330,7 + 161,6 kB, każdy importer ładuje oba).
- **`emacs-lisp-*.js` 790,0 kB (gzip 199,3).** Jeden moduł: 792,5 kB, JSON 788,8 kB. Jego reguła `stdlib` ma 752,1 kB i
  jest jednym wyrażeniem regularnym z listą funkcji Emacsa. Podziału nie ma bez przepisania gramatyki, a ta leży w
  `node_modules`, poza pasem.
- **Obie gramatyki ładują się tylko na żądanie.** Wtyczka przerywa build, gdy moduł `@shikijs/langs` albo
  `@shikijs/themes` trafi do pliku startu.
- **Zasoby na żądanie.** `pdf.worker.min-*.mjs` 1264,3 kB to gotowy worker PDF.js jako zasób (`?url`), ładowany przy
  otwarciu PDF. `file-mermaid.worker-*.js` 683,5 kB to worker Mermaid innego pasa, ładowany przy pierwszym diagramie.
  Vite nie wlicza zasobów do ostrzeżenia, ale raport wtyczki je wymienia.

### CSS bez galerii (B6, drzewo z 18:34, `css-diff.mjs`)

Z `demos.css` arkusz ma 21 752 klasy, bez niego (z liniami K1) 2031, czyli ubyło 19 721. Spośród usuniętych 9
występuje jako słowo w źródłach bundla i wszystkie to fałszywe trafienia:

- `flex-grow`, `self-end`, `text-wrap`, `ordinal`: słowa kluczowe CSS w trybach `@codemirror/legacy-modes`;
- `lining-nums`, `no-underline`: tablice `cn`;
- `group/option`: znacznik bez wariantów w `prompt-input.tsx`;
- `section`, `valid`: zwykłe słowa w kodzie; w CSS pochodzą tylko z dowolnych wariantów dem.

Prawdziwe luki z pierwszego porównania (`tabs`, `menu`, później `code-viewer`) zamyka K1. Arkusz startu ma 256,8 kB
wobec 2566,9 kB z galerią.

### Przypadki brzegowe

- **B1.** `w7` ma 0 chunków z demami, bez trasy (K2) i bez CSS galerii. Wtyczka wypisuje „gallery (NAV-20) left out”.
- **B2.** `w7g` ma 420 chunków dem i `components-page.css` na żądanie; e2e galerii po K9.
- **B3.** `ADE_GALLERY=yes`, `true` i `2`: `vite build` kończy się kodem 1 z komunikatem „ADE_GALLERY is 1 to build the
  @rokartur/ui gallery or 0 to leave it out, not "yes"”.
- **B4.** `define` dla `serve` bez zmiennej i z `0` sprawdza test jednostkowy. Serwera deweloperskiego nie
  uruchamiałem, bo port 5173 na Studio jest wspólny.
- **B5.** `rokartur-ui sources` po K1 wypisuje „every imported item has its sources line”; `index.css` bez zmian, bez
  `demos.css`.
- **B7, B8, B10.** Pokrywają je testy `groupOf`, a wtyczka sprawdza gotowy bundle. `xterm.css` zostaje z
  `terminal-xterm`.
- **B9.** Kolejność CSS (`index.css`, `appearance.css`, `sidebar.css`) sprawdza wtyczka przy każdym buildzie. e2e na
  paczce należy do rodzica, bo Playwright jest poza pasem.
- **B11–B14.** Pokrywają je kontrakty K3–K6; zachowanie w aplikacji sprawdza e2e rodzica.
- **B15, B16.** Wyżej, w „Gramatykach”.
- **B17.** `w7m`, `w8m`.
- **B18.** Iconly i Lucide (`w7`, `w7l`). `pdfAssets` bez zmian (`pdf.worker`, `dist/pdf/*`). `index.css` zmienia
  tylko K1, a `index.html` i CSP pozostają bez zmian.

### Kontrole (Studio)

| Drzewo | typecheck | lint | testy | fmt |
|---|---|---|---|---|
| 18:43 z K1–K8 (`w7`) | 1 błąd, `e2e/updates.e2e.ts:537`, ten sam bez K1–K8 | 0 błędów, 4 ostrzeżenia poza pasem | 141 z 142 plików; pada `internationalization.test.ts` (141 komunikatów bez PL), tak samo bez K1–K8 | kod K1–K8 zgodny z oxfmt |
| 18:43 bez K1–K8 (`w7p`) | jak wyżej | | 140 z 142; dodatkowo padają 2 testy `bundling.test.ts`, które pilnują K1 (`demos.css` oraz brakujące linie `code-viewer`, `menu`, `tabs`) | |
| 18:53 z K1–K8 (`w8`) | 2 błędy, `composer-menu.tsx:388` i `composer.tsx:428` (`SessionReplyDialog`), te same bez K1–K8 | 0 błędów | 147 z 150; padają `client-access-views`, `side-chat-pane` (2) i `internationalization` (60 bez PL), te same bez K1–K8 | pliki pasa po oxfmt (18:57) |
| nav15 z K1–K8 (rodzic) | zielony | | 46 testów zielonych, build produkcyjny | |

## Jak testować

Na Studio, w lustrze, nie w drzewie innych pasów, jedna kompilacja naraz:

1. **Testy pasa:** `cd ade/web && bunx vitest run src/bundling.test.ts`. Sprawdzają:
   - grupy i pliki aplikacji według stron;
   - raport i błędy: galeria, gramatyka przy starcie, kod innej strony, kod uruchamiany przedwcześnie, kolejność CSS;
   - `define` galerii, NAV-20 w źródłach i linie `sources` w `index.css`.
2. **Build produkcyjny:** `ADE_BUNDLE_REPORT=/tmp/<lustro>-bundle.json bun run build`. W logu `[ade-bundle-check]`
   powinny być:
   - co każda strona ładuje przed pierwszą klatką: skrypty, kB, gzip, arkusze;
   - każdy plik ponad limit, z „at startup” albo „on demand” i plikami, które go ładują;
   - „gallery (NAV-20) left out”.

   Build kończy się błędem, gdy:
   - galeria albo gramatyka trafi tam, gdzie nie należy;
   - strona ładuje kod innej strony albo uruchamia przy starcie kod importowany później;
   - zmienia się kolejność arkuszy.

   W ostrzeżeniu Vite powinny być tylko `cpp` i `emacs-lisp`. Na drzewie z 18:57 z jednym wejściem dochodzi `index`
   (540,0 kB); z K10 znika.
3. **Galeria:**
   - `ADE_GALLERY=1 bun run build` albo `ADE_GALLERY=1 bun run tauri build`: log mówi „gallery (NAV-20) built in”, a
     `#/components` pokazuje 412 dem w obu motywach;
   - `bun run dev` ma galerię, `ADE_GALLERY=0 bun run dev` jej nie ma;
   - `ADE_GALLERY=yes bun run build` kończy się błędem.
4. **e2e (po K9):** w paczce produkcyjnej `#/components` nie pokazuje dem; w paczce z `ADE_GALLERY=1` przechodzą testy
   galerii i ikon.
5. **W aplikacji (paczka produkcyjna):**
   - zimny start;
   - karta plików, a po chwili plik do edycji: edytor bez „Loading…”;
   - terminal, także przywrócony z układem przy starcie;
   - strony Settings, Projects, Activity i Forge;
   - karta różnic i dokument HTML;
   - pytanie agenta;
   - zamknięcie okna z niezapisanym szkicem w edytorze i odzyskanie go po starcie.
6. **Ikony Lucide:** build w lustrze bez `ade/assets/iconly`.
7. **Linie `sources`:** `bunx rokartur-ui sources` w `ade/web` wypisuje „every imported item has its sources line” i
   nigdy nie dopisuje `demos.css`.
8. **Pomiary porównawcze:** `report-build.mjs`, `pages.mjs` i `cut.mjs` z `/tmp/ade-t3-6517-bundling-S7fUck/`.
