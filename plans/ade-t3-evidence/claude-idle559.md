# Częściowa weryfikacja kompaktowania Claude

Wiersze: AGT-08

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, IdleApp559.app, SHA-256 ade-tauri `bd13811438b2e7a80adbd3c9ececcaf628977dfb45aa5fcb2e1d6bb6fea40f6d`.

Test: `bun run e2e e2e/provider-profile.e2e.ts --workers=1 --timeout=21000` i `bun run typecheck`. Tymczasowy profil aplikacji i testowy proces ACP po stdio, żadnych kont użytkowników.

Wynik: 7/7 w 25,6 s, w tym 4 próby trybów wątku z kontekstem 220 tys. tokenów, nieaktywnego ponad godzinę. Po powrocie Keep nie wysłało polecenia, Compact wysłało jedno /compact. Tylko beforeCacheExpires włączyło idleCompaction w ustawieniach przekazanych do mostka ACP. W trybie off nie było komunikatu ani automatycznego polecenia. Test profili sprawdził również progi 100 tys. i 1 mln oraz odrzucenie obu spoza zakresu.

Pozostaje otwarte: rzeczywisty moment kompaktowania zależy od obsługi godzinnej pamięci podręcznej przez mostek Claude ACP. Test sprawdzał przekazanie ustawienia, bez oczekiwania na realne wygaśnięcie. Funkcja Labs Background compaction, która przygotowuje w tle kopię kontekstu i przenosi późniejsze zmiany, wymaga odrębnej implementacji.
