# Sterowanie sesjami, zadaniami i panelami Git

Wiersze: PKEY-19, PKEY-20, PKEY-21, PKEY-22, PKEY-23, PKEY-24, PKEY-25, PKEY-26

Data: 2026-12-21

Rewizja: ADE 0.1.138 ze zmianami od `31d2733e`. Na Studio z macOS arm64 uruchomiono prawdziwy `agent serve` z `cmd559/cli/target/debug/agent` o SHA-256 `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`. Playwright sterował aplikacją CEF, a w wybranych przypadkach również podłączonym terminalem. Testy miały własny katalog domowy, repozytorium i lokalny model HTTP ze sterowanymi odpowiedziami.

Test: W `/tmp/ade-622-47a0/pkey559/ade/web` wykonano `bun run e2e` z plikami `e2e/serve-{history,picker,panels,review,worktrees,tasks,workflows}.e2e.ts` i filtrami dla poniższych przypadków. Dzienniki znajdują się w `/tmp/ade-622-47a0/pkey559`. W tym samym katalogu są próby CLI `check-pty.py` i `chars.rs`. Nie stosowano pełnej kompilacji Cargo.

Wynik: Końcowe próby dla poniższych zachowań przeszły. Na Read559 sprawdzono Git. Na Keys559 sprawdzono historię, worktree, todo i przełączanie sesji. Początkowa asercja cofania obejmowała także stare ramki terminala. Po ograniczeniu kontroli do nowych ramek na Voice559 przeszły 3/3 próby cofania, wznawiania i zmian. Na Skill559 przeszły 3/3 próby workflow. Na Tasks559 przeszło 5 z 5 prób w 45,7 s po usunięciu wyścigu przy przejściu od dwóch kart do pojedynczego podglądu. TypeScript, oxlint i oxfmt zakończyły sprawdzenie testów bez błędów.

- PKEY-19. W polu wyszukiwania `/resume` Tab i Shift+Tab zmieniają zakres, Enter wznawia zapisany wątek z innego projektu. Ctrl+R otwiera historię, Tab i Shift+Tab zmieniają zakres, Esc chroni poprzednią treść szkicu, a strzałki i Enter wstawiają wskazany prompt. W terminalu Esc dwukrotnie, ↑ ↑ ↓ i Enter przywróciły drugi z trzech promptów bez następnego wywołania modelu.
- PKEY-20. Enter na bieżącym worktree zamyka panel. Strzałki i Enter przełączają gałąź. Ruch sesji między dwoma katalogami zachowuje rozmowę. D wyświetla te same trzy ostrzeżenia co CLI dla głównego i bieżącego katalogu oraz wolnej gałęzi. D ponownie usuwa dozwolone worktree po sprawdzeniu zmian. Przytrzymanie klawisza, zmiana listy gałęzi i nowy niezapisany plik nie powodują usunięcia.
- PKEY-21. Enter w `/attach` otwiera inną działającą sesję. Dwa oddzielne X zatrzymują wybraną sesję. Sprawdzono także odmowę dla nieaktualnego PID. W terminalu ↓ i Enter otwierają workflow z paska pod edytorem. X na wybranym przebiegu kończy go przed uruchomieniem drugiej fazy.
- PKEY-22. Pierwszy widok pokazuje wszystkie grupy. W Tab559 dodano widoczne karty. Tab, Shift+Tab i ← → otwierają kartę następnej lub poprzedniej grupy i przenoszą fokus na jej pierwsze zadanie. Test sprawdził zaznaczenie karty i ukrycie pozostałych grup. ↑ ↓ wybierają kartę w grupie. Enter otwiera wyjście, a X zatrzymuje zaznaczoną pracę. Sprawdzono harmonogram, subagenta oraz sesję StartSession z zachowaniem potwierdzenia jej zatrzymania. W logu prawdziwej powłoki sprawdzono ↑ ↓, PageUp/PageDown, Esc, odświeżanie i X. Dwie niezależne powłoki zwróciły różne dane. Przejście → i powrót ← pokazały kolejno wynik pierwszej, drugiej i ponownie pierwszej powłoki. W podłączonym terminalu przejście między grupami paska przez ← → i Enter otworzyło zaplanowane zadania.
- PKEY-23. Po otwarciu `/changes` fokus trafia na pierwszy plik. Enter otwiera diff, ↑ ↓ i PageUp/PageDown zmieniają pozycję przewijania, ← → przełączają pliki, Esc wraca do listy. Na Keys559 natywne przewijanie w CEF zawiodło. Po dodaniu przewijania o jeden albo dziesięć wierszy test przeszedł na Voice559. W `/todos` ↑ ↓ przełączają zadania, spacja przechodzi przez trzy stany, D usuwa tylko wybrane zadanie. Po restarcie CLI pozostała prawidłowa lista.
- PKEY-24. W `/git` sprawdzono automatyczny fokus, Home, End, ↑ ↓, zwijanie i rozwijanie, otwarcie diffu klawiszem Enter i kliknięciem, przewijanie 160 dodatkowych linii, aktualizację po zmianie pliku, Esc w dwóch krokach, Q i powrót fokusu do pola wiadomości. Wykorzystano repozytorium główne, zagnieżdżone oraz połączone worktree.
- PKEY-25. W `/workflows` ↑ ↓ wybierają fazę, Enter i → przechodzą od przebiegu przez fazę do agenta i jego zapisu. ← i Esc wracają o poziom. P zatrzymuje uruchamianie kolejnej fazy do wznowienia. X zatrzymuje przebieg albo wybranego agenta. S, Tab i Enter zapisały skrypt w katalogu osobistym. S i Enter zapisały skrypt projektu. Odczytane pliki były zgodne ze skryptem.
- PKEY-26. W 10 próbach w osobnych pseudoterminalach wykonano oryginalne funkcje `notice`, `confirm` i `ctrl_c_within` z `cli/src/tui/client.rs` przy użyciu biblioteki crossterm z kompilacji CLI. y i Y potwierdziły, n, N, Esc i Ctrl+C odmówiły, dodatkowy znak przed y został pominięty. W oczekiwaniu na ponowne połączenie Ctrl+C działało również po innym znaku. Sam inny znak nie przerwał oczekiwania. Sprawdzono też Enter i Tab bez modyfikatorów i z Ctrl w `typed_char`. W gotowym pliku testowym CLI `agent-4d199924dd61ca23` przeszło 9 z 9 testów składających się z trzech prób wklejania, trzech prób paneli sesji i trzech prób Git. Próby wklejania obejmują obraz, ścieżkę podaną jako serię klawiszy, wiele wierszy, AltGr i pojedynczy Enter wysyłający zwykłą wiadomość. Nie nawiązywano połączenia z drugim hostem ani nie uruchamiano rsync. Nie testowano fizycznej konsoli Windows.

Dodatkowa próba PKEY-22 na Tab559 z dnia 21 grudnia. SHA-256 ade-tauri `728212336ca4618a70eb584f4ebc4595d269f5ca06794dfceed9e22f2aced2b7`. W `/tmp/ade-622-47a0/chat559/tasktabs22/log` przeszły 4/4 scenariusze `serve-tasks.e2e.ts` w 35,4 s, w tym ponowne otwarcie listy po zatrzymaniu zadania.

## Pliki wykonywalne na Studio

| Aplikacja | SHA-256 programu ade-tauri | Dziennik |
| --- | --- | --- |
| Read559 | `8d17b075f5e523d469d20630861b89ec490877de3af79c6dc3c1e04a8764dc26` | `git2.log` |
| Keys559 | `a8045743b915621f1cd74d9bfa62de801544cec3a896893630bf4192181a75bc` | `keys.log`, `rewind.log` |
| Voice559 | `f6af44cab9189fda9e81075c035c93dabf6fff181622dba3b868c40181c4d8a1` | `voice.log`, `footer.log` |
| Skill559 | `7da841b1cb1fb953d4805db4fb6711c5c2aaa94b5db813402cc458406728dec1` | `skill.log` |
| Tasks559 | `b9da6990e580cd2a1edccdaf88bd953a76551314e996aaf227121afb42d7e215` | `tasks.log`, `tasks2.log` |
