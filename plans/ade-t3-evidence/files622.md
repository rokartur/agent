# Pliki, edytor i podglądy w gotowej aplikacji

Wiersze: FILE-01, FILE-03, FILE-04, FILE-07, FILE-08, FILE-09, FILE-10, FILE-11, FILE-12, FILE-14

Data: 2026-12-21

Rewizja: Studio, macOS arm64, ADE 0.1.138 z 435d0867 włączonym do 47a0e73e. SHA-256 programu Browser640.app wynosi `f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc`. Agent CLI 0.1.142 z drzewa roboczego ma SHA-256 `52b6c0fbcd5cabd80f847c9a0034048a8c1943d59b2117792cb348d4958a06a4`. Baza porównania to T3 Code 0.1.18-nightly.20261220.6517. Zestaw uzupełnia [wcześniejsze porównania wyglądu i próby funkcjonalne](file-previews.md).

Test: Playwright przez CDP na aplikacji wskazanej przez ADE_APP, z oddzielnymi profilami i próbkami dokumentów Nightly w ADE_TEST_DOCUMENTS. W ade/web uruchomiono poniższe polecenia. Logi Studio znajdują się w /tmp/ade-622-47a0.

- `bun run e2e e2e/{file-links,local-preview,document-preview,pdf,file-comments,file-launchers,remote-files,file-preview,database}.e2e.ts` przeszedł 38/39 (files622.log). Test Markdown użył fill, które nie wywołało w CodeMirror zdarzenia keyup. Po zmianie na wpisywanie klawiszami sprawdzono dwa wyniki i przejście Enterem do każdego z nich (files622-find.log, 1/1).
- `bun run e2e e2e/{local-preview,file-links,document-preview}.e2e.ts -g 'the tree shows|a reply opens|OTF and WOFF|protected Word|local HTML is'` przeszedł 5/5 po wszystkich zmianach (files622-final.log). Kontrola typów, formatowania i lint również przeszły.
- `ADE_TEST_FFMPEG=/opt/homebrew/bin/ffmpeg bun run e2e e2e/local-preview.e2e.ts -g 'a short local WebM'` przeszedł 1/1 (files622-video.log).
- `bun run test src/file-` przeszedł 72/72 w 16 plikach (files622-vitest.log).
- `ADE_TEST_GS=/opt/homebrew/bin/gs bun run e2e e2e/pdf.e2e.ts -g 'a protected PDF'` przeszedł 1/1 (files622-pdf.log).
- `bun run e2e e2e/file-links.e2e.ts` przeszedł 1/1 po dodaniu kontroli kolorów i autozapisu (files622-source.log).

Wynik: Sprawdzenia obejmują działanie na macOS, bez ponownego pomiaru różnic pikselowych całych okien.

- FILE-01. Ślad Git był pusty przed otwarciem karty. Po jej otwarciu widoczne były status Untracked i okruszki dla guide/notes.md. Sprawdzono też odświeżanie, wybór edytora i wskazanie pliku w menedżerze.
- FILE-03. Przeciągnięcie do kompozytora zachowało zaznaczony tekst i dodało jedną wzmiankę bez wysłania. Link do TypeScript otworzył linię 2, kolumnę 7. Odnośnik poza projektem wymagał wskazania zgodnej nazwy i pokazał linię 1200 tylko do odczytu. Treść nie trafiła do indeksu ani dziennika.
- FILE-04. Słowo kluczowe i liczba otrzymały różne kolory. Edycja i cofnięcie zapisały się na dysku bez opuszczania edytora. Sprawdzono komentarze do zakresu linii. Zdalny zapis wymagał uprawnienia filesystem:write na hoście testowym, a duży plik wymagał wyboru Load anyway.
- FILE-07. Podgląd i źródło znalazły oba wystąpienia słowa needle niezależnie od wielkości liter. Enter przenosił zaznaczenie. Komentarz do bloku Markdown i komentarz do zmiany kodu trafiły do jednej wysyłanej recenzji.
- FILE-08. Odnośnik page.html#L2 otworzył źródło na drugim wierszu. W dwóch ramkach HTML sprawdzono usunięcie lokalnych i zdalnych odwołań do stylów, skryptów i obrazów. PDF obsłużył Cmd+F, skok na odległą stronę, zmianę skali i powrót.
- FILE-09. ZIP, PDF, DOCX i ODT pozwoliły ponowić próbę po błędnym haśle. Udane odblokowanie sprawdzono dla ZIP, PDF i DOCX. Dla ODT sprawdzono ponowny fokus i wyczyszczenie pola po błędzie. Osobne przypadki EPUB z prawami DRM i licencją LCP pokazały odmowę. W teście ZIP sprawdzono też kolor napisu Unlock w obu motywach i wymiary kontrolek. Ghostscript wygenerował wyłącznie dokument testowy.
- FILE-10. Sprawdzono ostatni z 5000 wierszy CSV, wartości i nagłówki TSV, komórki XLSX i ODS w workerze oraz wirtualizację arkusza. Próby objęły też HFS+, nieobsługiwane obrazy dysku, archiwum ZIP, dokumenty tekstowe, prezentacje i statyczny odczyt notatnika.
- FILE-11. W pliku o dwóch milionach wierszy osiągnięto ostatni wiersz oraz wyszukano wynik o indeksie 1 800 000 w widocznym obszarze. Po powrocie na początek DOM zawierał poniżej 200 wierszy. Sprawdzono załadowanie i zwolnienie TTF, OTF i WOFF, diagram Mermaid, multimedia oraz kolejność i narrację EPUB.
- FILE-12. Wybór każdego z 22 celów dla ścieżki ze spacjami i nazwą Łódź uruchomił dedykowany program testowy. Porównano argumenty dla linii 3 i kolumny 5, odmowę dla CR, LF i cudzysłowu, ponowienie przez Cmd+O i ujawnienie w menedżerze plików. Próba nie wymagała instalacji 22 IDE.
- FILE-14. Paczka wyświetliła pierwszą i drugą stronę SQLite, zmieniła tabelę, zakończyła pracę workera po zamknięciu i obsłużyła uszkodzone oraz zbyt duże dane. Testy czytnika sprawdziły zachowanie bajtów oryginału, pomijanie tabel wirtualnych i pomocniczych, rozmiary BLOB, 50 wierszy i kolumn, 1024 znaki oraz odmowę powyżej 100 tabel i 50 MiB.
