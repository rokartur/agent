# Karty rozmowy i zgodność zapisanych układów

Wiersze: WIN-41, WIN-45, WIN-56
Data: 2026-12-21
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Dzienniki są na Studio w `/tmp/ade-622-47a0/win559/`.
Test: W katalogu `ade/web` wykonano `bun run e2e e2e/forge.e2e.ts e2e/panel-tabs.e2e.ts e2e/side-chat-ui.e2e.ts -g 'WIN-45|WIN-41|menu opens an empty side chat'`. Dodatkowe polecenia i wyniki znajdują się poniżej.
Wynik: Na podpisanej aplikacji Panels559.app (SHA-256 `29356f68bfa4eb580423a51e9bc6161c9e07a0a653d1dd4a7a018dd38ce41712`) przeszło sześć prób w 25,4 s (`optional-run.log`). Osobno przeszedł `e2e/panel-tabs.e2e.ts -g 'WIN-45: Terminal'` w 3,3 s (`optional-term.log`).

## WIN-41 i WIN-45

- Cmd+T otworzyło menu z aktywnymi pozycjami Browser, Terminal, Files, Diff, Pull request, Linked items, Device, Subagents oraz Side chat. Próba z projektem korzystała z lokalnej atrapy gh. Otworzyła dodatkową kartę zmian i PR #7 Add API, przypisała PR do rozmowy, otworzyła go przez Linked items i po powrocie rozwinęła w Subagents krok Read changelog. Cmd+W zamknęło cztery nowe karty. Cmd+Shift+T przywróciło je w odwrotnej kolejności wraz ze szczegółami PR #7. Zwykła karta Diff zachowała swoje miejsce.
- Próby plików objęły zaznaczenie i zamknięcie trzech kart, przywrócenie ich od ostatniej oraz powrót do projektu po usunięciu dokumentu. Browser wrócił w nowej sesji z adresem i profilem, a Device zachował własną nazwę. Side chat otworzył boczną rozmowę. Terminal uruchomił prawdziwą powłokę w prawym panelu powiązaną z aktywnym wątkiem. Polecenie w powłoce zmieniło tytuł karty.
- W rozmowie bez projektu menu ukryło Diff, Pull request, Linked items oraz Issues. Dla zdalnego hosta wcześniejsza próba na Menu559.app wykazała, że Diff oferowało dostęp do lokalnego repozytorium (`remote-before.log`). Po poprawce na podpisanym Math559.app test `e2e/remote-files.e2e.ts -g WIN-45` przeszedł w 14,8 s (`optional-math.log`, próba 3). Połączenie lokalnym potokiem z testowym CLI symulowało zdalny host. Z menu zniknęły akcje lokalnego repozytorium, a Files pokazało zdalny plik notes.txt. Dwie inne próby w tym logu powtórzono po zawężeniu selektora do treści karty i izolacji procesu agenta w projekcie tymczasowym. Przeszły obie (`optional-math2.log`).
- `bunx vitest run src/panel-tabs.test.ts src/layout.test.ts` przeszedł 21/21 (`panel-unit2.log`). Historia pominęła usuniętego właściciela, pozostawiając kartę innej sesji i stały widok Diff. Zapis na dysku pomija karty prywatnych rozmów. Test powiązań typów Rust i TypeScript także przeszedł (`bindings.log`).

- Na podpisanej paczce release `PeerFix559.app` (SHA-256 `33bde338d0ee54b9d48a2a97193496f4b967b3d34f5fb19087748c22330a5aa0`) próba `bun run e2e e2e/remote-files.e2e.ts -g WIN-45` przeszła 1/1 w 6,4 s (`remote-after2.log`). Po podłączeniu katalogu CLI potwierdzono brak lokalnych akcji Git i działanie Files na zdalnym hoście. Kontrola typów, lint i formatowanie przeszły, podobnie jak 58/58 testów Vitest układu, kart i integracji z Git (`optional-unit.log`).

## WIN-56

- Zapis GPUI v1 → Tauri. Na podpisanym Front559.app (SHA-256 `5be3bf352dabb77c29f5926192d639490ce68f8d0d760e5053a2967b74a5d778`) polecenie `bun run e2e e2e/window.e2e.ts -g WIN-56` przeszło 2/2 w 9,9 s (`legacy-v1.log`). Sprawdzono środek okna i trzy doki, zmianę aktywnej karty, odrzucenie brakującej linii i nieczynnego terminala, zachowanie sąsiedniej sesji i ponowne otwarcie po migracji.
- Zapis Tauri v2 → GPUI. W katalogu `ade` polecenie `cargo test --locked -p ade --bin ade -- legacy_reader_opens_the_tauri_tree_without_overwriting_it` przeszło 1/1 (`layout-gpui.log`). Natywny test otworzył okno GPUI z magazynu zapisanego w formacie v2. Widoczna pozostała istniejąca linia. Brakująca sesja i martwy terminal nie wróciły. Próba zastąpienia nowszego zapisu przez v1 zwróciła błąd. Ponowny odczyt tego samego magazynu wykazał zgodność całego układu v2 z oryginałem.
- `cargo test --locked -p ade-core --lib layout::tests` przeszło 14/14 (`layout-gpui-core.log`). Próba zagnieżdżonych podziałów porównała całe drzewo po konwersji, w tym proporcje, kolejność i aktywne karty. Projekcja dla GPUI działa tylko w pamięci. Widoki dostępne wyłącznie w Tauri pozostają zapisane w v2, a zmiany układu wykonane w GPUI nie nadpisują v2.
