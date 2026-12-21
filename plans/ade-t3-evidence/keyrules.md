# Reguły skrótów: live reload, `when`, konteksty, edytor (CFG-10, CFG-11)

Punkt odniesienia: T3 Code 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (`packages/contracts/src/keybindings.ts`, `packages/shared/src/keybindings.ts`, `packages/shared/src/keybindingMatching.ts`, `apps/server/src/keybindings.ts`, `apps/web/src/keybindings.ts`, `apps/web/src/shortcuts/dispatcher.ts`, `apps/web/src/components/settings/KeybindingsSettings.tsx`, `KeybindingsConfigWarning.tsx`, `KeybindingsUpdateToast.tsx`, `docs/user/keybindings.md`). ADE: rewizja bazowa `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami zastanymi w drzewie, TanStack Hotkeys 1.0.1, pakiety nav15 (`ade-tauri` SHA-256 `2aa0e701f8fd5fa63bc7a3fb2d5d01847ded4b3edc11a8529e93ee30f904a50c`) i nav16 (`ade-tauri` SHA-256 `0617c1838aead9c55de42ab47f4448244398b95a587ddfdaf011de282fe4cafd`, zip `bcb80752a44c0177d9c3d54b7a377fd520454a5d017c9b3d82519ab2cc784b64`), oba bez zmian z tego zadania. Kompilacje i testy wyłącznie na Mac Studio, w kopii `/tmp/ade-t3-6517-keyrules-S7fUck`, z odrębnymi `HOME`, `CFFIXED_USER_HOME` i `TMPDIR`.

## Oczekiwania przed zmianą

| Czynność | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| Zmień `~/.agents/app/keybindings.json` w zewnętrznym edytorze przy otwartym oknie: zapis w miejscu, zamiana przez rename, plik będący dowiązaniem | Nowe klawisze działają bez restartu, najpóźniej po około sekundzie, a stary przestaje. Arkusz `mod+/` i Ustawienia → Skróty pokazują nowe wartości. | Usunięcie pliku przywraca domyślne. Plik chwilowo niepoprawny w trakcie zapisu daje ostrzeżenie i domyślne do czasu poprawki, bez żadnego zapisu z aplikacji. |
| Wklej tablicę reguł T3 `[{key, command, when}]` lub napisz ją ręcznie | Reguły działają w kolejności pliku. `command` przyjmuje id ADE oraz nazwę komendy T3 mającej odpowiednik (`sidebar.toggle`). `key` przyjmuje składnię T3 (`mod+shift+k`) i gpui (`secondary-shift-k`). | Ponad 256 reguł: obowiązuje ostatnie 256 (`MAX_KEYBINDINGS_COUNT`) z ostrzeżeniem. `key` ponad 64 znaki, `when` ponad 256 znaków lub głębiej niż 64 poziomy, nieznana komenda, sekwencja klawiszy: wpis pominięty z ostrzeżeniem i zachowany przy zapisie. |
| Napisz `when` z `!`, `&&`, `\|\|`, nawiasami i 15 kluczami T3: `terminalFocus`, `terminalOpen`, `previewFocus`, `previewOpen`, `rightPanelOpen`, `modelPickerOpen`, `usagePageOpen`, `composerFocus`, `draftThreadRoute`, `turnRunning`, `composerEmpty`, `editableFocus`, `isMac`, `isWeb`, `isDesktop` | Reguła działa tylko wtedy, gdy wyrażenie jest prawdziwe w chwili naciśnięcia. Fokus jest czytany przy każdym naciśnięciu, stan paneli, trasy i tury z workspace. | Nieznany identyfikator jest fałszem (T3). `true` i `false` to literały. Błąd składni pomija regułę z ostrzeżeniem. Konteksty gpui `Terminal`, `Editor` i `!Terminal && !Editor` działają dalej. |
| Przypisz jeden klawisz dwóm regułom | Działa ostatnia pasująca reguła. Reguła użytkownika wygrywa z domyślną, bo stoi po niej. Gdy warunek ostatniej nie zachodzi, działa wcześniejsza. | Własna reguła komendy usuwa wszystkie jej domyślne klawisze (scalanie T3). `null` w obiekcie gpui i `when: "false"` odpinają komendę. |
| Zapisz nieparsowalny plik (`{`, `null`, liczba, napis) | Działają domyślne klawisze. Toast "Invalid keybindings configuration" z przyczyną i przyciskiem "Open keybindings.json" (T3 `KeybindingsConfigWarning`). Zapis z arkusza i Ustawień jest odrzucany z komunikatem, plik pozostaje nietknięty. | Ten sam problem nie pokazuje toastu ponownie, nowy problem pokazuje. Naprawa przywraca reguły bez restartu i bez toastu sukcesu. |
| Użyj pliku gpui `{"ade::Id": "secondary-shift-u", "ade::Other": null}` | Działa bez zmian w obu aplikacjach. Zwykła zmiana klawisza z arkusza lub Ustawień zapisuje napis albo `null`, które czyta gpui ADE. | Wpis nowszego kształtu pod id (`{"key", "when"}` albo tablica takich obiektów) działa w tym ADE, starsze wersje Tauri go pomijają i zachowują. Nieznany kształt pozostaje w pliku z ostrzeżeniem. Dokument z `version` lub `schema_version` daje domyślne i ostrzeżenie, zapis jest odrzucany. |
| Zapisz z UI w chwili, gdy plik zmienia się ręcznie | Zapis porównuje pod blokadą treść pliku z tą, którą widział edytor. Przy różnicy odmawia, odświeża widok i wyjaśnia przyczynę. | Zapis zachowuje obce, nieznane i błędne wpisy oraz ich kolejność. Zamiana jest atomowa. Dowiązanie symboliczne nie zostaje zastąpione zwykłym plikiem. |
| Naciśnij skróty na układach niemieckim QWERTZ, francuskim AZERTY, rosyjskim, z Option na macOS i podczas kompozycji japońskiego IME | Skrót pasuje do klawisza fizycznego według pozycji US (`event.code`), jak w gpui ADE i dotychczasowym ADE: na QWERTZ `mod+z` działa pod klawiszem podpisanym Y. Litery cyrylicy i glify Option pasują według pozycji. Kompozycja IME nie uruchamia skrótu. Zmienione przed implementacją po decyzji orkiestratora (`secondary-\` ma być rejestrowany jako `Backslash`); T3 dopasowuje znak układu, to udokumentowana różnica. | Klawisze bloku numerycznego pasują fizycznie. `mod+shift+]` pasuje także do zdarzenia `}`. Nagrany skrót zapisuje pozycję klawisza. Klawisz bez własnej pozycji US (`~`) pasuje do znaku. |
| Odczytaj etykiety skrótów | Na macOS `⌃⌥⇧⌘K` bez separatorów, na Windows i Linux `Ctrl+Alt+Shift+Meta+K` (T3 `formatShortcutLabel`). Nazwy klawiszy: Space, Esc, Enter, Tab, Up, Down, Left, Right, PageUp, PageDown. | Podpowiedź pokazuje klawisz najnowszej reguły działającej w bieżącym kontekście (T3 `shortcutLabelForCommand`). |
| Otwórz Ustawienia → Skróty | Pole "Search keybindings" (Escape najpierw czyści, potem opuszcza pole), grupy komend, "Add keybinding", "Open keybindings.json". Wiersz ma tytuł z oznaczeniem "Custom", warunek When z komunikatem "Use variables with !, &&, \|\|, and parentheses.", ostrzeżenie o konflikcie z opisem T3 oraz menu Reset to default, Unassign i Remove. Nagrywanie w polu "Press shortcut": Escape anuluje. | Bez wyników: "No keybindings match your search." Komenda bez klawisza pokazuje "Unassigned". Konflikt ostrzega, ale zapis jest możliwy (T3). Arkusz `mod+/` nadal blokuje konflikt, jak w dotychczasowych testach e2e. |
| Naciśnij Ctrl+R w polu Message na Windows lub Linux (CMD-40 `/history`) | Pole, które obsługuje `/history`, nosi znacznik `data-cli-history` (CommandInput, kontrakt orkiestratora). W nim zwykłe Ctrl+R nie uruchamia żadnej komendy okna, także reguły użytkownika na tym klawiszu, i trafia do pola. Poza polem Ctrl+R przeładowuje okno. Na macOS Cmd+R przeładowuje, a Ctrl+R w polu otwiera historię. | Ctrl+Shift+R i inne skróty z modyfikatorami działają w polu jak wszędzie. Pole bez znacznika (sesja bez `/history`) nie zatrzymuje Ctrl+R. W terminalu Ctrl+R należy do powłoki. |
| Naciśnij klawisze przy otwartym menu w portalu (Menu, Select, Combobox) | Strzałki, Enter, Escape, Tab i litery wyszukiwania należą do menu (TanStack `ignoreInputs`, `yieldsEscape`). Kontekst fokusu traktuje menu jak część panelu, z którego je otwarto. `menuOpen` pozwala regule ustąpić (`!menuOpen`) albo działać tylko w menu. | Skróty z modyfikatorem działają dalej, jak w T3, bo menu ich nie obsługuje. Podczas nagrywania skrótu żadna komenda nie działa. |
| Naciśnij Ctrl/Cmd+R, Ctrl/Cmd+Shift+R oraz Ctrl/Cmd+=, -, 0 w polu adresu karty przeglądarki | Przeładowanie i powiększenie dotyczy strony w karcie, nie okna: pięć komend `desktop::Reload`, `ForceReload`, `ZoomIn`, `ZoomOut`, `ZoomReset` ma kontekst `!Browser` (`browserFocus`, fokus w `[data-browser-tab]`), a karta obsługuje te klawisze sama (decyzja orkiestratora po browser.e2e:73 na nav15). | Poza kartą te same klawisze przeładowują i powiększają okno. Inne skróty okna (pasek boczny, narzędzia deweloperskie, wstecz) działają też w karcie. Escape w polu adresu przywraca adres. |

## Wyniki

Wiersze: CFG-10, CFG-11
Data: 2026-12-20
Rewizja: baza `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z nieskomitowanymi zmianami w drzewie roboczym (lista plików niżej). Czerwone e2e na nav16 (`ade-tauri` `0617c1838aead9c55de42ab47f4448244398b95a587ddfdaf011de282fe4cafd`), który tych zmian jeszcze nie zawiera. Zielone e2e na nav17 (`ade-tauri` `2db82e87d87e1874ea2715a77de22a209dc0dc9605ac1d87b74d596c2c3dcc22`, zip `99b46870877b69ab08596991546e0dec9794f68c0e988d3bb256946223b6bcb8`, manifest źródeł `nav17/sources`), zbudowanym z tych plików po integracji przez orkiestratora. W chwili testu nav17 wszystkie pliki z zakresu zadania miały w manifeście nav17 te same SHA-256 co kopia testowa. Panel Ustawienia → Skróty przepisano po nav17 (`keys-settings.tsx` oraz `labelParts` w `keys.ts`). Jego wyniki pochodzą więc z przeglądarki na kopii roboczej (Vite, chrome-headless-shell 1260), a nie z pakietu.
Wynik: zaliczony dla pliku, reguł, kontekstów, ostrzeżenia, zapisu i arkusza (e2e na nav17: 17/17). Zaliczony też dla panelu Ustawienia → Skróty w przeglądarce: `keys-settings.pw.ts` 7/7, a na panelu z nav17 czerwone 6/7. Ten sam panel w aplikacji sprawdzi `keys-settings.e2e.ts` na pierwszym pakiecie, który go zawiera. Do tego czasu panel nie jest zweryfikowany w CEF.

Test:
- `ade/web/src/hotkeys.test.ts` (5): rejestracja TanStack na regułę, wygrywa ostatnia reguła pasująca do naciśnięcia, `when` czytany przy naciśnięciu, `when: false`, powtarzanie, Quit pominięty. Czerwone 5/5 na starym `hotkeys.ts` (`TypeError: object is not iterable`), po zmianie 5/5 zielone.
- `ade/web/src/keys.test.ts` (17): czerwone 1/16 dla `!Browser` (`desktop::Reload in a browser tab: expected true to be false`) i 1/17 dla `data-cli-history`, po zmianie 17/17. Obejmuje też `secondary-\` jako `Backslash`, dopasowanie fizyczne z TanStack i IME.
- `ade/web/src/keys-rules.test.ts` (33): składnia T3 i gpui, `when` z limitami 256 znaków i 64 poziomów, scalanie T3, 256 reguł, dokumenty uszkodzone i nowsze, edycje T3 (upsert z dziedziczeniem, zastępowanie, odpięcie przez `when: false`, usuwanie, reset) oraz edycje obiektu gpui z zachowaniem kolejności i obcych wpisów. Czerwony przebieg 1/33: edycja zapisywała do obiektu gpui `"mod+e"`, którego gpui nie parsuje. Po poprawce 33/33.
- `ade/web/src/keys-settings-model.test.ts` (11): wiersze panelu (Default, Custom, Unassigned), konflikty w obie strony, grupy T3 i grupa Window, wyszukiwanie po tytule, id, warunku, Custom i klawiszu w każdej pisowni, nieznane warunki, akcje Reset, Unassign i Remove, ostrzeżenie raz na problem.
- Rust `ade/tauri/src/keybindings/file.rs` (7) w kopii roboczej (`keyrules-keyfile-check`, `ade-core` przez ścieżkę, `Cargo.lock` z `ade/`, rustc 1.99.1): 7/7. `cargo clippy --all-targets -- -D warnings` bez ostrzeżeń, `rustfmt --check` czysty. Moduł jest nowy, więc stanem czerwonym jest brak komend; potwierdza to e2e nr 4 niżej.
- Statyczne: oxlint 0 ostrzeżeń i 0 błędów na 14 plikach; `oxfmt --check` czysty na 13 plikach (bez `keys.ts`, zgodnie z poleceniem); `tsc --noEmit` bez błędów w `keys*`, `hotkeys*` i `shortcuts*`. Pozostałe błędy dotyczą `browser-ipc.test.ts`, `environment-handoff-model.test.ts` i `panel-tabs.test.ts`, poza zakresem tego zadania.
- E2E `ade/web/e2e/keys-rules.e2e.ts` na nav16, 2026-12-20T19:59:44Z, port 33100, czerwone 4/4: (1) ręczna zmiana pliku nie działa po 10 s; (2) reguła tablicy T3 `sidebar.toggle` z `!composerFocus` nie działa poza polem; (3) brak toastu "Invalid keybindings configuration"; (4) `Command keybinding_file not allowed by ACL`.
- E2E `ade/web/e2e/keys.e2e.ts` na nav16 jako stan bazowy przed integracją: 13/13 zielone. Ten sam zestaw trzeba powtórzyć po integracji: arkusz zapisuje teraz przez `write_keybinding_file`, a na starszej aplikacji przez `set_keybinding`.
- E2E na nav17, 2026-12-20T20:30:41Z–20:31:41Z, port 33100, jeden worker, log `/tmp/ade-t3-6517-keyrules-S7fUck/logs/nav17-keys-e2e.log`: `keys-rules.e2e.ts` 4/4 zielone (na nav16 czerwone 4/4) i `keys.e2e.ts` 13/13 zielone, razem 17/17 w 59,2 s. Arkusz zapisuje już przez `write_keybinding_file` i nadal w formacie gpui (`{"ade::ToggleSidebar": "cmd-shift-u"}`).
- Panel w przeglądarce: `ade/web/e2e/keys-settings.pw.ts` (7), uruchamiany przez `e2e/keys-settings-browser.config.ts`. Strona `e2e/keys-settings-harness.ts` ładuje prawdziwe `index.css` i `settings-page.css`, a IPC zastępuje w stronie. Port 33140, chrome-headless-shell 1260 (`KEYS_E2E_CHROMIUM`). Oczekiwania z porównania z `KeybindingsSettings.tsx` T3 zapisano w teście przed przepisaniem panelu.
  - Czerwone na panelu z nav17, 2026-12-20T20:49:51Z, log `logs/keys-settings-pw-red.log`: 6 z 7 nie przeszło.
    - (1) Klawisz nie ma nasadek `kbd`.
    - (2), (3) Nazwa przycisku klawisza nie zawiera skrótu: jest `Keybinding for Toggle sidebar` zamiast `…: ⌘K`.
    - (4) Wyszukiwarka ma `type="search"` zamiast `text`.
    - (5) Add keybinding nie daje wybieraka komendy z fokusem.
    - (6) Błąd projektu testu: oczekiwał 2 zapisów, był 1. `editKeyFile` czyta plik od nowa przed liczeniem edycji, więc ręczna zmiana sprzed Save nie powoduje kolizji. Poprawiony test oczekuje 1 zapisu. Osobno wstrzyknięta zmiana między odczytem a zapisem sprawdza ponowienie (razem 3 zapisy). Ten test pilnuje zachowania, które istniało przed przepisaniem panelu.
  - Zielone po zmianach: 7/7 (20:52:11Z, `logs/keys-settings-pw-green.log`). Ponownie 7/7 po tym, jak orkiestrator dodał `@rokartur/ui/sources/combobox.css` do `index.css` (20:55:59Z). Ponownie 7/7 z axe także na otwartym wybieraku komendy (20:58:19Z, `logs/keys-settings-pw-axe.log`). Ostatnio 7/7 (21:04:55Z, `logs/keys-settings-pw-current.log`) na całym `ade/web/src` i `e2e` zsynchronizowanym z drzewem roboczym, z `sql.js` z nowego `bun.lock`.
  - Zrzuty w motywie jasnym i ciemnym: `shots/panel-combobox/keybindings-{rows,conflict,picker}-{light,dark}.png`.
- Testy skrótów orkiestratora w `e2e/settings-browser.pw.ts` na nowym panelu: 2/2 (2026-12-20T20:53:20Z, port 33141), także w ich bieżącej wersji po synchronizacji (21:04:21Z). Pierwszy sprawdza stronę przed Voice i wynik wyszukiwania na wierszu. Drugi sprawdza własne klawisze kontrolki i Escape, który kończy nagrywanie.
- Po zmianach panelu vitest 70/70:
  - `keys.test.ts` 18, w tym test orkiestratora dla skrótów wątków;
  - `keys-rules.test.ts` 33;
  - `hotkeys.test.ts` 5;
  - `keys-settings-model.test.ts` 11;
  - `thread-shortcuts.test.ts` 3.
  
  Po synchronizacji z drzewem roboczym (21:02:48Z, `logs/unit-current.log`) 224/224 w 16 plikach: powyższe oraz `internationalization.test.ts` 14 (skanuje `keys-settings*.tsx`; katalog pl ma każdy tekst panelu, żaden katalog nie ma nieużywanych) i wszystkie `settings-*.test.ts*`, w tym `settings-keybindings.test.ts` 6 i `settings-page.test.tsx` 38.

  oxlint: 0 ostrzeżeń i 0 błędów na 19 plikach. `oxfmt --check` czysty na 17 plikach (bez `keys.ts`), po ręcznym sformatowaniu testu skrótów wątków dopisanego przez orkiestratora do `keys.test.ts`. `tsc --noEmit` bez błędów w plikach zadania. 14 błędów dotyczy `mobile-terminal-host.ts`, `mobile-terminal.tsx` i `plugin-status.tsx`, poza zakresem tego zadania.
- `ade/web/e2e/keys-settings.e2e.ts` (2), w aplikacji. Sprawdza:
  - axe sekcji skrótów w obu motywach;
  - konflikt, zapis i wyszukiwanie po klawiszu;
  - nowy klawisz działa od razu po zamknięciu Ustawień;
  - Reset i Unassign;
  - nową regułę z warunkiem przez wybierak komendy i błędy `when`;
  - Remove.
  
  Jeszcze nieuruchomiony, bo nav17 ma stary panel.

Porównanie z T3 (świadome różnice):
- Klawisze pasują fizycznie (pozycja US), a nie do znaku układu. Tak działają gpui ADE i decyzja orkiestratora dla `Backslash`.
- "Open keybindings.json" otwiera plik w aplikacji systemowej (`open::that_detached`), nie w preferowanym edytorze T3.
- Obserwacja pliku to wątek odpytujący co 400 ms: porównuje metadane, a co 10. odczyt także treść. Manifest `ade-tauri` nie ma `notify` i nie był zmieniany.
- Edycję w stylu T3 (upsert, zastępowanie, odpięcie) liczy strona web. Rust zapisuje tylko wtedy, gdy plik pod blokadą `edit_guard` nadal ma odczytaną treść. Przy kolizji edycja jest raz liczona od nowa na świeżym pliku.
- Plik gpui `{id: klawisz|null}` pozostaje formatem domyślnym, a tablica T3 jest obsługiwana obok niego. Gdy obiekt zawiera warunki, panel ostrzega, że gpui ADE wraca wtedy do domyślnych klawiszy.
- Warunek `when` edytuje się jako pole tekstowe z komunikatami T3, nie konstruktorem `WhenExpressionBuilder`. Komendy `desktop::*` tworzą w panelu grupę Window.
- Panel Ustawienia → Skróty odtwarza `KeybindingsSettings.tsx` (3f4e5a2) w tych elementach:
  - Pierwsza sekcja ma wyszukiwarkę, Add keybinding z ikoną plusa i ikonę otwierającą keybindings.json z podpowiedzią. Każda grupa ma własną sekcję.
  - Wiersz Ustawień ma tytuł, oznaczenie Custom i id komendy w podpowiedzi tytułu. Pod tytułem jest warunek When albo, dla komendy bez klawisza, tekst T3.
  - Menu wiersza jest widoczne przy wskazaniu wiersza, przy fokusie w nim, przy otwartym menu i na ekranie dotykowym.
  - Save pojawia się tylko przy zmianie.
  - Klawisz to nasadki `Kbd`. Przycisk klawisza ma nazwę z komendą i skrótem.
  - Podczas nagrywania widać "Press shortcut", a Escape przywraca klawisz wiersza.
  - Wyszukiwarka jest polem tekstowym z Escape bezpiecznym dla IME.
  - Nowa reguła ma wybierak komendy otwarty na wyszukiwaniu. Szuka po tytule, id i nazwie T3, a przy każdej komendzie pokazuje jej klawisze. Na starcie nie ma wybranej komendy, a Save jest nieaktywne, dopóki nie wybrano komendy i klawisza. Anuluje ikona X z podpowiedzią.
- Pozostałe różnice panelu:
  - Konflikt jest linią tekstu pod wierszem (`role="status"`), a nie ikoną ostrzeżenia z podpowiedzią.
  - Combobox z `@rokartur/ui` nie ma `autoHighlight`, więc Enter wybiera komendę dopiero po strzałce. Wybierak ma szerokość `w-64`, w T3 `w-96`.
  - Escape po skończonym nagrywaniu, gdy wiersz ma niezapisaną zmianę, zamyka Ustawienia. Tak przypina test orkiestratora w `settings-browser.pw.ts`. W T3 Escape w polu klawisza najpierw przywraca szkic.

Brzegowe:
- BOM na początku pliku jest pomijany. Plik ponad 1 MiB, nie-UTF-8 lub katalog daje błąd odczytu, domyślne klawisze i ostrzeżenie.
- Dowiązanie jest czytane przez link, ale nie zostaje zastąpione przy zapisie.
- Zmiana o tym samym rozmiarze i czasie modyfikacji zostaje wykryta.
- Ponad 256 reguł: obowiązuje ostatnie 256. `when` ma limity długości i głębokości.
- Nieznany identyfikator jest fałszem. Zapis odrzuca dokument z `version` lub `schema_version`.
- Starsza aplikacja albo telefon bez `keybinding_file`: odczyt przez `keybindings`, a arkusz zapisuje przez `set_keybinding`.
- Kompozycja IME nie uruchamia żadnej komendy.

Pliki zadania, nieskomitowane (część istniała w drzewie przed zadaniem):
- `ade/web/src/`:
  - `keys.ts` (komendy w `COMMANDS` dopisuje także orkiestrator), `keys.test.ts`;
  - `keys-rules.ts`, `keys-rules.test.ts`, `keys-file.ts`;
  - `keys-context.ts` (współedytowany przez data_integrity), `keys-aliases.ts`;
  - `keys-settings.tsx`, `keys-settings-model.ts`, `keys-settings-model.test.ts`, `keys-warning.tsx`;
  - `hotkeys.ts`, `hotkeys.test.ts`, `shortcuts.tsx`.
- `ade/web/e2e/`: `keys.e2e.ts`, `keys-rules.e2e.ts`, `keys-settings.e2e.ts`, `keys-settings.pw.ts`, `keys-settings-browser.config.ts`, `keys-settings-harness.ts`.
- `ade/tauri/src/`: `keybindings.rs`, `keybindings/file.rs`.

Podpięcia orkiestratora poza zakresem zadania:
- `ade/tauri/src/main.rs`, `commands.rs` i `ade/tauri/capabilities/default.json`;
- `ade/web/src/workspace.tsx`, `settings-keybindings.tsx` i `browser-tab.tsx` (`data-browser-tab`);
- `ade/web/src/index.css` (`combobox.css`).
