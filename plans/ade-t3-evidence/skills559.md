# Umiejętności w menu kompozytora

Wiersze: CMD-34

Data: 2026-12-21

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 pliku wykonywalnego Folder559 to `3139dd20a07085c122cb6a854d53c97b804496240c704655f9a859a75eec9040`, a CLI `agent` to `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`.

Test: `bun run e2e e2e/serve-skill-visibility.e2e.ts e2e/serve-controls.e2e.ts -g 'CMD-34|/skills searches'`, `bun run test src/skill-visibility.test.ts src/composer-menu-items.test.ts src/settings-page.test.tsx`, `bun run typecheck` oraz Oxlint zmienionych plików. Oddzielny katalog domowy dla każdej próby. Tauri, CEF, serwer sesji, klient CLI i zapis ustawień działają lokalnie na Studio. Odpowiedzi modelu dostarcza serwer testowy HTTP.

Wynik: 70/70 testów Vitest. Kontrola typów i lint bez błędów. Test jednostkowy sprawdza rozdzielenie dwóch hostów z identyczną ścieżką i dwóch projektów na jednym hoście, wspólne ustawienia dla wątków tego samego projektu oraz odczyt uszkodzonej wartości. Nie uruchamiano sesji na drugim fizycznym komputerze.

Wszystkie trzy scenariusze E2E przeszły na tej samej paczce. W pierwszym przebiegu przeszły 2/3. Przy pierwszeństwie projektu CEF przekroczył limit czasu zamykania okna. Powtórka `bun run e2e e2e/serve-controls.e2e.ts -g '/skills searches.*project precedence'` przeszła w całości (1/1).

- W obu wariantach `conflict_priority` panel `/skills orchard` zwrócił jeden wpis. Wyłączenie zmieniło `disabled_skills`, listę poleceń sesji i kontekst następnego żądania. Po włączeniu żądanie zawierało wyłącznie wariant wskazany przez ustawienie, a kolejny proces nadal wymagał zaufania do katalogu.
- W Ustawieniach → Narzędzia ukrycie podpowiedzi `orchard` dla projektu usunęło ją z menu `$`, pozostawiając `apple`. Po ukryciu jej także dla środowiska zdjęcie filtra projektu nie wystarczyło do przywrócenia wpisu. Wrócił po zdjęciu obydwu filtrów. Globalny przełącznik pozostał włączony, `disabled_skills` było puste, a filtrowanie nie wysłało żądania do modelu.
