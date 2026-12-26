# SnapShot okna na macOS: drzewo elementów i prawdziwy skrót

SnapShoty zostają tylko na macOS (decyzja właściciela z 2026-12-22), więc ten plik nie obejmuje Windows ani Linuksa. Wszystko uruchomiono na Studio: macOS 27.3 (26C62), Apple M1 Max. Każdy test miał własny, tymczasowy HOME, bez kont i bez płatnych wywołań.

Paczka testów e2e: `Agent.app` 0.1.138 (build debug, podpis `sign-tauri.sh`), SHA-256 `ade-tauri` `4ac2cf1ed3540f81db90193dd990fe352e6715b0581efb00a8e28949158bbf9a`. Zbudowano ją przed zatwierdzeniem zmian, z tych samych plików Rust i web, które są w rewizji `5925c5ff`. Plik testu ma w `97247146` inaczej złamany komentarz niż w przebiegach.

Kontrola końcowa: z czystej rewizji `7e4642c4` (te same pliki Rust, web i testów co w `97247146`) zbudowano paczkę jeszcze raz: 0.1.138, SHA-256 `ade-tauri` `4cd9567905edd2d74e6e570cca7f06a867a7ef533fbc16049eadfc19c81d0f59`. Wyniki są w sekcji „Przebiegi”.

Uprawnienia na Studio: dostępność i wysyłanie klawiszy są przyznane, nagrywania ekranu system odmawia. Ustawień prywatności nie zmieniano. Dlatego **prawdziwy obraz okna nie powstał w żadnym przebiegu na Studio**. Powstał w CI, zobacz [VOX-13](#vox-13).

## VOX-12

Wiersz: VOX-12
Data: 2026-12-23
Rewizja: `5925c5ff` (aplikacja), `97247146` (test)
Wynik: częściowy. Drzewo elementów odczytane z prawdziwych okien innej aplikacji działa w paczce. Brakujący tu prawdziwy obraz okna jest w `mac-permissions514.md`.
Test: `ade/web/e2e/snapshot-native.e2e.ts`, `ade/web/e2e/window-snapshot.e2e.ts`, testy modułu `snap` w `ade-core`

Osobny program `ade/web/e2e/snapshot-window.swift` otwiera zwykłe okna AppKit. Agent czyta je przez systemowe API dostępności. Test „VOX-12: the note is the element tree…” przeszedł 8 z 8 i 5 z 5 razy w dwóch ostatnich seriach i pokazał:

1. Menu dodawania → „Attach a window snapshot” → okno: szkic dostaje PNG i notatkę Markdown z nazwą aplikacji i tytułem okna.
2. Notatka jest drzewem: role, nazwy, wartości, stany (`disabled`, `checked`), wcięcia i miejsca. Miejsca są w pikselach obrazu; dla obrazu 2× czerwony kwadrat ma współrzędne dokładnie dwa razy większe niż w punktach okna. Treść pola hasła nie trafia do notatki.
3. Okno o podobnym tytule daje własny tekst. Po zmianie tytułu od czasu wylistowania notatka nie zawiera żadnego tekstu. Dwa okna o tym samym tytule rozróżnia położenie, a gdy i ono jest takie samo, notatka nie zawiera tekstu. Okno bez tytułu jest rozpoznawane po położeniu.
4. Dokument za długi na drzewo daje płaski tekst.
5. Aplikacja, która odpowiada wolno, daje w czasie poniżej 5 s część drzewa z dopiskiem o pominiętych elementach. Sprawdzono 400 elementów po 30 ms i 5 elementów po co najmniej 1 s. Zrzut zrobiony zaraz po takim odczycie też ma drzewo. Aplikacja, która nie odpowiada, daje sam obraz, bez notatki.
6. Okno zamknięte po wylistowaniu daje błąd „The window has closed.”.

Punkt 5 wykrył dwie usterki:

- Zawieszona aplikacja dawała notatkę „okno nie ma tekstu”. Poprawka jest w `a9c14f4a`.
- Elementy odpowiadające po sekundzie lub dłużej gubiły całe drzewo. Jedno pytanie bez odpowiedzi trwa w macOS około 1,5 s, więc przekraczało limit 3 s razem z tym, co już odczytano, a następny zrzut nie dostawał elementów. Teraz każde pytanie kończy się najpóźniej z limitem odczytu (`81b4c1f8`). Ten sam test na poprzedniej paczce (`59dd5f94…`) nie przeszedł: był sam obraz, bez notatki. Osobna próba na zawieszonym programie testowym pokazała, że macOS przestrzega tego limitu: przy 50, 300 i 1000 ms pytanie kończyło się po 50, 304 i 1004 ms.

Test „without Screen Recording…” działał bez atrap: włączenie skrótu odpowiada „Allow Screen Recording for Agent before enabling SnapShots.”, okno wyboru też wymienia to uprawnienie, a żaden plik nie powstaje. Przeszedł 8 z 8 i 5 z 5 razy.

Pozostałe zachowania wiersza (szkic zachowany, brak obrazu z podaniem przyczyny, nowy lokalny szkic przy zdalnym wątku) sprawdza `window-snapshot.e2e.ts`: 15 z 15 na obu paczkach, z podstawionymi narzędziami.

Podstawione: plik obrazu, lista okien (z prawdziwymi identyfikatorami i PID) i wynik `screencapture`. Prawdziwe: okna, ich położenie, odczyt dostępności, limity czasu, zapis załączników.

Nieuruchomione: test „both Shift keys attach the real picture and elements…”. Bez atrap porównuje piksele prawdziwego obrazu z miejscami w notatce. Na Studio został pominięty w każdym przebiegu, z podaną przyczyną (brak Screen Recording). Zadania macOS w `tauri.yml` obejmują ten plik; gdy runner nie ma uprawnienia, test zostawi ostrzeżenie w podsumowaniu. W CI jeszcze nie działał. Tak samo nie uruchomiono testu Rust `a_snap_shot_of_a_textedit_window_holds_its_picture_and_text` (`#[ignore]`).

## VOX-13

Wiersz: VOX-13
Data: 2026-12-24
Rewizja: `5925c5ff` (aplikacja), `97247146` (test); przebieg w CI: `0e5d347d`
Wynik: spełnione na macOS, razem z przypadkiem brzegowym. Skrót działa z prawdziwymi klawiszami i monitorem systemu, a przy przyznanym nagrywaniu ekranu także z prawdziwym obrazem.
Test: `ade/web/e2e/snapshot-native.e2e.ts`, `a_modifier_pair_is_physical_and_fires_once_per_chord` i `the_target_is_the_active_apps_front_window_or_a_reason` w `ade-tauri`

Program testowy jest na pierwszym planie, a klawisze idą przez system do całej sesji (`CGEvent`), jak z klawiatury, od razu po przejściu programu na pierwszy plan. Odbiera je globalny monitor `NSEvent` w paczce. Kroki:

1. Przed włączeniem oba klawisze Shift nic nie robią, a Agent zostaje w tle.
2. Po włączeniu domyślna para (oba Shift) dołącza jeden obraz i notatkę z okna z pierwszego planu. Agent wychodzi na wierzch, tekst szkicu zostaje niewysłany. Oba klawisze Option nie robią nic.
3. Nagrywanie wstrzymuje starą parę: naciśnięta w drugiej aplikacji, gdy nagrywanie trwa, nie robi zrzutu. Normalnie nagrywanie kończy się, gdy Agent traci pierwszy plan, więc test zatrzymuje zdarzenie `blur` strony. Ta sama para naciśnięta w Agencie staje się nowym wyborem. To nie dowodzi wstrzymania, bo globalny monitor nie dostaje klawiszy naciśniętych w samym Agencie. Potem nagrano oba klawisze Option.
4. Nowa para działa od razu, stara już nie.
5. Okno znika w trakcie zrzutu: „The captured window changed or closed. Try again.”. Aplikacja bez okna: „No visible window in the active application.”. W obu przypadkach nic nie jest dołączane.
6. Po wyłączeniu para należy znów tylko do innych aplikacji.

Przebieg w CI z przyznanym nagrywaniem ekranu: 51427270660 (`tauri.yml`, rewizja `0e5d347d`), runner `macos-26-arm64`, paczka release. Runner ma od GitHuba dostępność i nagrywanie ekranu; test o nic nie prosi.

- „VOX-12, VOX-13: both Shift keys attach the real picture and elements of the window in front”: przeszedł, 5,8 s. Nic nie jest podstawione. Agent zgłasza oba uprawnienia jako przyznane, skrót włącza się w Ustawieniach, a oba klawisze Shift naciśnięte w innej aplikacji dołączają jeden obraz i jedną notatkę. Rozmiar obrazu zgadza się z oknem, a czerwony kwadrat jest w pikselach tam, gdzie podaje notatka. Agent wychodzi na wierzch, a szkic zostaje niewysłany.
- „VOX-13: real keys capture the app in front, and recording a new pair pauses the old one”: przeszedł, 24,7 s (kroki 1–6, obraz podstawiony).
- „VOX-12, VOX-13: without Screen Recording the shortcut stays off and says what it needs”: pominięty, bo runner ma uprawnienie. Dowodem jest Studio, 5 z 5 i 8 z 8.
- `a_modifier_pair_is_physical_and_fires_once_per_chord` i `the_target_is_the_active_apps_front_window_or_a_reason`: przeszły.

Kontrola kroku 3: w paczce, z której usunięto tylko wywołanie `watchSnapshot([])` na początku nagrywania, ten sam test nie przeszedł, bo powstały zrzuty. Tej zmiany nie zatwierdzono.

Zmiany w obsłudze klawiszy (`5925c5ff`):

- Po zrzucie Agent wychodzi na wierzch, więc puszczenie klawiszy trafia do niego, a monitor go nie słyszy. Potwierdził to osobny program z tym samym monitorem. Monitor pamiętał wtedy starą parę jako wciśniętą i mógł przeoczyć następną, gdy jej pierwszy klawisz wciśnięto jeszcze w Agencie. Teraz decyduje sam klawisz ze zdarzenia. Tę sytuację sprawdza test jednostkowy, nie e2e.
- Gdy system nie poda innej aktywnej aplikacji, Agent podaje przyczynę zamiast nic nie robić. Tej ścieżki nie udało się wywołać na żywo: w 42 próbach z klawiszami wciśniętymi 0–30 ms po zmianie aplikacji, także przy zajętym głównym wątku, system ani razu nie podał programu z monitorem.

Podstawione: obraz, lista okien i sprawdzenie uprawnień (plik `native-shortcut` w folderze atrap instaluje prawdziwy monitor mimo braku Screen Recording). Prawdziwe: klawisze, monitor, aktywna aplikacja, elementy okna, przejście Agenta na wierzch.

## Przebiegi

Kontrola końcowa na paczce `4cd95679…`, 2026-12-23:

| Test | Wynik |
|---|---|
| `window-snapshot.e2e.ts` | 15 z 15 |
| Drzewo (VOX-12) | 5 z 5 |
| Klawisze (VOX-13) | 5 z 5 |
| Prawdziwy obraz | pominięty 5 z 5 |
| Odmowa uprawnienia | 5 z 5 |

Testy jednostkowe w tej samej kontroli: `ade-tauri` 1625, web 2919 (2 pominięte), `ade` 270. W `ade-core` przeszło 557, a 1 nie: `the_installed_codex_prints_the_committed_schema`, bo na Studio zainstalowano nowsze `codex-cli 0.180.0`. Ten test nie dotyczy SnapShotów. Sam moduł `snap`, skompilowany osobno na Linuksie (arm64), przeszedł 11 testów i clippy; całego `ade-core` na Linuksie nie zbudowano, bo kontener nie miał Zig.

Seria przed zatwierdzeniem zmian, na paczce `4ac2cf1e…`: 8 przebiegów `snapshot-native.e2e.ts`. W tym czasie zapisywano, jakie aplikacje przechodzą na pierwszy plan. W każdym przebiegu odnotowano tylko 5–6 przejść obcych aplikacji (`loginwindow` i jedna inna), a testy mimo to przeszły.

| Test | Wynik |
|---|---|
| Drzewo (VOX-12) | 8 z 8 |
| Klawisze (VOX-13) | 8 z 8 |
| Prawdziwy obraz | pominięty 8 z 8 |
| Odmowa uprawnienia | 8 z 8 |

Wcześniejsze serie testu klawiszy, na paczkach pośrednich, miały błędy: 1 z 5, 3 z 10 i 7 z 12 przebiegów (ostatnia na paczce z dodatkowym zapisem zdarzeń). Dwie ostatnie serie zapisywały aplikację z pierwszego planu. Zapis pokazał wtedy obce procesy, a kontrola zaraz po serii pokazała, że okna innych zestawów ADE na Studio przejmują pierwszy plan średnio co 1–2 s. W jednym zbadanym przebiegu system w chwili skrótu podał obcy proces, więc Agent pokazał „No visible window in the active application.”. Nie każdy z tych błędów zbadano osobno. Wcześniej opisany przebieg, w którym klawisze dotarły do programu testowego, a zrzut nie powstał, nie powtórzył się i jego przyczyna nie jest potwierdzona. Test nie czeka już 300 ms przed klawiszami.
