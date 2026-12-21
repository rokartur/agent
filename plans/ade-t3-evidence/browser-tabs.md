# Karty przeglądarki: kontrakt `BrowserTab`, wyciszenie, tożsamość i skróty

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (na Studio: `/tmp/ade-t3-6517.S7fUck/registry/t3`).
  - Karty panelu: `apps/web/src/components/RightPanelTabs.tsx` (`toggle-mute`, `duplicate`, `tabAudioState`, przycisk głośnika na karcie).
  - Stan karty: `apps/desktop/src/preview/Manager.ts` (`audioMuted`, `audible`, `setAudioMuted`, `prepareWebview`, `registerWebview.restoreAudioMuted`).
  - Skróty: `packages/shared/src/keybindings.ts` (`preview.*` z `when: "previewFocus"`), `apps/web/src/lib/previewFocus.ts`.
  - Menu `⋮`: `apps/web/src/components/preview/PreviewMoreMenu.tsx`. Opis użytkownika: `docs/user/browser.md`.
- **Wiersze tabeli:** WIN-51, WEB-01, WEB-02, WEB-03, WEB-04, WEB-06, WEB-09; potem otwarte WEB niezależne od Connect.
- **Poprzedni wkład:** [browser.md](browser.md) (BRW-*, PICK-01, SHOT-*, LOC-*, PAGE-01, MCP-*). Ten dokument go nie zastępuje; numeruje własne sprawdzenia `BTAB-NN`.
- **Podział pracy:** panel i zarządzanie kartami (pasek kart, menu kontekstowe, duplikaty, zamykanie, układ) pisze wątek główny. Ten wkład daje komponent karty, jej stronę natywną i kontrakt. `main.rs`, `ipc.rs`, `commands.rs`, uprawnienia, `bindings.ts`, `tauri.conf.json`, `keys.ts`, kompozytor, `workspace.tsx` i `tab-content.tsx` zmienia tylko wątek główny.
- **Pliki tego wkładu:** `ade/tauri/src/browser.rs`, `ade/tauri/src/browser/**`, `ade/web/src/browser*.{ts,tsx}`, `ade/web/e2e/browser*.ts`, ten dokument.
- **Weryfikacja:** wyłącznie na Studio, w lustrze `/tmp/ade-t3-6517-browser2-S7fUck`, w sztucznym `HOME` pod `/tmp/ade-t3-6517-browser2-*`, na własnych fiksturach z `127.0.0.1`. Żadnych rzeczywistych profili, cookies, haseł ani sesji. Porty `ADE_E2E_PORT` 33010–33089.

## 1. Kontrakt (wersja 1, zapisany przed zmianą kodu)

### 1.1 `BrowserTab` (`ade/web/src/browser-tab.tsx`)

```ts
export type BrowserTabProps = {
  session?: string;            // bez zmian: sesja, której wiadomość dostaje załączniki i której folder daje serwery
  covered: boolean;            // bez zmian: coś zasłania miejsce karty, widok natywny się chowa
  request?: BrowserRequest;    // bez zmian: { url; remember?; consumed }
  active?: boolean;            // NOWE, domyślnie true
  muted?: boolean;             // NOWE, sterowane gdy podane
  onMutedChange?: (muted: boolean) => void;   // NOWE
  onLocation?: (url: string | null) => void;  // NOWE
  onAudibleChange?: (audible: boolean) => void; // NOWE, propozycja (głośnik na karcie jak w T3)
  onTitle?: (title: string) => void;            // NOWE, propozycja (tytuł strony na karcie jak w T3)
};
```

- **`onLocation(url)`**: adres, pod którym karta jest, w postaci z paska adresu. `request = { url, remember: false, consumed }` otwiera go w całkiem świeżej instancji (`resolveAddress` czyta też `file://…`).
  - Wołane po każdym zatwierdzeniu dokumentu ramki głównej i po zmianie adresu w tym samym dokumencie (`pushState`, kotwica). Ta sama wartość nie idzie dwa razy z rzędu.
  - `null`: przed pierwszym zatwierdzeniem, na stronie startowej i po „Start page”.
  - Plik lokalny: `file:///…`, nigdy adres serwera podglądu (trasa umiera z kartą).
  - Nieudane ładowanie: adres, którego nie udało się wczytać (Chromium zatwierdza dla niego stronę błędu), więc świeża instancja ponawia tę samą stronę.
  - **Adres serwera `Page` (token sesji) nigdy nie wychodzi: `null`.** Panel może zapisać lokalizację w układzie, a token otwiera strony sesji ([browser.md §0](browser.md)). Kartę takiej strony otwiera ponownie „Open in the browser tab” na karcie `Page`.
  - Źródło: nowe pole `BrowserState.location: string | null`, liczone w Ruście (`agent_page`), nie w web.
- **`muted` / `onMutedChange`**: wyciszenie dźwięku strony realnym API CEF, `CefBrowserHost::SetAudioMuted` (`tauri_runtime_cef::cef::ImplBrowserHost::set_audio_muted`), odczyt `IsAudioMuted`.
  - `muted` podane: komponent jest sterowany. Stosuje wartość do widoku natywnego przy otwarciu i przy każdej zmianie propsa.
  - `muted` niepodane: komponent trzyma stan sam, od `false`.
  - `onMutedChange(next)`: użytkownik przełączył wyciszenie w karcie (menu `⋮`) albo widok nie przyjął żądanego stanu; argument to stan, który panel ma trzymać.
  - Świeży widok z `muted = true` jest wyciszany w tym samym wywołaniu, które go tworzy (`browser_open(…, muted)`), zanim strona zdąży zagrać, jak `prepareWebview` w T3.
  - Wyciszenie jest własnością widoku natywnego (`WebContents`): nawigacja, przeładowanie i awaria renderera go nie zdejmują.
  - Bez widoku (strona startowa) stan czeka na otwarcie.
- **`active`** (domyślnie `true`): karta, którą jej panel pokazuje z przodu.
  - Tylko aktywna karta bierze `request`, szuka serwerów i czyta ostatnie strony.
  - Nieaktywna chowa widok natywny tak jak `covered` (`hidden = covered || !active`), ale strona i dźwięk żyją dalej, jak karta w tle.
  - Zmiana `active` niczego nie przeładowuje i nie rusza fokusu.
- **Tożsamość niezależna od sesji:** widok natywny ma etykietę `preview-<okno>-<uuid>`; `uuid` robi instancja komponentu, nowy dla każdego widoku. Zmiana `session` nie zamyka i nie przeładowuje strony: zmienia tylko to, dokąd idą załączniki i skąd są serwery.
- **Kilka `BrowserTab` naraz** (duplikaty, ten sam projekt): każda instancja ma własny widok, stan, kolejkę wywołań i trasy plików lokalnych. Zdarzenia filtruje `tab`. Żaden `id` w DOM się nie powtarza. Odmontowanie instancji zamyka tylko jej widok.
- **Atrybuty korzenia** (`div`, bez własnego landmarku):
  - `data-browser-tab="<uuid widoku>"`: selektor kontekstu klawiszy i testów;
  - `data-browser-location`, `data-browser-muted`, `data-browser-audible`: to, co zgłosił Rust, do odczytu w e2e.
- **`onAudibleChange(audible)`** (propozycja): strona gra dźwięk. CEF nie ma odpowiednika `audio-state-changed` z Electrona poza `CefAudioHandler`, który należy do klienta runtime'u i przejmuje strumień. Źródłem jest więc skrypt izolowanego świata `ade`: elementy `<audio>`/`<video>` dokumentu ramki głównej, które grają, nie są wyciszone i mają głośność > 0. Web Audio i elementy spoza dokumentu nie są widziane; to różnica wobec T3.
- **`onTitle(title)`** (propozycja): tytuł strony albo `""`.

### 1.2 Rust (`ade/tauri/src/browser.rs`), bez nowych komend i uprawnień

| Zmiana | Postać |
|---|---|
| `browser_open` | nowy argument opcjonalny `muted: Option<bool>`; brak = bez zmiany stanu |
| `BrowserAction` | nowy wariant `{ kind: "mute"; muted: boolean }` |
| `BrowserState` | nowe pola `muted: boolean`, `audible: boolean`, `location: string \| null` |

- Komendy, ich nazwy i uprawnienia zostają te same (`browser_open`, `browser_action`), więc `commands.rs` i `capabilities/default.json` się nie zmieniają.
- **Do zrobienia przez wątek główny:** `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked` (nowe pola i wariant w `bindings.ts`). Do tego czasu `browser-ipc.test.ts` zgłosi różnicę przy `typecheck`; to zamierzony strażnik kontraktu.

### 1.3 Skróty: kto bierze `mod+r`, `mod+shift+r`, `mod+=`, `mod++`, `mod+-`, `mod+0`

- T3: wszystkie `preview.*` mają `when: "previewFocus"`; poza podglądem te klawisze należą do menu aplikacji.
- ADE dziś: `desktop::Reload`, `desktop::ForceReload`, `desktop::ZoomIn`, `desktop::ZoomOut`, `desktop::ZoomReset` nie mają kontekstu. TanStack Hotkeys łapie je w fazie capture na dokumencie, czyli przed `onKeyDown` karty.
- **Selektor dla kontekstu `!Browser`:** `[data-browser-tab]` (`Browser: !!focused?.closest("[data-browser-tab]")` w `inContext`). Kontekst `!Browser` potrzebny tym pięciu komendom.
- Gdy fokus ma strona (widok natywny), okno nie widzi klawiszy wcale; stronę obsługuje `KEYS_SCRIPT`. Osobno sprawdzane: akceleratory menu natywnego (`View › Reload [CmdOrCtrl+R]`, `Zoom In/Out`, `Actual Size`) przy fokusie w stronie (BTAB-06).

### 1.4 Inne rozwiązanie (do decyzji wątku głównego)

- **Przeżycie widoku natywnego przy przemontowaniu.** Dziś odmontowanie zamyka widok, a świeża instancja wczytuje `location` od nowa (tak samo robi T3, gdy `<webview>` karty powstaje ponownie). Wariant: `BrowserTab` dostaje `id` z panelu i po odmontowaniu trzyma widok schowany przez krótki czas; ta sama `id` zamontowana ponownie przejmuje go razem z historią i przewinięciem. Nie robię tego w wersji 1: wymaga jawnego zamykania przez panel, a zapomniane zamknięcie zostawia żywą stronę, którą słychać.
- **Jeden migawkowy props zamiast kilku.** `snapshot`/`onSnapshot` z `{ location, muted, zoom, appearance }`, gdyby świeża instancja miała odtwarzać także zoom i motyw strony. Wersja 1 odtwarza `location` i `muted`.

## 2. Przypadki (zapisane przed zmianą)

| ID | Kryterium | Przypadek brzegowy | Test |
|---|---|---|---|
| BTAB-01 | `onLocation` podaje adres z paska po zatwierdzeniu dokumentu i po zmianie adresu w tym samym dokumencie | przed zatwierdzeniem i na stronie startowej `null`; adres `Page` z tokenem `null`; plik jako `file://…`; nieudane ładowanie daje adres, który zawiódł; bez powtórzeń | `browser.rs` (jednostkowy), `browser-tab.test.tsx`, `browser-tabs.e2e.ts` |
| BTAB-02 | `muted` wycisza stronę przez `set_audio_muted`, a `is_audio_muted` wraca w `BrowserState.muted` | świeży widok z `muted = true` jest wyciszony od otwarcia; nawigacja i przeładowanie nie zdejmują wyciszenia; zmiana propsa bez widoku czeka na otwarcie | `browser.rs`, `browser-tab.test.tsx`, `browser-tabs.e2e.ts` |
| BTAB-03 | `onMutedChange` po przełączeniu w menu `⋮` („Mute tab” / „Unmute tab”) | sterowany: sam nie zmienia stanu, czeka na props; niesterowany: zmienia stan i woła; odmowa widoku cofa stan i pokazuje komunikat | `browser-tab.test.tsx` |
| BTAB-04 | `active = false` chowa widok i nie bierze `request` | dwie karty z tym samym `request`: bierze tylko aktywna; karta staje się aktywna i bierze czekający `request`; domyślnie `true` | `browser-tab.test.tsx` |
| BTAB-05 | Dwie karty naraz mają osobne widoki, stan i zdarzenia | zamknięcie jednej nie zamyka drugiej; `id` w DOM unikalne (strona startowa ×2); ten sam adres w obu | `browser-tab.test.tsx`, `browser-views.test.tsx`, `browser-tabs.e2e.ts` |
| BTAB-06 | Z fokusem w karcie klawisze odświeżania i zoomu należą do karty | fokus w polu adresu: okno się nie przeładowuje i nie zmienia zoomu; fokus w stronie: akcelerator menu nie przeładowuje okna | próba na nav15 (stan wyjściowy), `browser-tabs.e2e.ts` |
| BTAB-07 | Zmiana `session` nie zamyka ani nie przeładowuje strony | `session` znika: przyciski wyboru i zrzutu znikają, strona zostaje; załącznik idzie do bieżącej sesji | `browser-tab.test.tsx` |
| BTAB-08 | `onAudibleChange` zgłasza granie i ciszę | pauza, `muted` elementu, głośność 0 i nawigacja dają `false`; wyciszona karta dalej zgłasza `audible` (jak T3: „muted” to stan grającej karty) | `browser/scripts.rs`, `browser-tabs.e2e.ts` |
| BTAB-09 | `onTitle` podaje tytuł strony | nowa strona bez tytułu daje `""`; strona startowa `""` | `browser-tab.test.tsx` |

### Wiersze tabeli: oczekiwany wynik i stan przed zmianą

| Wiersz | Oczekiwany wynik (T3) | Stan przed zmianą |
|---|---|---|
| WIN-51 | „Mute tab” / „Unmute tab” w menu karty i głośnik na grającej karcie wyciszają jej dźwięk; stan przetrwa przełączenie sesji | brak wyciszenia w ogóle: ani API, ani stanu |
| WEB-01 | `mod+shift+j` otwiera przeglądarkę w prawym panelu; bez otwartej karty nie ma webview ani narzutu | jest (browser.md); do potwierdzenia na nav15: brak celu `page` i procesu renderera przed pierwszym adresem |
| WEB-02 | pasek adresu z wybraną wyszukiwarką (DuckDuckGo, Google, Bing, Brave, Kagi, Ecosia, własna z `%s`), `mod+l` | tylko DuckDuckGo; `SEARCH_ENGINES` i `searchTemplate` gotowe, brak ustawienia |
| WEB-03 | wstecz, dalej, odświeżenie, twarde przeładowanie, stop, zoom; strona nieosiągalna z ponowieniem | jest; do potwierdzenia na nav15, razem z BTAB-06 |
| WEB-04 | szukanie (`mod+f`, menu `⋮`), wyciszenie, DevTools, czyszczenie cookies i pamięci, odzyskiwanie po awarii | szukanie, czyszczenie i awaria są; wyciszenia brak; DevTools tylko w kompilacji debug |
| WEB-06 | izolowane profile z domyślnym, presety viewportu, schemat kolorów strony | jeden profil `browser`; schemat kolorów jest; brak presetów i wyboru profilu |
| WEB-09 | wskazanie elementu albo obszaru z opisem jako chip kontekstu; `Esc` czyści nakładkę i nie klika w stronę | wybór elementu jest (notatka `.md`), bez opisu użytkownika i bez obszaru |

## 3. Dowody

Sekcje dowodów dochodzą niżej, każda z liniami `Wiersz:`, `Data:`, `Rewizja:`, `Wynik:` i `Test:` albo `Porównanie:`, jak wymaga `ade/scripts/parity.py`.

### WEB-06 — profil po powieleniu karty

Na Studio 20 grudnia 2026 r. w paczce nav20 (SHA-256 ee36dd423892a038261fd51189898da40cf4b32c089741a779d608e68eadb925) przeszły trzy kolejne powtórzenia testu „profile picker” w panel-tabs.e2e.ts. Log znajduje się w /tmp/ade-t3-6517.S7fUck/studio-nav20-profile-b.log. Zmiana tytułu strony zmienia szerokość karty. Pasek reaguje na nowy rozmiar, a prawy przycisk nie zmienia fokusu przed otwarciem menu. Po wybraniu Duplicate oryginał zachowuje tytuł, a nowa karta otwiera tę samą stronę w izolowanym profilu. Sprzątanie katalogu testu wykonuje wspólna procedura po zamknięciu procesów CEF. Test nie rozstrzyga zgodności wizualnej.
