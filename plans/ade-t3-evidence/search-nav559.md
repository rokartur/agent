# Szukanie w projekcie i zamkniętych rozmowach

Wiersze: NAV-17
Data: 2026-12-22
Rewizja: Mac Studio, macOS ARM64, podpisana SearchNav559.app, SHA-256 30da36ac39fea440abe9aa241acbc70bad0f5f5e3b3247c68fcdcce1cb0bc9f7.
Test: e2e/keys.e2e.ts z filtrem `the file search|NAV-18|NAV-09|NAV-10|quick open`, ade-core `a_search_finds_a_word` i `a_search_lists_each_line`. Logi na Studio w /tmp/ade-622-47a0/chat559/searchA559/log i /tmp/ade-622-47a0/searchcore559.log.
Wynik: 5/5 scenariuszy okna i 2/2 testy Rust. Cmd+Shift+F znalazło dopasowanie z inną wielkością liter, oznaczyło tekst elementem mark i otworzyło trzecią linię pliku z zagnieżdżonego repozytorium śledzonego jako gitlink. Plik wymieniony w .gitignore nie wystąpił w wynikach. Ta sama seria potwierdziła kolejność sesji, usuwanie zarchiwizowanej rozmowy z listy ostatnich i otwieranie po fragmencie ścieżki.

NAV-18 zamknięto później w [próbie skrótów](navigation-keys559.md). Tutaj wyszukiwanie przeszło próbę z uszkodzonym i cofniętym wpisem. Odczyt zamkniętej rozmowy nie uruchomił procesu agenta. Cmd+Shift+J przetestowano po jawnym przypisaniu. Domyślnie skrót należy do przeglądarki zgodnie z WEB-01 i T3, a wyszukiwanie sesji używa Cmd+Alt+F.
