# Przeniesienie wątku na inny komputer w oknie (HOST-12, HOST-13, HOST-14)

Ten plik dotyczy części okna: dialogu „Continue on another machine”, banera przeniesionego wątku i powodu blokady kompozytora. Logika przeniesienia jest w CLI (`cli/src/move_thread.rs`, `cli/src/move_thread/`, `cli/src/tui/controls/sessions.rs#window_move`), most IPC i montaż w `workspace.tsx` i `tab-content.tsx` należą do orkiestratora. Bez T3 Connect: cele to komputery użytkownika na tailnecie (`agent serve --tailnet`, `agent connect --on`), lista pochodzi z sesji.

## Kontrakt integracji

Wersja 1 z 20 grudnia 2026, wysłana orkiestratorowi przed implementacją, w wersji wdrożonej. Typy są strukturalne (`ade/web/src/environment-handoff-model.ts`), więc `SessionReply`, `ThreadTransfer`, `MoveDestination` i `HandoffOptions` z wygenerowanych bindingów są do nich przypisywalne bez importu w drugą stronę (`environment-handoff-contract.test.ts` sprawdza to na typach, z tymi samymi kluczami). Pola opcjonalne przyjmują też `null`, bo tak przychodzą z Rusta.

```ts
type HandoffOptions = { scratch?: boolean; project?: string; addProject?: boolean };
type HandoffReply = { text?: string | null; choices?: ReadonlyArray<{ label: string; command: string }> | null;
  session?: string | null; cwd?: string | null; host?: string | null; moved?: boolean | null; project?: string | null;
  scratch?: boolean | null; maxMode?: string | null; detached?: boolean | null; branches?: ReadonlyArray<string> | null };
type HandoffDestination = { host: string; session: string; cwd: string; project: string; scratch: boolean;
  maxMode?: string | null; detached?: boolean | null; branches?: ReadonlyArray<string> | null };
type HandoffTransfer = { moved?: HandoffDestination | null; movePending?: string | null; maxMode?: string | null };
/** Jedyne wywołanie widoku: (text, handoff) => sessionHandoff(id, text, handoff). Odrzuca tekstem z {control:{id,error}}. */
type HandoffControl = (text: string, handoff?: HandoffOptions) => Promise<HandoffReply>;
```

Komponenty z `ade/web/src/environment-handoff.tsx`: `ThreadHandoffDialog({source, scratch, transfer?, capable, owner, control, machines?, open?, manage?, close})`, `ThreadHandoffBanner({transfer?, capable, owner, control, machines?, open?})` i `handoffSendBlock(transfer)` (powód blokady wysyłki albo `null`). `capable` znaczy, że serwer sesji przyjął od tego okna `thread_handoff` i `session_controls`, `owner`, że to okno steruje sesją. Montuje je `ade/web/src/handoff-window.tsx` orkiestratora, w rozmowie i na stronie środowisk. Starszy `HandoffDialog` i `moveCommand` usunięte po przełączeniu obu miejsc (R-01).

Widok wysyła wyłącznie: `/move` (lista celów, choices `/move <nazwa>`), `/move <host>` z `handoff` (`{}`, `{scratch:true}`, `{project}`, `{addProject:true[, project]}`), `/move confirm <bilet>` i `/move cancel <bilet>` tylko jako komendy z choices odpowiedzi serwera, `/move normal`. Każde z tych poleceń idzie z obiektem `handoff`, co najmniej `{}`: obecność pola kieruje je w CLI do `window_move` (`controls.rs#control_action`), więc serwer bez `thread_handoff` odpowie „Update the window to move this thread safely.” zamiast wybrać starszą ścieżkę „Transfer a copy”. Nie woła `invoke`, nie czyta ani nie pisze plików, nie uruchamia poleceń hosta. Ścieżka projektu to tekst ze ścieżką na komputerze docelowym.

## Oczekiwane wyniki

Zapisane 20 grudnia 2026, 19:15 UTC, przed zmianą kodu. Stan przed zmianą: `HandoffDialog` sam woła `environment_handoff` i `environments_refresh` (Tauri), wysyła `/move <host>` przez `sessionAction` bez pola `handoff` (ścieżka starszych klientów: „Transfer a copy”), pokazuje tylko `text` odpowiedzi, a choices potwierdzenia, brak projektu, oczekujące potwierdzenie, kopię tylko do odczytu i sufit trybu pomija. Baneru i powodu blokady kompozytora nie ma.

| ID | Sytuacja | Oczekiwany wynik | Przypadek brzegowy |
|---|---|---|---|
| E-01 | Dialog, `capable` i `owner`, wątek Git bez stanu przeniesienia | Jedno wywołanie `control("/move", {})`. W trakcie „Asking your computers…”. Potem grupa radiowa „Machine to continue on” z celami z choices `/move <nazwa>` w kolejności serwera, pierwszy wybrany, przycisk „Move to <etykieta>”. Etykiety i ikony z `machines` po nazwie, inaczej nazwa. | Choice o innej komendzie (`/env`, `/move confirm x`, nazwa ze spacją) nie staje się celem. |
| E-02 | Pusta lista | Tekst serwera i wskazówka o Tailscale oraz `agent service install`. „Add one in Settings” zamyka dialog i woła `manage`. „Move thread” nieaktywny. | Bez `manage` brak odnośnika, tekst zostaje. |
| E-03 | „Move to X” | Wątek Git: `control("/move X", {})`. Wątek No project: `control("/move X", {scratch:true})`. Odpowiedź z parą `/move confirm <bilet>` i `/move cancel <bilet>` daje krok zgody z pytaniem serwera i przyciskami z jego etykietami („Move thread” albo „Add project and move”, „Cancel”). | Odpowiedź bez tej pary albo z obcą komendą: błąd, żadnego dalszego wywołania. |
| E-04 | Zgoda | „Move thread” wysyła dokładnie komendę potwierdzenia z odpowiedzi, z `handoff` `{}`. W trakcie „Moving to X…”, Escape i kliknięcie tła nie zamykają. | Dwa szybkie kliknięcia dają jedno wywołanie. |
| E-05 | Rezygnacja | „Cancel” w kroku zgody wysyła komendę `/move cancel <bilet>` z odpowiedzi i zamyka dialog. Escape w kroku zgody robi to samo, raz. | Zamknięcie w kroku wyboru nie wysyła nic poza listą. |
| E-06 | Sukces `{moved:true,…}` | Tekst serwera, host i katalog docelowy, dla `scratch` folder No project, dla `detached` zdanie o worktree bez gałęzi na commicie wątku, dla `branches` lista gałęzi `t3code/moved/…`, dla `maxMode` sufit trybu. „Open on X” woła `open` z polami odpowiedzi, „Done” zamyka. | Bez `open` zamiast przycisku polecenie `agent --on X --resume <sesja>`. |
| E-07 | Błąd zaczynający się od „Project missing on X.” | Tekst błędu, pole „Project folder on X”. „Add project and move” wysyła `/move X` z `{addProject:true}` i `project`, gdy wpisano. „Use this checkout” wysyła `{project}` i jest aktywny tylko ze ścieżką. Oba prowadzą do nowego kroku zgody. | Ścieżka względna, z `..`, ze znakiem sterującym albo z `://`: komunikat CLI „Select an absolute project path without credentials or parent components.” bez wywołania. |
| E-08 | Błąd „Transfer pending on X.” po zgodzie | Stan oczekującego potwierdzenia: tekst serwera, „Check transfer” wysyła `/move X` z `{}`, bez opcji projektu i bez nowego kroku zgody. Wynik jak E-06, tekst bez `moved` albo ten sam błąd. | Ponowne sprawdzenie nie wysyła wątku drugi raz (gwarancja CLI, widok nie dokłada opcji). |
| E-09 | Inny błąd | Tekst serwera, „Nothing changed. The thread stays here.”, „Try again” wraca do listy i ponawia `/move`, „Close” zamyka. Odpowiedź po zgodzie bez `moved` i bez choices (np. „The transfer did not complete…”) pokazuje ten tekst z „Try again”. | Błąd nie jest Stringiem (obiekt Error): pokazany jego `message`. |
| E-10 | Uprawnienia okna | `capable:false`: prośba o aktualizację Agenta na komputerze sesji, zero wywołań. `owner:false`: kto może przenieść, zero wywołań. | Oba naraz: pierwszeństwo ma `owner`. |
| E-11 | Dialog przy stanie przeniesienia | `moved`: „This thread continues on X” i „Open on X”, zero wywołań. `movePending:"X"`: od razu stan E-08. `movePending:"unavailable"`: stan nieczytelny bez akcji. `maxMode`: „Make this a normal thread on its host before moving it again.” i ścieżka B-05, bez listy. | |
| B-01 | Baner bez `transfer` | Nic się nie renderuje. | Pusty obiekt `{}` też nic. |
| B-02 | Baner `moved` | „This thread continues on X”, „This copy is read-only.”, „Open on X” przy `open`. | Bez `open` polecenie `agent --on X --resume <sesja>`. |
| B-03 | Baner `movePending:"X"` | „Transfer to X not confirmed”, wyjaśnienie, że nic nie zostanie wysłane ponownie, „Check transfer” wysyła `/move X`. Błąd w banerze z rolą alert. | `owner:false` albo `capable:false`: bez przycisku. |
| B-04 | Baner `movePending:"unavailable"` | „This thread's transfer state is unreadable” i „Check the original session before continuing.”, bez akcji. | |
| B-05 | Baner `maxMode` | „This thread was moved here with limited access”, tryb w opisie. „Make it a normal thread” wysyła `/move normal`, pokazuje pytanie serwera i jego przyciski, zgoda wysyła komendę potwierdzenia, „Cancel” komendę anulowania. Odmowa serwera zostaje w banerze bez zmiany stanu. | Brak automatycznego potwierdzenia i brak przycisku bez `owner` lub `capable`. |
| S-01 | `handoffSendBlock` | `moved`: „Continues on X”. `movePending:"X"`: „Moving to X”. `"unavailable"`: „Transfer state unreadable”. Sam `maxMode` albo brak: `null`. | |
| X-01 | E2E po integracji: prawdziwe `agent serve` w zaufanym repozytorium, `tailscale` testu na PATH, `environments: ["handoff-peer"]` | Paleta → „Continue on another machine…” → „handoff-peer” → „Move to handoff-peer” → pytanie CLI widoczne → „Cancel”: dialog zamknięty, plik `<sesja>.move` nie powstał, kompozytor działa. | Prawdziwy tailnet Studio nie jest pytany (dziennik wywołań `tailscale` testu). |
| X-02 | Jak X-01 z potwierdzeniem | Błąd CLI o nieosiągalnym hoście, „Nothing changed. The thread stays here.”, brak `<sesja>.move`. | |
| X-03 | Paragon `moved` przed `agent serve --resume` | Baner „This thread continues on handoff-peer”, wysyłka zablokowana z powodem „Continues on handoff-peer”. | |
| X-04 | Paragon `pending` | Baner „Transfer to handoff-peer not confirmed”, „Check transfer” daje tekst CLI o oczekującym potwierdzeniu, paragon bez zmian. | |
| X-05 | Paragon `maxMode:"ask"` w zaufanym projekcie | „Make it a normal thread” → pytanie CLI → zgoda → baner znika, w paragonie nie ma `maxMode`. | |
| E-05a | Uzupełnienie 20 grudnia 2026, 19:36 UTC, po pierwszym czerwonym przebiegu i przed zmianą modelu: zamknięcie, gdy pytanie jest przygotowywane | Dialog zamyka się od razu. Pytanie serwera, które przyjdzie później, zostaje anulowane jego komendą `/move cancel <bilet>`, potem nic więcej nie idzie. | |
| E-08a | Uzupełnienie jak wyżej: „Transfer pending on Y.” w odpowiedzi na ruch do X | Stan oczekiwania dotyczy Y, „Check transfer” wysyła `/move Y` z `{}`. | Nazwa z tekstu musi być nazwą komputera, inaczej zwykły błąd. |
| E-09a | Uzupełnienie jak wyżej: „Try again” po sprawdzeniu oczekującego przeniesienia | Po odmowie sprawdzenia powrót do stanu oczekiwania bez wywołania. Po „The transfer did not complete…” nowa lista `/move`. | |
| B-05a | Uzupełnienie jak wyżej: ścieżka B-05 w dialogu | „Try again” po odmowie wraca do stanu ograniczonego bez wywołania. Po sukcesie wysyła `/move` i pokazuje listę. | |
| R-01 | Uzupełnienie 20 grudnia 2026, 19:57 UTC, przed zmianą: oba miejsca montują `HandoffWindow` z `src/handoff-window.tsx` | W `environment-handoff.tsx` nie ma już `HandoffDialog` ani `moveCommand`, a w `src`, `e2e` i `bench` nic się do nich nie odwołuje. Typy: tylko dwa błędy bazowe (`project-settings*`). Testy jednostkowe i oxlint bez zmian wyniku. | `environmentHandoff`, `environmentsRefresh`, `HandoffTarget`, `HandoffView` z `environment-ipc.ts` zostają u właściciela tego pliku. |
| V-01 | Porównanie wizualne | Zrzuty stanów dialogu i banera przy 720 × 620, 1100 × 780 i 1440 × 900 px w obu motywach, skala 2, PNG w pikselach CSS. Wzorzec T3 6517: ten sam dialog w stanie bez innych maszyn. Szerokość panelu 512 px (`max-w-lg`), tytuł, opis, stopka z „Cancel” i przyciskiem ruchu. | Różnice wynikające z protokołu Agenta (krok zgody CLI) i bez Connect opisane osobno. |

## Wyniki

Wszystkie przebiegi na Studio w izolowanej kopii `/tmp/ade-t3-6517-handoff-ui-S7fUck` (prywatne `HOME`, `CFFIXED_USER_HOME`, `TMPDIR`, `XDG_*`), dzienniki w jej katalogu `logs/`. Lustro orkiestratora i jego aplikacje były tylko czytane i uruchamiane.

### Przed zmianą

`baseline-*.log`: `tsc --noEmit` daje 2 błędy, oba spoza zakresu (`src/project-settings-model.test.ts` i `src/project-settings.test.tsx` nie widzą `../../tauri/src/project_settings/contract.json`). `environment-model.test.ts` 14/14, oxlint i oxfmt czyste.

### Czerwono

- `red-vitest.log`: model jeszcze nie istnieje, 16 z 16 testów widoku nie przechodzi (import), testy modelu nie ładują się.
- `red2-vitest.log`, po zapisaniu E-05a, E-08a, E-09a i B-05a, przed zmianą modelu: 47 przechodzi, 4 nie przechodzą, dokładnie te cztery.

### Zielono

- `green2-vitest.log`: 4 pliki, 67/67 (model 35, widok 16, typy kontraktu 2, `environment-model` 14). `green2-oxlint.log` 0 ostrzeżeń i 0 błędów na 6 plikach, oxfmt bez zmian, `green2-typecheck.log` tylko 2 błędy bazowe.
- R-01, `r01-*.log`, po usunięciu `HandoffDialog` i `moveCommand`: 67/67, oxlint 0/0 na 8 plikach (z e2e i stroną zrzutów), oxfmt czyste, `tsc` tylko 2 błędy bazowe, `grep` nie znajduje odwołań w `src`, `e2e`, `bench`.

### E2E

`ade/web/e2e/environment-handoff.e2e.ts`, każdy test osobnym wywołaniem Playwrighta z `ADE_E2E_PORT=33170` (aplikacja na 33172), bo indeks procesu roboczego rośnie po błędzie i wyprowadziłby porty poza przydział 33170–33229. Aplikacja: `/tmp/ade-t3-6517.S7fUck/nav15/dist/tauri/Agent.app/Contents/MacOS/ade-tauri`, CLI: `/tmp/ade-t3-6517.S7fUck/nav16/agent-16` (SHA-256 `351bedf4438cff35e5a89a996fd8283c4628f60b7a217b54d88d1d723d557047`, sprawdzony). Peer `127.0.0.1` na zamkniętym `tailnet_port`, testowy `tailscale` w `<home>/bin` z dziennikiem wywołań, bez DNS i bez prawdziwego tailnetu.

- `red-e2e-x01.log` (X-01, X-02): środowisko, sesja, paleta i tytuł dialogu działają, test pada na grupie radiowej (0 elementów), bo nav15 ma jeszcze stary dialog. Zgodne z oczekiwaniem przed integracją.
- `red-e2e-X-03.log`, `red-e2e-X-04.log`, `red-e2e-X-05.log`: paragony `moved`, `pending` i `maxMode:"ask"` wczytane przez `agent serve --resume`, testy padają na braku regionu „Thread transfer”. Sprzątanie czyste, bez pozostawionych serwerów.
- Zielony przebieg wymaga paczki GUI nav17 z `handoff-window.tsx`.

Przebieg na nav17, 20 grudnia 2026 około 20:28–20:31 UTC, te same polecenia z `ADE_SERVE_SHOTS`. Aplikacja `/tmp/ade-t3-6517.S7fUck/nav17/dist/tauri/Agent.app/Contents/MacOS/ade-tauri` (SHA-256 `2db82e87d87e1874ea2715a77de22a209dc0dc9605ac1d87b74d596c2c3dcc22`, źródła `nav17/sources` z tymi samymi skrótami `environment-handoff.tsx`, `environment-handoff-model.ts`, `handoff-window.tsx`, `attach.rs`, `event/transfer.rs` co lokalne drzewo). CLI `/tmp/ade-t3-6517.S7fUck/agent-cli/src/cli/target/debug/agent` (SHA-256 `a00bda08e0a58c9755302ea95432955798413a23801380a4af4a133f23066ce2`), fikstura gniazda z jego `local_socket.rs`.

- `nav17-e2e-x01.log`: X-01, X-02 zielone (14,6 s).
- `nav17-e2e-X-03.log`: X-03 zielony (13,1 s).
- `nav17-e2e-X-04.log`: X-04 zielony (18,8 s).
- `nav17-e2e-X-05.log`: X-05 czerwony. Po zgodzie na pytanie `/move normal` baner zostaje (`toHaveCount(0)` dostaje 1).
- Diagnoza X-05, jednorazowe kopie testu tylko na Studio, potem usunięte (`nav17-diag-x05.log`, `nav17-diag2-x05.log`, `nav17-diag3-x05.log`). Paragon CLI ma `{}` już po 1 s. Dodatkowy obserwator z `session_controls` i `thread_handoff` dostaje po zgodzie żywą linię `{"replay":false,"session":…}` bez `maxMode`. Mimo to baner przez 15 s pokazuje krok „This is now a normal thread. Its current permission mode is unchanged.”, a rekord sesji w indeksie nav17 wciąż ma `"thread_transfer":{"maxMode":"ask"}`. Baner renderuje się tylko przy niepustym `transfer`, więc okno nie dostało wyczyszczonego stanu. Błąd leży po stronie ADE w nav17: zastosowanie `TransferChanged` z żywej linii (`tauri/src/ipc.rs#update_meta`) albo odświeżenie `["sessions"]`. Nie jest to błąd komponentu ani CLI. `tauri/src/ipc.rs`, `workspace.tsx`, `tab-content.tsx` i `ipc.ts` z nav17 różnią się od obecnego drzewa i od lustra, więc X-05 trzeba powtórzyć na następnej paczce.
- Zrzuty z prawdziwego okna, 16 PNG 1100 × 780 w obu motywach, w `e2e-nav17/shots`: pick, question, failed, banner-moved, banner-pending, banner-still-pending, banner-limited, banner-normal-question. Obejrzane: pick jasny, question ciemny, banner-moved jasny. Dialog nad rozmytym oknem, baner na górze rozmowy, kompozytor zastąpiony przez „Continues on handoff-peer”.
- Po każdym przebiegu brak procesów z izolowanej kopii, porty 33170–33229 wolne.

Przebieg na nav18, 20 grudnia 2026 około 21:01–21:12 UTC, te same polecenia, zrzuty w `e2e-nav18/shots`. Aplikacja `/tmp/ade-t3-6517.S7fUck/nav18/dist/tauri/Agent.app/Contents/MacOS/ade-tauri` (SHA-256 `54586803c85c739fb834550fd10baa4107775b58000c207155ef10bb8a5bd882`). W `nav18/sources` pliki okna (`environment-handoff*.ts(x)`, `handoff-window.tsx`, `workspace.tsx`, `tab-content.tsx`, `ipc.ts`) mają te same skróty co lokalne drzewo, a `core/src/agents/attach.rs` i `tauri/src/ipc.rs` inne. CLI przebudowane (SHA-256 `e9821dcaafc0d7d6028549f510ec2280d402d04f8676757896f50cd3362ab1d9`), fikstura gniazda z jego `local_socket.rs`.

- `nav18-e2e-X-03.log`: X-03 zielony (20,1 s).
- `nav18-e2e-X-04.log`: X-04 zielony (12,8 s).
- `nav18-e2e-X-05.log`: X-05 zielony (10,6 s). Baner znika po zgodzie, paragon `{}`, więc błąd z nav17 jest poprawiony.
- X-01, X-02 (`nav18-e2e-X-01.log`, `nav18-e2e-X-01-run2.log`, `nav18-e2e-X-01-run3.log`, `sample-nav18-x01-*.log`): treść testu zielona w 5 z 5 przebiegów. W dwóch pierwszych (38 s) aplikacja przy zamykaniu wypisała „Teardown watchdog expired; recording dump and terminating.”, a fikstura zgłosiła „shutdown failed (teardown watchdog)”. Trzy kolejne zamknęły się czysto (11–23 s). Dla porównania nav17 z tym samym testem zamknął się czysto 3 z 3 razy (`sample-nav17-x01-*.log`), a niezwiązany test `serve-commands.e2e.ts` „/rename-title updates…” na nav18 2 z 2 razy (`nav18-control-rename-run*.log`). Zrzutu watchdoga nie ma w izolowanych katalogach: zostaje w usuwanym domu testu albo poza izolacją. Wygląda to na zależność od obciążenia Studio przy zamykaniu, nie na błąd przepływu przeniesienia, ale warto to obserwować w pełnym zestawie.
- Po każdym przebiegu brak procesów z izolowanej kopii.

### Porównanie wizualne (V-01)

`ade/web/e2e/environment-handoff.shots.ts` uruchamia Vite z konfiguracją pakietu na `127.0.0.1:33190` i stronę `environment-handoff.shots-page.tsx`, która montuje prawdziwe `ThreadHandoffDialog` i `ThreadHandoffBanner` w `StrictMode` z `installAppearance()` i `index.css`. Sesja jest skryptem z dosłownymi tekstami CLI (`window_move`, `handoff.rs`, `tailnet.rs`). Zrzuty i geometria przez `ade/scripts/reference-6517/lib.cjs`, w formacie wzorca T3 6517: PNG w pikselach CSS przy skali 2 i JSON z drzewem dostępności. Chromium headless shell 160.0.8195 z istniejącej pamięci Playwrighta (`HANDOFF_CHROMIUM`, build 1260 zamiast oczekiwanego 1259, nic nie pobierano). Ikony Iconly z klonu zasobów lustra, zrzuty zostają na Studio.

- Przebieg `v01g`, log `logs/v01g.log`: kod 0, 19 stanów (listing, pick, empty, confirm, moving, moved, missing, failed, pending, continues, limited, owner, update i sześć stanów banera, w tym po „Check transfer” i pytanie `/move normal`) × 720 × 620, 1100 × 780, 1440 × 900 × jasny i ciemny = 114 PNG, 4,1 MB. `ade-console.json` pusty: zero błędów i ostrzeżeń konsoli, zero `pageerror`.
- `v01g/manifest.json` (SHA-256 każdego PNG) ma sumę `a152836ed11d72f22d4dc3a5c58549c700e42c105978f504b0fab624fff62478`, `v01g/dialog-measures.json` `3f1f703de57fa2bd4e329103697f262e2ca1eddee5cb096194e7b52544265edf`.
- Pomiary: panel dialogu ma 512 px szerokości przy każdym rozmiarze, wyśrodkowany (x 104, 294, 464), promień 18,72 px. Tytuł 16 px, grubość 500, interlinia 24 px. Przyciski stopki 28 px wysokości, tekst 14 px. Wysokość panelu od 219 px (stany jednego zdania) do 339 px (moved z katalogiem, `detached` i `branches`).
- Obejrzane: empty 1100 jasny, pick 720 ciemny, moved 1100 jasny, missing 720 jasny, baner po sprawdzeniu 1100 jasny, pytanie o zwykły wątek w banerze 1100 ciemny. Teksty się mieszczą, przy 720 px nic nie jest obcięte, kolory błędu i stanu nieaktywnego czytelne w obu motywach.

Wzorzec T3: zestaw zrzutów 6517 (`reference-data/shots`, 124 pliki) nie ma żadnego dialogu modalnego. Żywego zrzutu dialogu T3 w izolowanym domu nie udało się zrobić: T3 pokazuje „Thread actions” tylko dla wątku zapisanego na serwerze (`ChatHeader.tsx`, `isServerThread`), a to wymaga wysłanej wiadomości, a syntetyczny dostawca ze `setup.sh` (atrapa `agy`, fikcyjny klucz) zostaje w świeżym domu w stanie „Antigravity: Limited … Connect with Gemini API key to load models” i atrapa nie jest uruchamiana (przebiegi `v01d`–`v01f`, zrzut `t3-failure.png` w ich `t3shots`). Domu wzorcowego z działającym dostawcą nie uruchamiałem, bo jego projekty i dziennik atrapy leżą w danych wzorca orkiestratora. Porównanie z T3 jest więc z jego źródeł (`apps/web/src/components/chat/ThreadHandoffDialog.tsx`, `components/ui/dialog.tsx`, `dialog-styles.ts`, `button.tsx`):

| Element | T3 6517 | Agent | Ocena |
|---|---|---|---|
| Szerokość panelu | `max-w-lg`, 512 px | `w-[min(100%-2rem,32rem)]`, zmierzone 512 px | zgodne |
| Przyciski stopki | `size="sm"`: `h-8 sm:h-7`, czyli 28 px od 640 px | `size="sm"`, zmierzone 28 px | zgodne |
| Opis w nagłówku | „The thread moves with its conversation and its code, including commits you have not pushed and uncommitted changes. This copy becomes read-only.” | to samo zdanie dla wątku Git, osobne dla No project | zgodne |
| Lista maszyn | `RadioGroup` z etykietą „Machine to continue on”, wiersz `flex items-start gap-2.5 text-sm`, ikona `size-3.5` | ta sama etykieta, układ i rozmiar ikony, natywne radio w `role="radiogroup"`, pod listą limity przenoszenia | zgodne, limity dodane |
| Pusta lista | „This machine has no linked machines.” i podkreślony odnośnik „Link one in Settings” | tekst CLI „No other computer is available. Configure one with /env first.”, podkreślony „Add one in Settings” i zdanie o Tailscale i `agent service install` | inna treść: brak T3 Connect |
| Tytuł | `text-xl font-semibold leading-snug`, 20 px, 600 | `DialogHeader` z `@rokartur/ui`, 16 px, 500 | różnica biblioteki, jak w innych dialogach Agenta |
| Odstępy | nagłówek `p-6`, panel `p-6 pt-1` | nagłówek i treść po 16 px, linia między nimi | różnica biblioteki |
| Stopka | osobny pas `border-t bg-muted/72 py-4 px-6`, „Cancel” `outline` | przyciski na końcu treści bez pasa, „Cancel” `secondary` | różnica biblioteki |
| Krok zgody | brak: „Move to X” od razu przenosi | pytanie CLI z jego dwoma choices (bilet), potem „Moving to X…” | wymóg protokołu Agenta |
| Wybór projektu | `project.picker` w tym samym dialogu | po „Project missing on X.” pole ścieżki, „Use this checkout” i „Add project and move” | różnica protokołu |
| Błąd ruchu | toast „Could not move the thread to X” i baner | tekst CLI w dialogu z rolą `alert`, „Nothing changed. The thread stays here.”, „Try again” | świadoma różnica |
| Baner | `ComposerBannerStack` nad kompozytorem, ikona `MonitorUp`, akcje `ghost xs` | sekcja „Thread transfer” na górze rozmowy (montaż w `tab-content.tsx`), ikona stanu, akcje `sm`, kompozytor zastąpiony powodem blokady | podobna rola, inne miejsce i komponent |

## Ograniczenia i sprawy otwarte

- Strona zrzutów to build deweloperski Vite poza powłoką aplikacji: za dialogiem nie ma paska bocznego ani rozmowy, baner stoi na górze pustej strony. Miejsce w prawdziwym oknie pokazują zrzuty E2E z nav17 (wyżej).
- X-05 na nav17: okno nie czyściło stanu przeniesienia po zwykłym wątku, choć CLI go wysyłało. Poprawione w nav18 (wyżej).
- nav18: przy zamykaniu aplikacji po X-01/X-02 watchdog CEF zadziałał w 2 z 5 przebiegów (wyżej), treść testu zawsze zielona.
- CLI: sesja tylko do odczytu (`moved` albo `pending`) odrzuca każdą komendę, także `/quit` wysłane jako prompt (`tui/events.rs#start`), więc fikstura E2E zatrzymuje taki serwer sygnałem i usuwa jego gniazdo.
- CLI: znacznik `movePending:"unavailable"` zderza się z komputerem o nazwie `unavailable`.
- CLI: tekst pustej listy wskazuje `/env`, a tekst oczekującego przeniesienia `/move <host>`, czyli polecenia TUI. Okno pokazuje je dosłownie obok własnych przycisków. Przy obecnym polu `handoff` CLI mogłoby wysyłać tekst dla okna.
- Brak protokołu CLI dla przeniesienia zaproponowanego przez agenta (T3 `HandoffRequestCard`), więc tej karty nie ma.
- `handoff-window.tsx`: dialog „Checking this session…” ma domyślną szerokość `DialogPopup` (440 px) i stały nagłówek, a po sprawdzeniu pojawia się dialog 512 px z opisem, więc szerokość skacze. Ta sama klasa szerokości usunęłaby skok.
- `environment-ipc.ts`: `environmentHandoff`, `environmentsRefresh`, `HandoffTarget`, `HandoffView` i komenda Tauri `environment_handoff` mogą być teraz nieużywane. Decyzja należy do właściciela.
- Aplikacja nav15 w E2E zapisuje stan okna w `/var/folders/…/com.rokartur.agent.savedState` (dziennik `ApplePersistenceIgnoreState`), czyli poza izolowanym `TMPDIR`. macOS wypisuje też `sandbox_extension_issue_file… Operation not permitted` przy starcie T3 i Agenta z `/tmp`.

## Dowody

Wiersze: HOST-12, HOST-13, HOST-14
Data: 2026-12-20
Rewizja: `5361bbe1` z niezatwierdzonymi zmianami w `ade/web/src/environment-handoff.tsx`, `ade/web/src/environment-handoff-model.ts`, testach `ade/web/src/environment-handoff*.test.ts(x)`, `ade/web/e2e/environment-handoff.e2e.ts`, `ade/web/e2e/environment-handoff.shots.ts`, `ade/web/e2e/environment-handoff.shots-page.tsx`. E2E czerwone przed integracją: aplikacja nav15 i CLI `nav16/agent-16`. Po integracji: nav17 (`ade-tauri` SHA-256 `2db82e87…c22`, CLI `a00bda08…6ce2`) i nav18 (`ade-tauri` SHA-256 `54586803…d882`, CLI `e9821dca…b1d9`).
Wynik: część okna gotowa. Testy modelu, widoku i typów kontraktu zielone (67/67, oxlint 0/0, oxfmt czyste, `tsc` bez nowych błędów). Porównanie wizualne na prawdziwych komponentach (114 zrzutów) i zrzuty z prawdziwego okna (nav17 i nav18, po 16), różnice wobec T3 opisane wyżej. E2E na nav18: X-01–X-05 zielone w treści testów, X-05 po poprawce ADE z nav18. Przy zamykaniu aplikacji po X-01/X-02 watchdog CEF zadziałał w 2 z 5 przebiegów.
Test: `node_modules/.bin/vitest run src/environment-handoff-model.test.ts src/environment-handoff.test.tsx src/environment-handoff-contract.test.ts src/environment-model.test.ts`, `tsc --noEmit`, `oxlint` i `oxfmt --check` na plikach z rewizji, Playwright z `ade/web/playwright.config.ts` po jednym teście z `e2e/environment-handoff.e2e.ts` (`-g`), z `ADE_APP`, `ADE_AGENT_CLI` i `ADE_E2E_PORT=33170`.
Porównanie: `HANDOFF_RUN=/tmp/ade-…/v01g HANDOFF_PORT=33190 HANDOFF_CHROMIUM=… node e2e/environment-handoff.shots.ts`, wzorzec T3 6517 z jego źródeł, bo zestaw zrzutów nie ma dialogu modalnego, a żywy zrzut w izolowanym domu jest niemożliwy (wyżej).
