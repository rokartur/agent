# Nowe sesje, projekty i katalogi Scratch

Wiersze: BAR-09, BAR-14, BAR-15, BAR-16, BAR-18, BAR-64, BAR-66

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `d0095eb3d3dfe7fe3344cdd6064e6f364498cdb3ed1a30a3602a195217142621`, programu `636d930b720178579af46ed23565c2eaac0ea43b2697b0d9a2948a56518c8c5b`.

Test: Playwright na spakowanej aplikacji z osobnymi katalogami HOME. [Nawigacja](../../ade/web/e2e/navigation.e2e.ts) oraz [sekcje paska](../../ade/web/e2e/sidebar-sections.e2e.ts). Lokalne repozytoria Git, w tym dodatkowy worktree, i powłoka /bin/sh w terminalu ADE. Logi na Studio w `/tmp/ade-663-ui`.

Wynik: Przeszło 12 prób w bar666e-check.log i 18 w bar666e-extra.log. Podpis aplikacji i ZIP przeszły kontrolę. W ade/web przeszły typecheck, lint, fmt i 2627 testów, 2 pominięto (bar666e-final-*.log). W ade przeszły Clippy dla ade-tauri ze wszystkimi celami i ostrzeżeniami jako błędami oraz trzy testy Rust dotyczące bieżącego checkoutu i promocji katalogu (bar666e-clippy.log, bar666e-rust.log). Przed poprawką cztery próby skrótów i ochrony repozytorium kończyły się niepowodzeniem (bar666d-before.log).

- BAR-09. W menu folderu wybrano Hide project. Pozycja zniknęła z widoku, a zapis pozostał w indeksie. Przełącznik ukrytych projektów przywrócił widoczność. Po ponownym ukryciu uruchomiono New session z palety i wybrano ukryty projekt. W indeksie zachowała się poprzednia rozmowa, a nowa ma właściwy katalog.
- BAR-14. Przy dwóch projektach Cmd+N oraz Cmd+Shift+O otwierają wybór projektu, Esc anuluje. Po wyborze drugiego projektu Shift+klik zaczyna kolejną sesję w tym samym katalogu. Z pustą listą projektów Cmd+N otwiera sesję bez projektu.
- BAR-15. Cmd+Shift+N z dodatkowego worktree review tworzy sesję w tym samym katalogu i zachowuje powiązanie z głównym projektem. Git nadal wskazuje gałąź review. W sesji bez projektu powstaje osobny katalog Scratch.
- BAR-16. Cmd+Alt+N tworzy własny katalog pod ~/.agents/app/scratch. Sprawdzono odrębne katalogi, usunięcie sesji po wygaśnięciu Cofnij i odczyt zachowanego pliku. Zainicjowanie repozytorium w HOME przed uruchomieniem blokuje tworzenie sesji bez projektu. Po utworzeniu repozytorium nadrzędnego już w trakcie sesji terminal zachowuje GIT_CEILING_DIRECTORIES i Git nie widzi tego repozytorium. Przeszedł też test Rust the_scratch_root_and_its_folders_inside_a_repository_are_in_none (bar666d-rust.log).
- BAR-18. Turn into project utworzyło .git, przeniosło obie sesje w tym katalogu do projektu i zachowało treść obu rozmów. Wcześniej Shift+klik po zmianie tworzył kolejny katalog Scratch (bar666d-promotion.log). Teraz nowa sesja używa katalogu utworzonego projektu.
- BAR-64. Przesłano zdarzenia DragEvent z dwoma plikami File do zarchiwizowanej i do zwykłej sesji. Otworzyła się zwykła sesja z tekstem istniejącego szkicu i dwoma załącznikami. Porównano zawartość obu plików na dysku. Archiwum pozostało bez załączników. Również bezpośrednia próba przypięcia plików przez sidebar_views_attach zwróciła komunikat o trybie tylko do odczytu.
- BAR-66. Ukrycie tagu bot zostawiło na liście wątek z innym tagiem i wątek bez tagu. Ukrytą rozmowę znaleziono po tytule w wyszukiwarce paska i palecie Jump to session oraz po treści w wyszukiwarce sesji. Przy włączonym ukrywaniu i pustej liście wybranych tagów po restarcie pozostała tylko rozmowa bez tagu.
