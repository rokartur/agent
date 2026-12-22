# Skróty nawigacji ADE

Wiersze: NAV-18, PRJ-09

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, Gateway559.app, SHA-256 `b8b3a8e9a9feb6674ef0b026bb73197afb4acf779a97797fad7baa2154fd8ba9`.

Test: Playwright na Studio, `bun run e2e e2e/workspaces.e2e.ts e2e/keys.e2e.ts e2e/keys-settings.e2e.ts -g 'NAV-18|PRJ-09|a key recorded in Settings|a command rebound'`. Log `/tmp/ade-622-47a0/chat559/navChooserC559/log`, 7/7 w 28,2 s. TypeScript i oxlint bez błędów, Vitest 2747/2747 w gatewayWeb559.log. Dodatkowe próby w [wyszukiwaniu](search-nav559.md) i [selektorach projektu](prj-pickers17-559.md).

Wynik: Przełącznik w Ustawieniach → Skróty klawiszowe włączył Cmd+Shift+J dla wyszukiwania sesji, Cmd+Shift+G dla obszaru roboczego i Cmd+Shift+B dla gałęzi. Po wyłączeniu Cmd+Shift+G ponownie otworzył listę gałęzi. Plik keybindings.json pozostał bez zmian. Test wyszukiwania pominął wpisy uszkodzone i cofnięte, a otwarcie zamkniętej rozmowy nie uruchomiło procesu agenta. Wpisany SHA otwiera listę, brakująca baza pozostaje widoczna, praca lokalna zachowuje podkatalog. Sprawdzono też wyrównanie selektorów na szerokiej karcie.

Zakres: T3 i gpui używają tych samych klawiszy do różnych celów. Domyślne pozostają skróty T3. Profil ADE jest ustawieniem urządzenia. Oba układy uwzględniają jawne reguły użytkownika i wyłączenia. Na pozostałych platformach testowano model reguł z Ctrl w Vitest.
