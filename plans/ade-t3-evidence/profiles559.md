# Karty ustawień sesji CLI w ADE

Wiersze: PKEY-09, PKEY-10, PKEY-11
Data: 2026-12-21
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Playwright sterował przez CEF podpisaną aplikacją ADE i prawdziwym procesem `agent serve` z `order559/cli/target/debug/agent` (SHA-256 `6193177ee1a24ea239b902e081d0bb2e0ff1382d450ece1cf2cd17b683d16557`). Każdy test miał osobny projekt i katalog domowy. Model HTTP odpowiedział tylko na początkową wiadomość. Operacje na ustawieniach pozostały prywatne.
Test: W katalogu `/tmp/ade-622-47a0/win559/pkey11/ade/web` wykonano `bunx playwright test e2e/{serve-profiles,serve-preferences}.e2e.ts -g 'PKEY-(09|10|11)|CMD-11 and CMD-12' --timeout 80000`. Dzienniki zapisano w `/tmp/ade-622-47a0/win559/`.
Wynik: Na podpisanej Alternate559.app (SHA-256 `4b692bf7c62cd97c01031d9125eab9fad1dcc5125ff0c74f147b05317c9e9fde`) przeszły 4/4 scenariusze w 28,3 s (`profiles-alternate.log`). Obejmowały PKEY-09, PKEY-10, PKEY-11 oraz regresję CMD-11 i CMD-12. W kopii ADE na Studio `bunx tsc --noEmit` i `bunx oxlint` dla zmienionych plików nie zgłosiły błędów.

Pierwszy przebieg na Profile559.app dał 3/4 (`profiles-first.log`). Wpisanie spacji po „Provider” uruchamiało zmianę opcji. Próba kontrolna z wklejeniem całej frazy przeszła (`profiles-control.log`). Po rozdzieleniu wyszukiwania od obsługi listy test wpisuje frazę znak po znaku i sprawdza, że ustawienie pozostało bez zmian.

## PKEY-09

Panel `/settings` wywołuje operacje po stronie hosta aktywnej sesji. Starsze CLI bez kart informacyjnych zachowują dotychczasową listę poleceń. Konfiguracja korzysta z wirtualizacji TanStack. Próby objęły zmianę Auto-compact spacją i przywrócenie przez Enter, ruch strzałkami, przeskoki o stronę, Home i End, wyszukiwanie po `/` i podczas pisania, Esc do wyczyszczenia i zamknięcia. Enter na Provider order otworzył listę, Shift+↓ przesunęło dostawcę i zapisało wynik w `settings.json`. Tab i Shift+Tab przełączyły Models i Web search. Wyszukiwanie sprawdzono również dla nieciągłego wzorca „prvdr ord”.

## PKEY-10

Strzałki i Tab przełączyły Status, Config, Usage, Stats i Skill Profiles. D i W zmieniły dzień na tydzień i odwrotnie. R przeszedł przez trzy zakresy statystyk. Po ↓ strzałki w poziomie przełączały Models i Overview, a ↑ na początku zestawienia przywróciła nawigację kart. Playwright ograniczył wysokość raportu do 32 px dla sprawdzenia PageDown i PageUp. Test porównał zawartość skopiowaną przez Ctrl+S z pełną treścią Status i przewiniętego Stats. Zastosowano schowek w pamięci, bez zapisu do schowka systemowego. Raporty używają tych samych funkcji CLI co terminal. Odczyt historii użycia działa w tle.

## PKEY-11

Enter na nowym profilu otworzył pole nazwy. Nieprawidłowa nazwa nie trafiła do pliku. Z „garden care” utworzono „garden-care”. Spacja włączyła profil. R i Esc anulowały pierwszą zmianę, kolejna zmieniła nazwę aktywnego profilu na „fruit”. W edytorze sprawdzono wybór strzałkami i filtr według źródła oraz nazwy. Enter na pear dodał repozytorium team/fruit, spacja wyłączyła pear i pozostawiła orchard. Esc wrócił do właściwego profilu. Strzałka anulowała pierwsze D, a D D usunęło profil i jego aktywację. Test weryfikuje zapis w pliku sesji.
