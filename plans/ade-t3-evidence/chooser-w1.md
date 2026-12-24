# Lokalny folder i systemowy wybór katalogu

Oba wiersze sprawdza `ade/web/e2e/folder-chooser.e2e.ts`. Test używa prawdziwego gita i systemowego okna wyboru, bez podstawionej odpowiedzi `ADE_FAKE_PICKED_FOLDER`.

Pakiety ADE 0.1.138:

- macOS 27.3 ARM64 na Studio, pakiet debug `Agent.app` podpisany ad hoc. SHA-256 programu `ade-tauri`: `a4173e872c2511ad37a72743c76bd140425dfeed6453c7a0c96b6abe3201b85b`.
- Ubuntu 24.04 ARM64 w kontenerze bez sieci, Xvfb bez menedżera okien, pakiet release `ADE-linux-aarch64.tar.gz`. SHA-256: `37c390a821e8f26b3f115465f50361dacbc8d0cc4dbbaa89f5389d0c4189ab09`.

## PRJ-01

Wiersz: PRJ-01
Data: 2026-12-24
Rewizja: 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025. Wcześniej na Studio kod aplikacji 3859c61cb59fc5080a9b9d83f4185513bee2cff6, testy 226982a14ea93fea59242e236b4d61236f5cbee3 na Linuksie i 28b2086adfd18c7193596e1157de82a6ea70050b na macOS (różni je tylko obsługa okna GTK).

Wynik: dodawanie folderu i komunikat o repozytorium bez commitów przeszły na macOS (1/1, 7,8 s) i Linuksie (4/4). Na Windows przeszły 3/3 (win-check 51416545451, dysk NTFS). W CI ten sam test przeszedł na macOS i Ubuntu (51427270660) oraz na Windows (51465713445). „Open WSL folder” otworzył okno wyboru w dystrybucji i dodał z niej folder jako projekt na `windows-latest` w `tauri.yml` 51495962207 (rewizja a63fd238). Wcześniejsze próby tego testu opisano niżej.

Test: „PRJ-01: a local folder starts at the base folder, becomes a project without a session, and an unborn parent names its root” oraz test Rust `a_folder_in_a_repository_without_commits_names_the_root_until_the_first_commit`.

### Luka

Na Windows komunikat o repozytorium nadrzędnym podawał jego korzeń z prefiksem `\\?\`, którego nie da się użyć w palecie. Repozytorium innego właściciela, a takie jest dla Windows każde na udziale WSL, git odrzucał. Folder był wtedy dodawany bez komunikatu.

### Kroki

1. Local folder zaczyna od katalogu z `addProjectBaseDirectory` i pokazuje jego podfoldery. Po wpisaniu `app` i zatwierdzeniu w indeksie jest dokładnie jeden projekt. Żadna sesja nie dostała promptu.
2. Podfolder repozytorium bez commitów został odrzucony. Komunikat wymienił korzeń repozytorium i poradził dodać go albo zrobić pierwszy commit. Okno zostało otwarte, projekt nie powstał.
3. Po pierwszym commicie ten sam podfolder został dodany.
4. Samo polecenie `add_project` dodało projekt i nie zmieniło liczby sesji.

Test Rust sprawdza też nieistniejący jeszcze podfolder, sam korzeń, folder poza repozytorium i uszkodzone repozytorium. Przeszedł na macOS, Ubuntu i Windows (51427270660). Pozostałe próby lokalnego folderu z `add-project.e2e.ts`, z odpowiedzią podstawioną w miejsce okna wyboru, przeszły na macOS i Ubuntu w tym samym przebiegu. Na Windows cały plik jest pomijany, bo jego `git` i `gh` to skrypty powłoki.

### Pozostaje

Windows, w tauri.yml:

- „PRJ-01: Open WSL folder opens the chooser at the distribution, whose folder is added by its share”. Otwiera okno wyboru na `\\wsl.localhost\ade-e2e`, tworzy w nim folder, dodaje go po ścieżce udziału i powtarza tam kroki 2 i 3.

Jedyny przebieg z dystrybucją to 51427270660 (0e5d347d), Alpine jako WSL 1. Agent wykrył dystrybucję jako domyślną, a „Open WSL folder” otworzył systemowe okno wyboru na `\\wsl.localhost\ade-e2e`. Potem test zatrzymał się na własnym skrypcie: `windows-native.ps1 new-folder` zgłosił „Target element cannot receive focus.”. Skrypt poprawiono w 9df9a808. Od tego czasu sprawdził go na Windows tylko test PRJ-22. Przebieg 51465713445 nie miał dystrybucji, więc test WSL był tam pominięty. Nie wiadomo więc jeszcze:

1. czy folder wybrany w dystrybucji zostaje projektem o ścieżce `\\wsl.localhost\…`,
2. czy podfolder repozytorium bez commitów w dystrybucji zostaje odrzucony z nazwą jego korzenia.

Krok CI importuje Alpine jako WSL 1. Gdy import się nie uda, test WSL jest pominięty, a przebieg dostaje ostrzeżenie „No WSL distribution”. Zielony przebieg z tym ostrzeżeniem nie dowodzi „Open WSL folder”.

## PRJ-22

Wiersz: PRJ-22
Data: 2026-12-24
Rewizja: 0e5d347d w CI na Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025. Wcześniej na Studio kod aplikacji 3859c61cb59fc5080a9b9d83f4185513bee2cff6, testy 226982a14ea93fea59242e236b4d61236f5cbee3 na Linuksie i 28b2086adfd18c7193596e1157de82a6ea70050b na macOS.

Wynik: przeszło na macOS (1/1, 8,6 s) i na Linuksie (3/3, od 7,2 s do 16,1 s). Na Windows Server przeszło 3/3 (win-check 51424007841). W CI przeszło na Ubuntu (51427270660, 7,0 s) i na Windows (51465713445, 17,8 s). Na macOS w CI test jest pomijany, bo nie ma tam skompilowanego `desktop-native.swift`, więc dowodem jest przebieg na Studio.

Test: „PRJ-22: the system's chooser opens at the typed folder, one at a time, and adds only what it returns”. Na macOS potrzebuje skompilowanego `e2e/desktop-native.swift` w `ADE_TEST_NATIVE_MENU`.

### Luka

Okno wyboru z CEF miało przycisk „Upload”, otwierało się w katalogu nadrzędnym wpisanego folderu, a na macOS i Linuksie nie tworzyło folderów. Przy otwartej karcie przeglądarki nie otwierało się wcale. Aplikacja używa teraz okien systemu: `NSOpenPanel`, `FileDialog` z GTK i `IFileOpenDialog`.

### Kroki

1. Po wpisaniu `~/code/` przycisk w palecie otworzył okno wyboru. Na macOS Accessibility pokazało folder `code` oraz przyciski New Folder, Cancel i Open.
2. Drugie `project_pick_folder` przy otwartym oknie zwróciło `null`. Nadal było jedno okno.
3. Anulowanie zostawiło paletę z wpisaną ścieżką i pustą listę projektów.
4. Folder „made here” utworzony w oknie wyboru powstał w `code` i stał się projektem.
5. Z otwartą kartą przeglądarki okno otworzyło się w innym wpisanym folderze, a jego zatwierdzenie dodało ten folder.

Pierwszy przebieg na Linuksie nie przeszedł kroku 4. Test wpisywał nazwę po stałej sekundzie, zanim GTK o nią zapytało. Potem czekał na nowe okno X i na GitHubie brał za to pytanie podpowiedź przycisku, więc nazwa przepadała. Teraz rozpoznaje pole nazwy po wysokości okna i powtarza kliknięcie albo wpisanie, dopóki GTK go nie przyjmie. Kod aplikacji się nie zmienił.

### Co było symulowane

- Okno na macOS naciska Accessibility, na Linuksie `xdotool`, na Windows komunikaty okien, mysz i klawiatura z `windows-native.ps1`.
- Test na Linuksie nie odczytuje folderu pokazanego w oknie. Wynika on z miejsca, w którym powstał nowy folder, i ze ścieżki dodanego projektu.

### Pozostaje

Zwykły Windows: sprawdzono tylko angielski Windows Server z CI. Dom testu ma tam katalog `Desktop`, bo bez niego systemowe okno wyboru zasłania się komunikatem „Location is not available”.
