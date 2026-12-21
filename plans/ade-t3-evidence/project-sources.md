# Add project z palety (źródła projektu) — kontrakt, oczekiwania, brzegi, dowody

Obszar: paleta „Add project” T3 Code — widok **Sources** z opcjami New project, Local folder, Git URL, GitHub
repository; tworzenie i inicjacja repozytorium, dopasowanie i przeglądanie folderów, natywny chooser, klonowanie w tle
(postęp, anulowanie, ponowienie, trwałość po restarcie), konflikty i błędy, klawiatura. Rejestr:
[t3-actions.md](t3-actions.md) T3-109.

Wzorzec: T3 Code `0.1.18-nightly.20261220.6517` (`3f4e5a218213c8885d9fe10f2c4478829385e5fc`), uruchomiony izolowanie
przez główny wątek; zrzut `ref-add.png` 1100×780 CSS (skala 2). Źródła: `apps/web/src/components/{CommandPalette,
CommandPaletteAddProject,ProjectCloneToastCoordinator}.tsx`, `chat/useProjectCloneBanner.tsx`,
`CommandPalette.logic.ts`, `packages/client-runtime/src/{state/filesystem,state/projects,operations/projects}.ts`,
`packages/shared/src/{path,cloneUrl,searchRanking}.ts`, `apps/server/src/{workspace/WorkspaceEntries,
workspace/WorkspacePaths,project/ManagedProjectFolders,project/ProjectCloneTracker,project/gitCloneProgress,
sourceControl/SourceControlRepositoryService}.ts`, `packages/source-control-github/src/server/*`,
`apps/desktop/.../ElectronDialog.ts`. Stary chooser ADE: `git show 8a40dfb0:ade/tauri/src/folder_dialog.rs`.

## 1. Kontrakt integracji (dla głównego wątku)

### 1.1 Komponent

`ade/web/src/add-project.tsx`:

```ts
export type AddedInfo = { source: "new" | "folder" | "clone"; cloning: boolean };
export type AddProjectProps = {
  close: () => void;                                   // zamyka całą paletę (klik poza dialogiem, po dodaniu)
  back: () => void;                                    // Esc / Backspace na pustym polu / ← w widoku Sources
  added: (path: string, info?: AddedInfo) => Promise<void>; // projekt JEST już zarejestrowany w ade-core::projects
  cwd?: string | null;                                 // opcjonalnie: folder aktywnego projektu (ścieżki ./ ../)
  openSourceControlSettings?: () => void;              // opcjonalnie: cel przycisku „Setup Required”
};
export function AddProject(props: AddProjectProps): JSX.Element;
```

* Komponent sam renderuje `Dialog` (otwarty, dopóki jest zamontowany). `back()` wraca do palety głównej (jak
  `popView()` w T3), `close()` zamyka wszystko. Esc i Backspace w podwidoku (folder, nowy projekt, repozytorium,
  cel klonu) wracają do Sources z poprzednim zapytaniem; dopiero na Sources wołają `back()`.
* `added(path, info)` jest wołane **po** rejestracji (Rust robi `ade_core::projects::add`, nazwa projektu dla „New
  project” przez `projects::save(.., None, name)`). Paleta zamyka się po rozwiązaniu `added`. Błąd z `added`:
  Local folder → toast „Failed to add project”, paleta zostaje; New project i klon → toast „Failed to open project”
  i paleta się zamyka (projekt istnieje), jak w T3.
* `info.cloning === true` → folder jest jeszcze klonowany w tle (paleta zamyka się po starcie klonu, projekt istnieje
  od razu). **Nie uruchamiaj agenta, dopóki klon trwa albo się nie udał** — patrz 1.4.
* Ścieżka już zarejestrowana → `added(path)` bez nowego rekordu (T3: „open it instead”).

Wpięte w `workspace.tsx` (główny wątek): `<AddProject close back cwd added={openProject}/>` i
`<AddProjectToaster openProject activeProject/>`; `tab-content.tsx` używa `useProjectClone`, `cloneBannerFor`,
`cloneSendBlockReason`, `CLONES_KEY` oraz `cancelClone`, `retryClone`, `errorText` z `project-sources-ipc.ts`.

### 1.2 Wpisy rejestracji (Rust)

`ade/tauri/src/main.rs` — moduły `mod folder_dialog; mod project_sources;`. Komendy (13):

```
project_sources::project_sources_info,
project_sources::project_browse,
project_sources::project_add_folder,
project_sources::project_create_new,
project_sources::project_clone_start,
project_sources::project_clones,
project_sources::project_clone_cancel,
project_sources::project_clone_retry,
project_sources::project_clone_discard,
project_sources::project_clone_block_reason,
project_sources::project_github_status,
project_sources::project_github_lookup,
folder_dialog::project_pick_folder,
```

`ade/tauri/capabilities/default.json` — po jednym `allow-<komenda-z-myślnikami>` na komendę, m.in.
`allow-project-clone-block-reason` (13. komenda, dodana po pierwszej wersji kontraktu).

Typy w `bindings.ts` (główny wątek): `SourcesInfo`, `AddedFolder`, `NewProject`, `BrowseListing` (`Listing` z
`#[serde(rename = "BrowseListing")]`), `BrowseEntry`, `CloneSnapshot` / `CloneStage` / `ClonePhase` (przez
`#[serde(rename = …)]` na `Snapshot`, `Stage`, `Phase`), `GithubStatus`, `GithubRepository`. Web czyta je stamtąd
(`*_Serialize` dla typów tylko do odczytu); `project-sources-model.ts` i `project-sources-ipc.ts` je re-eksportują.

Sygnatury, które zmieniły się w trakcie pracy:

* `project_sources::clone_block_reason(root: &Path, path: &str) -> Option<&'static str>` — `root` to
  `store.root` (`~/.agents/app`, ten sam katalog, w którym leży `index.log`); wewnątrz pomocnik
  `store_root(app)` czyta `app.state::<Mutex<Store>>().lock().root`.
* `project_clones`, `project_clone_cancel`, `project_clone_retry`, `project_clone_discard`,
  `project_clone_block_reason` biorą `AppHandle` (do `store.root`) i są `async` (`spawn_blocking`).
  `project_clones` i `project_clone_block_reason` zwracają `Result`, `project_clone_discard` zwraca błąd odmowy.

Komendy używają wyłącznie `State<Mutex<Store>>` i `AppHandle`; żadnego nowego `.manage()`, pluginu, zależności ani
funkcji Cargo. Chooser używa `tauri_runtime_cef::cef` (`run_file_dialog`, `OPEN_FOLDER`) przez
`WebviewWindow::with_webview` — bez cech `unstable`.

**Zmienna testowa chooser-a.** `ADE_FAKE_PICKED_FOLDER` jest czytana tylko wtedy, gdy proces dostał argument
`--remote-debugging-port=<u16>` (tryb harnessu E2E z `ade/web/e2e/app.ts`). W zwykłym starcie binarka jej nie widzi
i zawsze otwiera natywny dialog. Wartość pusta = „anulowano”. Test `only_the_cdp_harness_takes_a_fake_answer`.

### 1.3 Web — wpisy rejestracji

`ade/web/src/index.css` importuje `@rokartur/ui/sources/toast-stack.css` i `@rokartur/ui/sources/tooltip.css`
(zrobione przez główny wątek). Style palety są w `add-project.css` (importowany przez komponent, bez warstw, więc
wygrywa z Tailwindem).

`AddProjectToaster` raz, w korzeniu wewnątrz `QueryClientProvider`: komunikaty palety (błędy, „Created …”) i toasty
klonów (Cancel / Retry / Open project). Bez niego komunikaty czekają w kolejce (max 20) do jego zamontowania.

Wejście E2E: strona bez sesji, przycisk „Add project” w `NoProjects` (`getByTestId("chat")`), dalej kolejne otwarcia
z palety poleceń (⌘K → „Add project”).

### 1.4 Klon w toku a sesja (T3: `ProjectCloneTracker.blockDispatch`, `useProjectCloneBanner`)

* Web: `useProjectClone(path)` i `cloneSendBlockReason(snapshot)` — kompozytor blokuje wysyłkę z powodem „Cloning
  repository” (trwa) albo „Repository not cloned” (błąd, anulowano, przerwany restartem); baner
  `cloneBannerFor(snapshot)` (tytuł, opis, akcja Cancel clone / Retry clone).
* Rust: przed startem agenta w projekcie `project_sources::clone_block_reason(&store.root, &cwd)` →
  `Some("The repository is still being cloned.")` / `Some("The repository was not cloned. Retry the clone first.")`,
  `None` gdy klon skończony albo go nie było. Komenda `project_clone_block_reason(path)` daje to samo webowi.

### 1.5 Klawiatura całej aplikacji

AddProject owija się w `HotkeysProvider scope="add-project" exclusive` (TanStack Hotkeys): globalne skróty są
zawieszone, dopóki paleta jest otwarta; ⌘Enter / Ctrl Enter to `useHotkey("Mod+Enter")` na polu. Dialog jest
modalny, toasty są `persistentElements` dialogu, więc ich przyciski działają przy otwartej palecie.

## 2. Zasady

1. **Zaufanie bez zmian.** Dodanie, utworzenie i sklonowanie projektu nie dopisuje go do `trusted_projects`, nie
   zatwierdza skryptów `agent.json`/`t3.json` ani worktree; sklonowane repo jest zwykłym projektem do czasu zgody.
2. **Bez utraty danych.** Usuwany jest tylko folder, który ta sama operacja właśnie utworzyła (nowy projekt po błędzie
   `git init`, porzucony klon, którego folder zrobił `claim`). Cancel, Retry i Discard **opróżniają** folder klonu
   (folder i jego inode zostają, projekt na niego wskazuje) wyłącznie, gdy wszystko w nim jest z klonu:
   * tożsamość folderu (`dev`, `ino`) = ta zapisana przy `claim` → inaczej „The folder at this path is not the one the
     clone made, so nothing in it was removed.”;
   * jest `.git`, a jego `remote.origin.url` (o ile git go zapisał) to URL klonu lub jego wariant SSH/HTTPS → inaczej
     „The folder holds another repository, so nothing in it was removed.”;
   * każdy inny plik jest w pobranym commicie (`git ls-tree -r HEAD`), katalogi tylko jako przodkowie takich plików,
     zagnieżdżony gitlink pusty → inaczej „Destination path contains files that are not from the clone.”.
   Odmowa zostawia klon śledzony (projekt dalej zablokowany), nic nie jest usuwane.
3. **Trwałość przerwanego klonu.** `claim` zapisuje klon w `~/.agents/app/project-clones.json` (zapis prywatny przez
   plik tymczasowy i rename) **zanim** git wystartuje; nieudany zapis cofa `claim`. Rekord: ścieżka, URL po redakcji
   (bez loginu, hasła, tokenów w zapytaniu), `owner/repo`, czas startu, czy folder był utworzony, tożsamość folderu.
   Po restarcie pierwsze zapytanie (lista, blokada, start, cancel, retry, discard) wczytuje plik: klon niedokończony →
   „Failed”, „Agent quit before the clone finished.”, projekt zablokowany, Retry/Discard działają. Rekord znika, gdy
   klon się skończył, gdy w folderze jest gotowy checkout (`.git/index`) albo gdy folder podmieniono.
4. **Git bez interakcji.** `git clone --progress -- <url> <nazwa>` w folderze nadrzędnym, `GIT_TERMINAL_PROMPT=0`,
   `GIT_PROGRESS_DELAY=0`, `LANGUAGE=C`; URL zaczynający się od `-` odrzucony; domyślne `protocol.allow` gita
   (bez `ext::`) nienaruszone; dane uwierzytelniające z URL i zapytania wycinane z każdego tekstu dla UI i z ledgera.
5. **Każdy błąd mówi, co się stało, co zostało zachowane i jak kontynuować** (prompt §8); treści jak w T3.
6. Testy tylko lokalne: repozytoria git-fikstury, `file://`, fałszywy `gh` i opakowanie `git` na `PATH`, HOME
   `/tmp/ade-t3-6517-add-project-*`, `GIT_ALLOW_PROTOCOL=file` w E2E (git aplikacji fizycznie nie wyjdzie do sieci).
   Żadnej sieci, kont ani usług użytkownika; żadnej fałszywej operacji w zwykłym starcie binarki.

## 3. Oczekiwane zachowanie i brzegi (spisane przed zmianą)

Stan: `unit` = test jednostkowy (`add-project.test.tsx`, `project-sources-model.test.ts`); `rust` = testy modułów
`project_sources::*` i `folder_dialog`; `e2e` = scenariusz w `ade/web/e2e/add-project.e2e.ts`. Wszystko napisane,
**nic nie uruchomione lokalnie** (polecenie z 20.12: buildy, testy i lint tylko na Mac Studio) — patrz §5.

### A. Widok Sources (zrzut `ref-add.png`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| AP-01 | Klik „Add project” na stronie bez sesji → dialog 36rem, max 26.25rem, góra `max(min(25vh, 90vh−26.25rem), 10vh)`; pole „Search...” z ← po lewej; grupa „Sources”: New project / Local folder / Git URL / GitHub repository z opisami w linii (wiersz 32 px); stopka „↑↓ Navigate · Enter Select · Backspace Back · Esc Back”. Fokus w polu, **nic nie jest podświetlone**. | brak logowania `gh` → GitHub wyłączony (cały wiersz opacity .64, 48 px, opis pod tytułem) z „Setup Required” (tooltip po lewej = wskazówka `gh`); podczas ładowania statusu bez przycisku | unit, e2e |
| AP-02 | Pisanie filtruje opcje po tytule i słowach (np. „clone”, „git init”); brak wyników → „No matching commands, projects, or threads.” | wszystkie słowa muszą pasować; wielkość liter i akcenty bez znaczenia | unit model, e2e |
| AP-03 | ↓ bez podświetlenia → pierwszy wiersz; ↑/↓ przesuwa (zawija) i pomija wyłączony; Enter wykonuje podświetlony albo pierwszy pasujący; ruch myszy podświetla. | pisanie czyści podświetlenie | unit model, e2e |
| AP-04 | Esc / Backspace na pustym polu / ← → `back()`. Klik poza dialogiem → `close()`. | przytrzymany (powtarzany) Esc i Backspace ignorowane; Enter kończący kompozycję IME ignorowany | e2e |
| AP-05 | „Setup Required” → `openSourceControlSettings()` (gdy podany), tooltip: wskazówka `gh` (instalacja / `gh auth login` / za stary `gh` / błąd konta). | bez propa przycisk tylko pokazuje tooltip | unit |

### B. Local folder

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| AP-10 | Enter na „Local folder” → pole = `~/` (folder ładowany przed przejściem, spinner w wierszu), placeholder „Enter path (e.g. ~/projects/my-app)”; grupa „Directories”: `..` (gdy folder ma rodzica w zapisie pola, także przy wpisanym liściu) i podfoldery. Przycisk w polu „Add (Enter)”. Stopka: Navigate · Backspace Back · Esc Back · „Open in Finder” (Files / Explorer). | „Loading folders...” (role=status) do pierwszej odpowiedzi; brak folderu → „Create & Add” | unit, e2e |
| AP-11 | Pisanie `~/pro` filtruje wpisy `~/` po liściu (dokładny < prefiks < granica ` -_.` < zawiera < rozmyte; NFC = NFD). | ukryte (`.x`) tylko gdy liść zaczyna się od `.`; symlink do folderu = folder | unit model, rust `browse` |
| AP-12 | Tab: jedno dopasowanie → wejście (`~/code/alpha/`); kilka → wspólny prefiks; Tab na `..` → wyżej; Tab na podświetlonym → wejście. | Tab w trakcie ładowania zostaje w polu | unit model, e2e |
| AP-13 | Enter na podświetlonym folderze → wejście; ⌘Enter (Ctrl Enter) → dodaj ścieżkę z pola (przycisk „Add (⌘ Enter)”, stopka „Enter Select”). | Enter bez podświetlenia = dodaj | unit, e2e |
| AP-14 | Enter → `project_add_folder`: ścieżka kończąca się `/` → bieżący folder; inaczej dokładny wpis albo tekst pola. Nieistniejący folder → „Create & Add”, `mkdir -p`, rejestracja, `added`. | plik → „Workspace root is not a directory: …”; brak uprawnień → „Failed to create workspace root: …”; `C:\…` poza Windows → „Windows-style paths are only supported on Windows.”; `./x` bez `cwd` → pusty stan „Relative paths require an active project.” i wyłączony przycisk (toast „Failed to add project”) | rust `paths`, e2e |
| AP-15 | Projekt już zarejestrowany → `added(path)` bez nowego rekordu. | porównanie po ścieżce bez końcowych `/`, bez kanonizacji (`/tmp` zostaje `/tmp`) | rust |
| AP-16 | „Open in Finder” → natywny wybór folderu (CEF `run_file_dialog`, `OPEN_FOLDER`) startujący w folderze z pola; wybór → jak AP-14 bez tworzenia; anulowanie → nic, paleta zostaje; w kroku klonu → klon do `<wybrany>/<repo>`. | nazwa kończąca się białym znakiem → „This folder's name ends in whitespace, which project paths cannot keep. Rename the folder, then choose it again.” | rust, e2e (odpowiedź harnessu `ADE_FAKE_PICKED_FOLDER`) |

### C. New project

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| AP-20 | Enter na „New project” → placeholder „Project name”, podsumowanie: tytuł = nazwa albo „New project”, opis „Creates <root>/<slug>” albo „Goes in <root>” (ścieżki bezwzględne); przycisk „Create”; jedyny wiersz „Add existing project — Open a folder or clone a repository” (→ Sources). | Enter przy podświetlonym wierszu wykonuje wiersz; ⌘Enter tworzy | unit, e2e |
| AP-21 | Enter → `project_create_new(name, slug)`: `<root>/<slug>` (slug: bez akcentów, małe litery, `[^a-z0-9]+`→`-`, ≤64, pusty → `project`, nazwy zarezerwowane Windows + `-project`); zajęty → `-2` … `-100`; `git init --initial-branch=<init.defaultBranch\|main>`; `README.md` i `assets/icon.svg`; `git add --force`; commit „Initial commit”. Toast „Created <name>” (ścieżka), rejestracja z nazwą, `added`. | brak tożsamości git → projekt powstaje, toast „Created <name> without a first commit”: „Git has no name or email on this machine. Set user.name and user.email, then commit. The project is in <path>.”; brak gita → „Git isn't installed on this machine. Install Git to create a project.” i folder usunięty; 100 zajętych → „Every folder name for "<slug>" is taken.”; podwójny Enter → jedno utworzenie; przycisk „Creating” w trakcie | rust `create`, unit, e2e (obie tożsamości) |

### D. Git URL i GitHub repository (klon w tle)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| AP-30 | „Git URL” → placeholder „Enter Git clone URL”, pusty stan „Enter a Git clone URL and press Enter to continue.”, przycisk „Continue”. Enter → URL znormalizowany (`owner/repo` → `https://github.com/owner/repo.git`; strona GitHub → repo), krok celu. | pusty → przycisk wyłączony | unit model, e2e |
| AP-31 | „GitHub repository” → „Enter GitHub repository (owner/repo)”, „Lookup” („Working” w trakcie). Enter → `gh repo view <repo> --json nameWithOwner,url,sshUrl` → krok celu. | `owner/` → „Repository name incomplete”: „Enter the full owner/repository name.”; błąd `gh` → „Repository lookup failed” + pierwsza linia stderr bez sekretów; zmiana tekstu w trakcie unieważnia odpowiedź | rust `github`, e2e |
| AP-32 | Krok celu: nagłówek „Repository” (tytuł, URL), pole `~/<repo>`, grupa „Select where to clone” (nazwa klonu przypięta przy przechodzeniu), „Clone” / „Create & Clone”, pusty stan „Choose a destination path and press Enter to clone.” | folder o nazwie repo nie robi `repo/repo` | unit model, e2e |
| AP-33 | Enter → `project_clone_start`: walidacja od razu; rejestracja; zapis w ledgerze; klon w tle; paleta się zamyka, `added(path, {cloning:true})`. Baner nad kompozytorem „Cloning <name>” (etap · % · szczegół) z „Cancel clone”; toast „Cloning <name>” tylko dla projektu poza widokiem. Koniec → „Cloned <name>” (8 s, „Open project”) poza widokiem. | cel niepusty → „Clone failed”: „Destination path already exists and is not empty.” (paleta zostaje); plik → „…is not a directory.”; ten sam cel w toku → „A clone into this destination is already in progress.” | rust `clone`, e2e |
| AP-34 | Błąd → „Failed to clone <name>” z ogonem stderr (4 linie, bez danych logowania) i „Retry” (toast zawsze, baner w projekcie); Cancel → „Cancelled cloning <name>” z „Retry”. Retry opróżnia folder według zasady 2 i startuje od nowa. | 20 s ciszy gita → „Stalled”; SSH odrzucone → HTTPS (GitHub HTTPS bez auth → SSH), oba błędy w treści; Cancel po końcu gita zostawia checkout | rust `clone`, e2e (błąd + Retry, Cancel + Retry na wstrzymanym gicie) |
| AP-35 | Wyjście z aplikacji w trakcie klonu → po starcie toast „Failed to clone <name>”: „Agent quit before the clone finished.”, `project_clone_block_reason` ≠ null, Retry kończy klon i czyści ledger. | ledger bez danych logowania; gotowy checkout albo podmieniony folder → rekord porzucony; brak folderu → nadal blokada | rust `a_clone_cut_short_by_a_restart_stays_blocked`, `a_restart_drops_clones_that_finished_or_lost_their_folder`, e2e |
| AP-36 | Cancel / Retry / Discard nie usuwają obcych plików (zasada 2). | plik dopisany do folderu klonu, inne `origin`, podmieniony folder, zagnieżdżony `.git` w źródle | rust `discarding_leaves_files_the_clone_did_not_write`, `only_files_of_the_fetched_commit_are_the_clone_s` |

### E. Wspólne

| ID | Czynność → oczekiwany wynik | Test |
|---|---|---|
| AP-40 | Każde polecenie Rust przyjmuje `~`, `~/x`, ścieżki bezwzględne; względne tylko z `cwd`. Zwracana ścieżka bezwzględna bez końcowego `/`. | rust `paths` |
| AP-41 | Odpowiedzi nieaktualne (szybkie pisanie, zmiana kroku) nie nadpisują nowszych (klucz zapytania = folder; pokolenia nawigacji i lookupu). | unit model, e2e |
| AP-42 | Długie listy przewijane wirtualnie (`@tanstack/react-virtual`); podświetlony wiersz zawsze widoczny. | e2e (500 folderów: < 60 wierszy w DOM, ↑ do ostatniego, ↓ zawija) |
| AP-43 | Fałszywy wybór folderu tylko w trybie harnessu (`--remote-debugging-port=<u16>`). | rust `only_the_cdp_harness_takes_a_fake_answer` |

## 4. Interpretacje i różnice wobec T3 (świadome)

* **„Ostatnie”**: T3 6517 nie ma listy „recent” w Add project. Odpowiednik: ponowne dodanie zarejestrowanego folderu
  otwiera istniejący projekt; chooser startuje w folderze z pola; Local folder startuje w `~/` jak T3 bez
  `addProjectBaseDirectory` (ADE nie ma tego ustawienia).
* **Katalog nowych projektów**: `~/.agents/app/projects` (obok `scratch`), jak T3 `<T3 home>/projects`.
* **README**: „Created in [Agent](https://github.com/rokartur/agent).” zamiast linku T3 Code.
* **Ikony** z zestawu ADE (Iconly / Lucide): `git-branch` zamiast FolderGit2, `globe` dla Git URL, `arrow-up` zamiast
  CornerLeftUp dla `..`. Dodanie ikon do `icons.ts` jest poza zakresem plików tego zadania.
* **Brak „Remove project” i „Discard”** w toastach i banerze: `ade-core` nie ma usuwania projektu. Jest Retry;
  `project_clone_discard` istnieje dla integracji.
* **Brak „Options → publish”** przy New project (wymaga konta i sieci), T3 Connect, środowisk zdalnych, WSL, `ghq`,
  innych dostawców niż GitHub; brak postępu bajtów LFS i fallbacku Azure DevOps.
* **Dodatki ADE**: ledger i blokada po restarcie (zasada 3), ochrona obcych plików (zasada 2), komenda
  `project_clone_block_reason`. Po restarcie Retry używa URL po redakcji — klon z loginem w URL potrzebuje wtedy
  pomocnika poświadczeń gita.
* Toasty: `toast-stack` z @rokartur/ui (jedna akcja na toast, przycisk zamknięcia), nie toaster T3.
* Bez maski zanikania przewijanej listy; po powrocie do Sources podświetlenie zawsze wyczyszczone.
* „Setup Required” ukryty, dopóki status `gh` się ładuje (T3 pokazuje wiersz wyłączony bez przycisku tak samo
  krótko, ale bez osobnego stanu).
* Font: paleta używa stosu T3 (`-apple-system, system-ui, "Inter Variable", …`) tylko w swoim obrębie.

## 5. Dowody i polecenia (do uruchomienia na Mac Studio)

Lokalnie nie uruchomiono żadnego buildu, testu, lintu ani formatowania (polecenie z 20.12). Główny wątek zgłosił
„Rust 80/80” po wygenerowaniu `bindings.ts`; nie wiadomo, czy obejmowało to ostatnie zmiany `clone.rs` (ledger,
ochrona plików, nowe testy). Pliki tej pracy:

* Rust: `ade/tauri/src/project_sources.rs`, `ade/tauri/src/project_sources/{run,paths,browse,create,github,clone}.rs`,
  `ade/tauri/src/folder_dialog.rs`.
* Web: `ade/web/src/{add-project.tsx,add-project.css,add-project-toasts.tsx,add-project.test.tsx,
  project-sources-model.ts,project-sources-model.test.ts,project-sources-ipc.ts}`.
* E2E: `ade/web/e2e/add-project.e2e.ts` (10 scenariuszy, własne HOME `/tmp/ade-t3-6517-add-project-*` sprzątane
  w `afterAll`).

Polecenia:

```sh
# Rust (z ade/): format, lint jak w CI, testy modułów
cargo fmt --check || cargo fmt
cargo clippy -p ade-tauri --all-targets --locked -- -D warnings
cargo test -p ade-tauri project_sources
cargo test -p ade-tauri folder_dialog

# Web (z ade/web/)
bun run lint
bun run fmt || bunx oxfmt src/add-project.tsx src/add-project-toasts.tsx src/add-project.test.tsx \
  src/project-sources-model.ts src/project-sources-ipc.ts e2e/add-project.e2e.ts
bun run typecheck
bun run test -- add-project project-sources

# E2E (z ade/web/, po zbudowaniu aplikacji)
ADE_APP=<ścieżka do zbudowanej binarki> bunx playwright test e2e/add-project.e2e.ts
```

Wyniki: do uzupełnienia po przebiegu na Studio.
