# Tytuł sesji i klawiatura na pasku bocznym

Wiersze: BAR-45, BAR-46, BAR-47
Data: 2026-12-21
Rewizja: Studio, baza 0f671972cccd99a23e75447e19194781da4b5e05 z lokalnymi zmianami, ADE 0.1.138, CLI 0.1.142, @rokartur/ui 6.0.1. Wzorzec T3 Code Nightly 0.1.18-nightly.20261220.6517 na 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
Wynik: W nav42 na macOS i Linuksie ARM64 potwierdzono edycję i anulowanie, pozycję menu przy wierszu, zmianę tytułu, zachowanie starej nazwy po błędzie i ponowienie. Wcześniejszy błąd wymiarów pola edycji nie wystąpił w żadnym z sześciu porównań z Nightly.
Test: `ade/web/e2e/serve-commands.e2e.ts` (BAR-47), `ade/web/e2e/sidebar-rows.e2e.ts` (BAR-45, BAR-46), `ade/web/e2e/sidebar-t3.e2e.ts` (dwuklik i ruch między wierszami), `ade/web/e2e/navigation.e2e.ts` (wąski panel).
Porównanie: Jasny i ciemny motyw, 720 × 620, 1100 × 780 oraz 1440 × 900 pikseli CSS, DPR 2. Materiały na Studio w `/tmp/ade-t3-6517.S7fUck`. Obrazy porównawcze zawierają prywatne ikony, dlatego pozostają poza repozytorium.

## Zmiana tytułu przez CLI

1. W odrębnym HOME uruchom prawdziwy proces CLI w pseudoterminalu i połącz okno z tą samą sesją. Lokalny serwer HTTP zastępuje dostawcę modelu. Żadna próba nie wymaga prywatnego konta.
2. Po pierwszej turze wybierz Regenerate title z menu tytułu. Zatrzymaj odpowiedź modelu. W menu wiersza widać Regenerating… i nie można zlecić drugiej zmiany. Zwolnij odpowiedź. Nowy tytuł musi pojawić się na pasku bocznym, w nagłówku, w terminalu i w dzienniku JSONL.
3. Zleć kolejną zmianę z menu wiersza. Model zwraca błąd. Sprawdź komunikat i porównaj cały dziennik z kopią sprzed próby. Przypisz `mod+shift+u` do `thread.regenerateTitle` i ponów skrótem. Sprawdź nazwę w terminalu i nagłówku. Historia tur nie zmienia się, a liczba żądań konwersacji pozostaje równa jeden.
4. W nav39 na macOS przeszło 8/8 prób w `nav39-bar.log` i 24/24 w `nav39-final.log`. Na Linuksie przeszło 16/16 w `nav39-linux-test.log`. Pliki ZIP i tar.gz miały odpowiednio SHA-256 `778e75ac1a0275b9b8468964398fce43e477940b1ac901402932022abb80e462` i `2d3a64a010ddf8f36bbdad5e6e2603cda473213c029a3801600575dfaa7f3917`.
5. ADE wyłącza ręczną zmianę nazwy w tym samym oknie podczas generowania, żeby spóźniona odpowiedź nie nadpisała edycji. T3 pozostawia ręczną zmianę dostępną. Ochrona w ADE obejmuje pojedynczy renderer. Dwie niezależne instancje nie korzystają z tej samej blokady. Podczas aktywnej tury pozycja generowania jest nieaktywna, zgodnie z oczekiwaniem CLI na zakończenie tury.

## Porównanie z Nightly

W obu aplikacjach wybierz trzeci wiersz projektu colours-demo. Użyj F2, wpisz „Discard this” i anuluj Escape. Przesuń wskaźnik na prawą krawędź okna i użyj Shift+F10. Na końcu zamknij menu klawiszem Escape. Próba ADE sprawdza dodatkowo Enter, fokus i zawartość indeksu. Zdarzenie Enter podczas kompozycji jest symulowane w teście. Pełny test systemowego IME wymaga sesji graficznej.

Wzorzec w `nav40-ref` ma pole o wysokości 20 px, odsunięte od lewej krawędzi karty o 10 px i od górnej o 32 px. W nav40 pole miało 22 px, a odstępy wynosiły 6 i 31 px. Na szerokości 720 px panel miał 320 px zamiast 708 px. W obu motywach przy 1100 i 1440 px T3 otwierało menu w (8, 346), a ADE w (12, 352). Przy 720 px T3 przesuwało menu do y=243, aby zmieścić je nad dolną krawędzią. W teście ADE statyczny wiersz nie ma usługi generowania tytułu. Z tego powodu liczba pozycji menu wiersza różni się od sesji z dostawcą.

Porównanie menu nagłówka wykorzystuje identyczny tekst pytania i odpowiedzi z syntetycznego dostawcy T3. Oddzielne próby z repozytorium na gałęzi main i folderem bez Git rozdzielają wpływ oznaczenia gałęzi od położenia samego menu. Wcześniejszy pomiar nav39 używał innej nazwy projektu i krótszej odpowiedzi.

## Regresja wyglądu wiadomości

W `nav39-radius.log` pomiar zwrócił 0 px zamiast 16 px. Biblioteka UI wyzerowała skalę promieni, a styl aplikacji przywracał ją tylko do xl. Po przywróceniu 2xl test `ade/web/e2e/transcript.e2e.ts` potwierdził promień 16 px, wypełnienie 12 px i limit 80% szerokości w obu motywach. W `nav40-visual.log` przeszło 5/5 prób.

## Wynik porównania nav42

W `nav42-visual.log` na Studio przeszło 5/5 prób na macOS ARM64. W `nav42-geometry.log` zapisano 24 pary pomiarów. Każda para ma zrzuty obok siebie, nałożenie i różnicę. Kolejnych 12 par dla strony startowej i pustej rozmowy ma te same wyniki co nav39 w `nav42-home-visual-counts.log`. Pozostały różnice opisane w [raporcie](../ade-t3-stan-2026-12-21.md).

| Obiekt i szerokość okna | T3 (x, y, szerokość, wysokość) | ADE (x, y, szerokość, wysokość) |
|---|---|---|
| F2, 720 px | 18, 300, 671, 20 | 18, 300, 671, 20 |
| F2, 1100 i 1440 px | 18, 300, 220, 20 | 18, 300, 220, 20 |
| Shift+F10, 720 px | 8, 243, 227.08, 373 | 8, 243, 227, 373 |
| Shift+F10, 1100 i 1440 px | 8, 346, 227.08, 373 | 8, 346, 227, 373 |

Wyniki są takie same w obu motywach. W nav41 przy 720 px menu zaczynało się na y=346 i miało 270 px wysokości. Próba klawiaturą `nav41-compact-probe.log` potwierdziła całkowicie ukryte Delete. W nav42 dolna krawędź leży 4 px nad końcem widoku. Wymiary opierają się na stałej wysokości pozycji 28 px, odstępach separatorów i obramowaniu. Przy zmianach typografii trzeba powtórzyć test. Na Linuksie odstęp półki od krawędzi listy jest mierzony od obszaru dostępnego dla zawartości. Rezerwacja miejsca na pasek przewijania zajmuje tam dodatkowe 10 px.

W repozytorium z gałęzią main menu nagłówka ma 16 pozycji i 251 × 485 px, a T3 ma 251.08 × 485 px. W ADE nazwa gałęzi w nagłówku przesuwa początek menu na x=469.5 zamiast 417.62 przy 1100 i 1440 px oraz na 298.5 zamiast 270.62 przy 720 px. Bez repozytorium pozycja New thread on main odpada i szerokość menu się nie zmienia, a wysokość maleje o 28 px. Pozostają do porównania skróty w menu, zestaw akcji dla identycznych uprawnień, oznaczenie gałęzi i wygląd pozostałych części okna. Dostępność Regenerate title zależy od polecenia uruchamiającego sesję. Dla statycznego wiersza ADE w menu widać Open in new lane, a w aktywnej sesji CLI osobno sprawdzono Regenerate title.

## Paczki nav42

- macOS ARM64, SHA-256 `a422d947dc6fab649b9b6e554af4b77fb7e0e699df238328db0c85c3a9fc6d28`. Podpis ad hoc, kontrola ZIP i sum w `nav42-verify.log`.
- Linux ARM64, SHA-256 `dcf9641294d6643a68850de7da050430ceca6ea19cd23a32b295c3c352128a3e`. Zestaw ikon z prywatnego submodułu ma tę samą sumę w obu dystrybucjach webowych.
- Po wykonaniu migawki zmiany względem manifestu w ade i cli dotyczą tylko sposobu otwarcia panelu i pomiaru menu w pliku `sidebar-rows.e2e.ts`. Wersja z kliknięciem przekroczyła limit czasu na nav41. Próba odtwarza teraz ścieżkę klawiaturową z modyfikatorem systemowym i B, z oczekiwaniem na widoczność wiersza. Zmiana dotyczy tylko testu.

## Powtórzenie na spakowanej aplikacji

W pierwszej serii nav42 na macOS i Linuksie przeszło po 53/54 prób. Na obu platformach przy pomiarze tuż po otwarciu menu brakowało 14,92 px, dokładnie 4% z 373 px. Ostatnie polecenie było już widoczne. Test czeka teraz na końcowe położenie z tolerancją 0,5 px i sprawdza brak przewijania. Kod aplikacji i paczki nie zmieniły się między seriami. Pierwsze logi to `nav42-final.log` i `nav42-linux-test.log`. Na macOS przeszło 9/9 powtórek F2 i Shift+F10 w `nav42-edge-repeat.log` oraz 54/54 prób w `nav42-confirm.log`.

Na Linuksie w `nav42-linux-confirm.log` wszystkie próby zmiany nazwy i menu przeszły. Jeden test odłączanego terminala nie potwierdził wyniku polecenia. Po odrębnej diagnostyce ponowiono zestaw bez dodatkowego śledzenia powłoki. W `nav42-linux-check.log` przeszło 54/54 prób, w tym testy tytułu, menu i odłączanego terminala. WIN-59 pozostaje otwarty z powodu [niestabilnego wyniku](window-nav32.md#niestabilny-terminal-w-linux-arm64-nav42). Testy obejmują wybrane scenariusze, a nie całą aplikację.
