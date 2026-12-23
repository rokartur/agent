# SnapShot okna na macOS: drzewo elementów i prawdziwy skrót

SnapShoty zostają tylko na macOS (decyzja właściciela z 2026-12-22), więc ten plik nie obejmuje Windows ani Linuksa. Wszystko uruchomiono na Studio: macOS 27.3 (26C62), Apple M1 Max. Każdy test miał własny, tymczasowy HOME, bez kont i bez płatnych wywołań.

Paczka testów e2e: `Agent.app` 0.1.138 (build debug, podpis `sign-tauri.sh`), SHA-256 `ade-tauri` `59dd5f949115f0eac1db03b48c22a2138a13b4cecef3e1211f549b98b77dc393`. Zbudowano ją przed zatwierdzeniem zmian. Te same pliki Rust trafiły potem do rewizji `a9c14f4a`.

Uprawnienia na Studio: dostępność i wysyłanie klawiszy są przyznane, nagrywania ekranu system odmawia. Ustawień prywatności nie zmieniano. Dlatego **prawdziwy obraz okna nie powstał w żadnym przebiegu**.

## VOX-12

Wiersz: VOX-12
Data: 2026-12-23
Rewizja: `a9c14f4a` (aplikacja), `de3f4d27` (test)
Wynik: częściowy. Drzewo elementów odczytane z prawdziwych okien innej aplikacji działa w paczce. Brakuje prawdziwego obrazu.
Test: `ade/web/e2e/snapshot-native.e2e.ts`, `ade/web/e2e/window-snapshot.e2e.ts`, testy modułu `snap` w `ade-core`

Osobny program `ade/web/e2e/snapshot-window.swift` otwiera zwykłe okna AppKit. Agent czyta je przez systemowe API dostępności. Test „VOX-12: the note is the element tree…” przeszedł 5 z 5 razy w ostatniej serii i pokazał:

1. Menu dodawania → „Attach a window snapshot” → okno: szkic dostaje PNG i notatkę Markdown z nazwą aplikacji i tytułem okna.
2. Notatka jest drzewem: role, nazwy, wartości, stany (`disabled`, `checked`), wcięcia i miejsca. Miejsca są w pikselach obrazu; dla obrazu 2× czerwony kwadrat ma współrzędne dokładnie dwa razy większe niż w punktach okna. Treść pola hasła nie trafia do notatki.
3. Okno o podobnym tytule daje własny tekst. Po zmianie tytułu od czasu wylistowania notatka nie zawiera żadnego tekstu. Dwa okna o tym samym tytule rozróżnia położenie, a gdy i ono jest takie samo, notatka nie zawiera tekstu. Okno bez tytułu jest rozpoznawane po położeniu.
4. Dokument za długi na drzewo daje płaski tekst.
5. Aplikacja, która odpowiada wolno, daje w czasie poniżej 5 s część drzewa z dopiskiem o pominiętych elementach. Aplikacja, która nie odpowiada, daje sam obraz, bez notatki.
6. Okno zamknięte po wylistowaniu daje błąd „The window has closed.”.

Punkt 5 wykrył usterkę. Zawieszona aplikacja dawała notatkę „okno nie ma tekstu”, bo macOS kończy pytanie wcześniej niż nasz limit. Poprawka jest w `a9c14f4a`.

Test „without Screen Recording…” działał bez atrap: włączenie skrótu odpowiada „Allow Screen Recording for Agent before enabling SnapShots.”, okno wyboru też wymienia to uprawnienie, a żaden plik nie powstaje. Przeszedł 4 z 5 razy; piąty przebieg opisuje sekcja [Przebiegi](#przebiegi).

Pozostałe zachowania wiersza (szkic zachowany, brak obrazu z podaniem przyczyny, nowy lokalny szkic przy zdalnym wątku) sprawdza `window-snapshot.e2e.ts`: 15 z 15 na tej samej paczce, z podstawionymi narzędziami.

Podstawione: plik obrazu, lista okien (z prawdziwymi identyfikatorami i PID) i wynik `screencapture`. Prawdziwe: okna, ich położenie, odczyt dostępności, limity czasu, zapis załączników.

Nieuruchomione: test „both Shift keys attach the real picture and elements…”. Bez atrap porównuje piksele prawdziwego obrazu z miejscami w notatce. Na Studio został pominięty w każdym przebiegu, z podaną przyczyną (brak Screen Recording). Zadania macOS w `tauri.yml` obejmują ten plik; gdy runner nie ma uprawnienia, test zostawi ostrzeżenie w podsumowaniu. W CI jeszcze nie działał. Tak samo nie uruchomiono testu Rust `a_snap_shot_of_a_textedit_window_holds_its_picture_and_text` (`#[ignore]`).

## VOX-13

Wiersz: VOX-13
Data: 2026-12-23
Rewizja: `a9c14f4a` (aplikacja), `de3f4d27` (test)
Wynik: częściowy. Prawdziwe klawisze i prawdziwy monitor systemu działają razem z przypadkiem brzegowym. Nie sprawdzono włączenia skrótu przy przyznanym nagrywaniu ekranu.
Test: `ade/web/e2e/snapshot-native.e2e.ts`, `a_modifier_pair_is_physical_and_fires_once_per_chord` w `ade-tauri`

Program testowy jest na pierwszym planie, a klawisze idą przez system do całej sesji (`CGEvent`), jak z klawiatury. Odbiera je globalny monitor `NSEvent` w paczce. Kroki:

1. Przed włączeniem oba klawisze Shift nic nie robią, a Agent zostaje w tle.
2. Po włączeniu domyślna para (oba Shift) dołącza jeden obraz i notatkę z okna z pierwszego planu. Agent wychodzi na wierzch, tekst szkicu zostaje niewysłany. Oba klawisze Option nie robią nic.
3. Nagrywanie: stara para naciśnięta w trakcie staje się nowym wyborem i nie robi zrzutu. Potem nagrano oba klawisze Option.
4. Nowa para działa od razu, stara już nie.
5. Okno znika w trakcie zrzutu: „The captured window changed or closed. Try again.”. Aplikacja bez okna: „No visible window in the active application.”. W obu przypadkach nic nie jest dołączane.
6. Po wyłączeniu para należy znów tylko do innych aplikacji.

Podstawione: obraz, lista okien i sprawdzenie uprawnień (plik `native-shortcut` w folderze atrap instaluje prawdziwy monitor mimo braku Screen Recording). Prawdziwe: klawisze, monitor, aktywna aplikacja, elementy okna, przejście Agenta na wierzch.

## Przebiegi

Ostatnia seria: 5 przebiegów `snapshot-native.e2e.ts`, gdy na Studio nie działał inny zestaw okien ADE.

| Przebieg | Drzewo (VOX-12) | Klawisze (VOX-13) | Prawdziwy obraz | Odmowa uprawnienia |
|---|---|---|---|---|
| 1 | przeszedł | błąd zamykania | pominięty | błąd zamykania |
| 2–5 | przeszedł | przeszedł | pominięty | przeszedł |

- Oba błędy przebiegu 1 to „Teardown watchdog expired” Chromium przy zamykaniu aplikacji, objaw opisany w [teardown.md](teardown.md). Test zgłasza wtedy tylko błąd zamykania, więc z tego przebiegu nie wiadomo, czy wcześniejsze kroki przeszły. Przyczyny w tym przebiegu nie badano.
- Wcześniej test klawiszy kilka razy nie przeszedł. Część tych błędów wynikała z tego, że inne zestawy testów na Studio przejmowały pierwszy plan. W jednym klawisze dotarły do programu testowego, a zrzut nie powstał. Możliwa przyczyna to klawisze naciśnięte tuż po zmianie aplikacji, zanim Agent dowiedział się o zmianie; nie potwierdzono jej. Test sprawdza teraz, która aplikacja jest z przodu, i czeka 300 ms przed klawiszami.
