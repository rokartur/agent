# Agent w `ade/` • zgodność 1:1 z T3 Code i pełna obsługa Agent CLI

Zaimplementuj w repozytorium `rokartur/agent` kompletną aplikację **Agent** w katalogu `ade/`. Użytkownik T3 Code ma odnaleźć każdą funkcję w tym samym miejscu, wykonać ją tymi samymi gestami i skrótami oraz uzyskać ten sam rezultat. Użytkownik Agent CLI ma móc otworzyć swoją obecną sesję w oknie i kontynuować pracę bez utraty funkcji, danych ani ustawień.

**Zakres to suma funkcji T3 Code, Agent CLI i dotychczasowego ADE. Jedyne wyłączenie obejmuje T3 Connect i zależności służące wyłącznie tej usłudze.** Zbuduj UI na najnowszym opublikowanym `@rokartur/ui`. Zacznij od audytu, po nim od razu wdrażaj, uruchamiaj aplikację, porównuj i poprawiaj kolejne obszary.

**Przygotuj i zweryfikuj kandydata do wydania produkcyjnego.** Osobno wykaż zgodność wyglądu i interakcji, kompletność funkcji oraz gotowość do produkcji na każdej platformie. Każdy z tych trzech wyników wymaga własnych dowodów. Przygotuj i sprawdź paczki lokalnie. Publikacja wydania pozostaje osobną decyzją.

## 1. Ustal wzorzec i chroń istniejącą pracę

- Przeczytaj `AGENTS.md`, `CONTRIBUTING.md`, `GLOSSARY.md` oraz odpowiednie decyzje w `docs/adr/`. Sprawdź `git status`, zmiany w indeksie, poza indeksem i pliki nieśledzone. Zachowaj pracę użytkownika, w tym częściowo przeniesione funkcje i testy. Nie przywracaj hurtowo plików z HEAD. Ustal, co działa przed zmianami.
- Za wzorzec przyjmij domyślną konfigurację aplikacji `/Applications/T3 Code (Nightly).app`. Podczas przygotowywania zadania była to [wersja 0.1.18-nightly.20261220.6517](https://github.com/pingdotgg/t3code/releases/tag/v0.1.18-nightly.20261220.6517), [commit 3f4e5a218213c8885d9fe10f2c4478829385e5fc](https://github.com/pingdotgg/t3code/tree/3f4e5a218213c8885d9fe10f2c4478829385e5fc). Jeśli lokalna wersja jest nowsza, dopasuj do niej publiczny tag. Gdy aplikacji brakuje, uruchom wskazaną wersję ze źródeł. Zapisz wersję i SHA na początku pracy i trzymaj się ich podczas porównań.
- Sprawdź [przewodnik T3 Code](https://github.com/pingdotgg/t3code/blob/3f4e5a218213c8885d9fe10f2c4478829385e5fc/docs/user/README.md), kod, testy i uruchomioną aplikację z tej samej rewizji. Przejdź również przez menu kontekstowe, skróty, ustawienia zaawansowane, Labs i funkcje zależne od platformy lub dostawcy. `plans/ade.md` i `plans/ade-tauri-window-tests.md` wykorzystaj do znalezienia braków. Historyczne „No” i „Not planned” nie ograniczają tego zadania.
- Zachowaj nazwę, ikonę, identyfikatory, dane i kanały aktualizacji Agenta. Nie wymagaj instalacji T3 Code do działania produktu. Zachowaj wymagane informacje licencyjne przy wykorzystaniu kodu źródłowego. Nie kopiuj prywatnych SVG Iconly Pro do repozytorium. Utrzymaj obsługę Lucide bez submodułu.

## 2. Rozdziel T3 Connect od funkcji niezależnych

Zastosuj test zależności. Czy ten sam scenariusz działa bez konta, infrastruktury i tunelu T3 Connect? Jeśli tak, wchodzi do zakresu. Jeżeli tylko jedna gałąź wymaga Connect, usuń tę gałąź i zachowaj resztę.

- Wyklucz logowanie do T3 Connect, przypisywanie hostów do tego konta, automatyczne wykrywanie przez konto, obsługę jego tuneli i przekaźników, konfigurację, odnowienia, wywołania sieciowe, diagnostykę, zachęty i odnośniki do tej usługi. Usuń również puste miejsca i martwe akcje w UI.
- Zachowaj logowanie do dostawców modeli, MCP, OAuth, niezależne integracje i [bezpośrednie sposoby pracy z hostami](https://t3.codes/docs/remote-access). W zakresie pozostają m.in. `agent connect`, `agent serve --tailnet`, `/env`, `/move`, SSH i Tailscale.
- Zachowaj zasady dostępu serwera sesji z ADR 0002. Dla niezależnych funkcji T3 wymagających innego transportu rozdziel warstwę dostępu od wewnętrznego protokołu Agenta. Opisz decyzję i przetestuj uprawnienia. Nie wystawiaj gniazda sesji do sieci ani nie włączaj udostępniania domyślnie.

## 3. Zbuduj sprawdzalną listę funkcji

Prowadź tabelę w `plans/ade-t3-parity.md`. Przy każdym wpisie wskaż konkretny plik, test lub ekran źródłowy. Jeden wiersz odpowiada jednej czynności użytkownika lub samodzielnie sprawdzalnemu zachowaniu. Łącz duplikaty ze wszystkich źródeł. Poniższe dwa scenariusze pokazują szczegółowość wpisów i również wymagają sprawdzenia.

| ID | Źródło | Czynność i oczekiwany wynik | Miejsce w Agencie | Stan | Dowód |
|---|---|---|---|---|---|
| SES-01 | CLI, ADR 0006 | Odpowiedź na pytanie w terminalu zamyka ten sam formularz w GUI dokładnie raz | Sesja, formularz pytania | do sprawdzenia | do uzupełnienia |
| GIT-01 | T3 Code, worktrees | Błąd skryptu tworzenia worktree pokazuje kod wyjścia i log, szkic pozostaje dostępny | Nowa sesja | do sprawdzenia | do uzupełnienia |

Oprócz T3 Code i obu implementacji ADE przejrzyj `cli/docs/`, `docs/features.md`, `docs/remote-sessions.md`, `plugins/README.md`, `agent --help`, `/help`, `/hotkeys` i kod. Wyprowadź listę z rejestrów i dodaj kontrolę, która wykryje pozycje bez przypisanego scenariusza. W chwili przygotowania zadania w drzewie roboczym było 61 komend w `BUILTIN_COMMANDS` z `cli/src/tui/commands.rs`, 34 definicje w `cli/src/tools/tools.json` i 75 pól najwyższego poziomu poza `$schema` w `cli/src/settings.schema.json`. Przelicz je na bieżącym kodzie. Uwzględnij też aliasy, flagi, ustawienia zagnieżdżone, dynamiczne komendy, narzędzia i zdarzenia.

Funkcje interaktywne CLI udostępnij w oknie przez właściwy panel, menu, paletę lub komendę z pełnym wynikiem i obsługą błędów. Samo otwarcie terminala nie spełnia tego warunku. Dla interfejsów skryptowych i integracyjnych zachowaj ich kontrakt, format danych, kody wyjścia i współpracę z GUI. Sprawdź m.in. `-p`, `--json`, `--headless`, ACP i serwer sesji.

## 4. Zachowaj architekturę i wspólny stan

- Rozwijaj `ade/web` (React i TypeScript), `ade/tauri` (okno, CEF i IPC) oraz `ade/core` (Rust) zgodnie z ADR 0008. W `ade/src` sprawdzaj zachowanie starszego interfejsu GPUI i jego testy. Nie buduj drugiego, równoległego UI. Zmiany w `cli/` ogranicz do potrzebnych rozszerzeń wspólnej logiki, protokołu i testów zgodności.
- Dla sesji `agent serve` źródłem prawdy jest serwer. Prześledź przepływ od `cli/src/tui/wire.rs` i `cli/src/tui/server.rs`, przez `ade/core/src/agents/attach.rs` i `ade/tauri/src/ipc.rs`, po `ade/web/src/ipc.ts`. Wykorzystaj zdarzenia, uzgadnianie możliwości klienta i serwera, wznowienie od `seq`, pełne odtworzenie i rozstrzyganie żądań zgodnie z ADR 0001 i 0006. Rozszerzaj protokół z zachowaniem zgodności wstecznej. Generuj `ade/web/src/bindings.ts` z typów Rust poleceniem `UPDATE_BINDINGS=1 cargo test -p ade-tauri --locked` w `ade/`, potem sprawdź wynik bez tej zmiennej.
- Zachowaj niezależne adaptery ACP, Codex i terminala. Rozróżnij możliwości agenta, modelu, konta i hosta. Zmiana modelu lub przekazanie sesji ma przenieść właściwy kontekst i respektować uprawnienia. Nigdy nie zastępuj nieobsługiwanego trybu szerszym dostępem.
- Korzystaj z istniejących danych `~/.agents` i reguł zaufania projektu. Sprawdź odczyt starszych sesji, migrację, restart i powrót do CLI na kopiach testowych. Zachowaj nieznane pola. Oddziel ustawienia urządzenia od ustawień hosta, projektu i sesji.

## 5. Odtwórz UI 1:1 przy użyciu `@rokartur/ui`

W `ade/web` sprawdź `npm view @rokartur/ui dist-tags.latest --registry=https://npm.pkg.github.com`. W chwili przygotowania zadania rejestr, lokalna instalacja i `bun.lock` wskazywały `6.0.1`. Jeśli dostępna jest nowsza wersja, wykonaj `bun add @rokartur/ui@latest`, sprawdź wymagane zależności i dostosuj kod. Utrwal wynik w manifeście i pliku blokady. Nie wypisuj tokenów ani nie zapisuj ich w repozytorium.

Przeczytaj `node_modules/@rokartur/ui/llms.txt`, następnie dokumentację i typy używanych komponentów. Wykorzystuj gotowe elementy, m.in. `prompt-input`, `markdown`, `streaming`, `command-palette`, `diff-review` i `tree-view`. Sprawdź importy w `src/index.css` i uruchom `bunx rokartur-ui sources` zgodnie z dokumentacją zainstalowanej wersji. Brakujące elementy składaj z części biblioteki i jej tokenów. Nie modyfikuj `node_modules` ani nie przenoś do Agenta drugiego systemu komponentów.

**T3 Code wyznacza geometrię, hierarchię i zachowanie. Biblioteka dostarcza komponenty i tokeny.** Dopasuj warianty i motyw tak, aby zgadzały się wymiary, odstępy, typografia, kolory, obramowania, ikony, położenie menu i animacje. Odtwórz też przeciąganie, zmianę rozmiaru, przewijanie, kolejność fokusu, podpowiedzi i reakcje klawiatury. Funkcje występujące tylko w Agencie umieszczaj w istniejących miejscach o tym samym przeznaczeniu. Przykładowo `/eval-builder` powinno dać się znaleźć obok przeglądu zmian, a profile umiejętności przy zarządzaniu umiejętnościami. Zachowaj domyślną kompozycję T3 Code.

## 6. Wdrażaj całe scenariusze

Zacznij od otwarcia projektu, utworzenia sesji Agenta, wysłania wiadomości, odebrania odpowiedzi strumieniowej, zatwierdzenia narzędzia i wznowienia tej samej sesji po restarcie okna. Przejdź przez wszystkie warstwy i dodaj test E2E. Potem rozszerzaj działającą aplikację w poniższej kolejności. Listę uzupełniaj na podstawie audytu.

1. **Okno i nawigacja.** Pierwsze uruchomienie, import, pasek boczny, projekty, sesje bez projektu, wyszukiwanie, filtry, przypinanie, odkładanie, archiwizacja, historia, panele, karty, dodatkowe okna, powiadomienia i paleta poleceń.
2. **Rozmowa.** Szkice, wklejanie i załączniki, wzmianki, komendy, kolejka i sterowanie trwającą turą, pytania, plany, zgody, aktywność narzędzi, Markdown, kod, bloki `ui`, Page, MCP Apps, kontekst, koszty, cofanie zmian w plikach, rozgałęzienia, wątki poboczne i przekazywanie sesji.
3. **Agenci i automatyzacja.** Wszystkie integracje dostawców z obu produktów, wiele kont i przełączanie po wyczerpaniu limitu, modele lokalne i własne, tryby uprawnień, pamięć, instrukcje, hooki, LSP, umiejętności, wtyczki, MCP, Code mode, cele, zadania w tle, harmonogramy, workflow, subagenci i sesje zarządzane.
4. **Kod i narzędzia.** Wiele repozytoriów, worktree i skrypty projektu, edytor, terminal, diff tury, sesji oraz całego repozytorium, komentarze do linii, przeglądy, commity, PR-y, zgłoszenia i CI. Zachowaj rozróżnienie między `/changes` a `/git`. Uwzględnij przeglądarkę, podglądy, urządzenia, zrzuty, adnotacje, nagrania, głos i multimedia.
5. **Konfiguracja i ciągłość pracy.** Motywy, skróty, języki, dostępność, ustawienia projektu i hosta, bezpieczna obsługa sekretów, środowiska, przenoszenie pracy między hostami, funkcje klientów webowych i mobilnych niezależne od Connect, działanie w tle, aktualizacje, diagnostyka i odzyskiwanie po błędach.

Zanim zmienisz działanie funkcji, zapisz oczekiwany rezultat i przypadek brzegowy. Odtwórz brak lub błąd w teście, wprowadź poprawkę i uruchom ponownie także testy sąsiednich funkcji. Po każdej części sprawdź wynik w działającej aplikacji, zaktualizuj dowody w tabeli i zapisz następny otwarty scenariusz. Wznawiając pracę, zacznij od tabeli i aktualnego stanu kodu. Pierwszy działający scenariusz otwiera etap wdrażania pozostałych funkcji.

## 7. Sprawdź wynik

Używaj osobnych profili, tymczasowego `HOME` i testowych repozytoriów. Nazywaj katalogi, logi i skrypty zgodnie z `AGENTS.md`. Nie zmieniaj prywatnych sesji, ustawień ani danych logowania użytkownika. Do testów operacji zewnętrznych używaj kontrolowanych środowisk testowych.

- **Porównanie ekranów.** Uruchom obie aplikacje z tymi samymi danymi, rozmiarem obszaru roboczego, skalą, językiem i motywem. Porównuj zrzuty obok siebie i przez nałożenie. Sprawdź jasny i ciemny motyw, okno wąskie, domyślne i szerokie, pustą sesję, długą historię, strumień, formularz, błąd, otwarte menu, diff i terminal. Sprawdź też stany po najechaniu, zaznaczeniu i uzyskaniu fokusu. Maskuj tylko dane zmienne. Dla każdej rozbieżności ustal przyczynę, popraw ją i ponów pomiar. Sprawdzaj nawet przesunięcia o jeden piksel CSS, inne łamanie tekstu i zmianę miejsca kliknięcia. Udokumentuj celowe różnice wynikające z marki Agent, dodatkowych funkcji lub wyłączenia Connect.
- **Zachowanie.** Powtórz te same sekwencje kliknięć i klawiszy w obu aplikacjach. Sprawdź efekt na dysku i po restarcie, anulowanie, ponowienie, utratę połączenia, brak dostawcy, odmowę zgody, długie nazwy, IME, obsługę samą klawiaturą, czytnik ekranu i ograniczenie ruchu.
- **Wspólna sesja GUI i terminala.** Uruchom sesję w CLI, dołącz z GUI, wyślij wiadomość, odpowiedz na żądanie z drugiego klienta, zerwij połączenie w trakcie tury i dołącz ponownie. Powtórz w odwrotnym kierunku. Sprawdź kolejność, brak podwójnego wykonania, zachowanie szkicu i dalszą pracę po zamknięciu okna. Przetestuj `rewind`, przywrócenie plików i zmianę modelu.
- **Brak T3 Connect.** Sprawdź zbudowaną paczkę, menu, ustawienia, paletę, linki, procesy i ruch sieciowy podczas startu oraz pracy. Potwierdź brak prób połączenia z Connect. Osobno potwierdź działanie funkcji lokalnych i bezpośredniego połączenia do hosta bez tej usługi.

## 8. Zweryfikuj gotowość produkcyjną

Zapisuj środowisko, wersję, kroki, oczekiwany i rzeczywisty wynik oraz dowód. Na każdym systemie sprawdź paczkę zbudowaną z ocenianych zmian. Testy z symulowanym dostawcą wykorzystaj do powtarzalnego odtwarzania zdarzeń. Osobno wykonaj pełną sesję przez rzeczywisty proces `agent serve` i sprawdź integracje w dostępnych środowiskach testowych. Wskaż dokładnie, gdzie użyto symulacji. Dla każdej nowej operacji sprawdź stan oczekiwania, powodzenie, odmowę, błąd i powrót do pracy, o ile dany stan jest możliwy. Komunikat błędu ma mówić, co się stało, co zachowano i jak kontynuować.

| Obszar | Co trzeba wykazać |
|---|---|
| Dane i migracje | Na kopiach z `ade/tests/fixtures/store/` oraz przykładowych danych CLI przeprowadź migrację, przerwij zapis, uruchom ponownie i sprawdź odtworzenie kopii. Porównaj historie, szkice, załączniki, ustawienia, skróty, niezapisane zmiany i powiązania z worktree. Nowszy, nieznany format ma pozostać nienaruszony. |
| Awarie i współbieżność | Sprawdź restart okna i procesu dostawcy, utratę sieci, timeout, limit konta, niedostępny katalog, zajęty plik i pełny dysk w izolowanym teście. Odtwórz jednoczesne zatwierdzenie, anulowanie podczas zapisu i zmianę sesji w trakcie strumienia. Wynik ma być jednoznaczny, bez utraty potwierdzonych danych, powtórzenia operacji lub przypisania odpowiedzi do złej sesji. |
| Uprawnienia i prywatność | Zgodnie z `SECURITY.md` potwierdź egzekwowanie zgód po stronie Rust, izolację treści zewnętrznych od IPC, reguły zaufania projektu i zakres dostępu wtyczek. Sprawdź odmowę i cofnięcie zgody. Użyj sztucznych danych do sprawdzenia, że klucze i tokeny nie trafiają do logów, raportów, zrzutów ani historii rozmowy. |
| Stabilność | W długiej sesji wielokrotnie otwieraj i zamykaj okna, terminale, pliki oraz podglądy. Sprawdź pamięć, CPU, deskryptory, procesy potomne i subskrypcje po powrocie do spoczynku. Odróżnij celowo trwającą sesję od osieroconego procesu. Wyjaśnij każdy trwały wzrost. |
| Instalacja i aktualizacja | Sprawdź czystą instalację bez środowiska deweloperskiego, aktualizację ze starszego wydania, przerwaną aktualizację, odrzucenie niewłaściwego podpisu i bezpieczny powrót do działającej wersji z danymi. Zweryfikuj wymogi ADR 0007 i 0008 na wersji środowiska dołączonej do paczki. |

Przejrzyj każdą zmianę pod kątem prostoty, zgodności kontraktów i obsługi błędów. Usuń zbędne ścieżki, tymczasowe obejścia i dane demonstracyjne z produkcyjnego kodu. Każdy naprawiony błąd zabezpiecz testem regresji. Nie wyciszaj ostrzeżeń, nie rozluźniaj limitów i nie aktualizuj mechanicznie obrazów wzorcowych po nieudanym porównaniu. Ustal i usuń przyczynę niestabilnych testów.

## 9. Zbuduj i przetestuj paczki

Uruchom aktualne kontrole z `CONTRIBUTING.md` i plików `cli.yml`, `ade.yml` oraz `tauri.yml` w `.github/workflows/`. Poniższe polecenia uruchamiaj z katalogu głównego repozytorium. W razie niepowodzenia sprawdź też niezależne części.

```sh
(
  cd cli &&
  cargo test --locked &&
  cargo clippy --all-targets --locked -- -D warnings &&
  cargo fmt --check
) && (
  cd ade/web &&
  bun install --frozen-lockfile &&
  bun run lint && bun run fmt && bun run typecheck && bun run test &&
  bun run icons &&
  if [ "$(uname -s)" = Darwin ]; then
    bun run tauri build --bundles app -- --locked
  else
    bun run tauri build --no-bundle -- --locked
  fi
) && (
  cd ade &&
  cargo fmt --check &&
  cargo clippy --all-targets --locked -- -D warnings &&
  cargo test --locked &&
  cargo fmt --check -p ade-tauri &&
  cargo clippy -p ade-tauri --all-targets --locked -- -D warnings &&
  cargo test -p ade-tauri --release --locked
)
```

Przygotuj paczki przez `ade/scripts/package-tauri.sh` zgodnie z CI w izolowanym katalogu roboczym. Ustaw `ADE_APP` na bezwzględną ścieżkę do programu z paczki. Uruchom Playwright przez `bun run e2e` w `ade/web` lub `ade/scripts/test-studio.sh` na Studio. Sprawdź macOS, Windows i Linux. Zweryfikuj stan ograniczeń CEF z ADR 0008 dla użytych wersji, w tym izolację procesu na Windows oraz obsługę klawiatury i bezczynność na Linuksie. Wynik kontroli aktualności CEF z `ade/scripts/check-cef.py` oceń zgodnie z `CONTRIBUTING.md`.

Porównaj wydajność przed zmianami i po nich na tej samej maszynie. Użyj budżetów Tauri z `plans/ade.md` oraz `ade/scripts/bench.sh` z `ADE_BENCH_APP=tauri`. Skrypt buduje z rewizji Git. Dla zmian spoza zapisanej rewizji uruchom pomiary z `ade/web/bench/run.ts` i `--bench-start` na właściwej paczce. Zapisz częstotliwość odświeżania, czasy startu, CPU w spoczynku, szczyt pamięci, p95 odstępów między klatkami przy ośmiu sesjach i p95 opóźnienia terminala.

## 10. Kryteria ukończenia

Uznaj wdrożenie za kompletne dopiero wtedy, gdy każda pozycja w tabeli ma stan **zweryfikowane** i konkretny dowód albo **wyłączone ze względu na T3 Connect** z uzasadnieniem zależności. Dla UI dołącz porównanie wizualne, dla działania wskaż test i wynik. Sprawdź ponownie pokrycie względem T3 Code, CLI i dotychczasowego ADE. Atrapa, niepodłączony przycisk, pominięty test i brak dostępu do platformy nie dowodzą zgodności.

Przed rekomendacją wydania przejrzyj cały zestaw zmian, zaktualizuj dokumentację użytkownika i powtórz kontrole na końcowej paczce. Powiąż wyniki z wersją, rewizją, lokalnymi zmianami i sumą kontrolną paczki. Po poprawce powtórz testy, na które mogła wpłynąć. Utrata danych, nieprawidłowe uprawnienia, awarie, niedziałające główne scenariusze, niewyjaśnione regresje oraz niezweryfikowane warunki wydania wykluczają rekomendację. Dla każdego systemu osobno podaj decyzję o gotowości do wydania i jej uzasadnienie.

Jeżeli napotkasz przeszkodę, podejmij próbę jej usunięcia i kontynuuj pozostałe prace. Gdy wyczerpiesz dostępne możliwości, oznacz nierozwiązane pozycje jako **zablokowane** i podaj dokładną przyczynę. W raporcie końcowym podaj wersje T3 Code i UI, liczbę pozycji w każdym stanie, linki do tabeli i dowodów, wyniki testów, pozostałe różnice i polecenie uruchomienia zbudowanego Agenta. Dla każdego otwartego problemu podaj wpływ na użytkownika, sposób odtworzenia i następny krok.
