# Wzorzec T3 Code Nightly 6517: narzędzia

Tylko do uruchamiania na Studio, z prywatnym `HOME` w `/tmp/ade-t3-6517.S7fUck/reference-data`. Opis, wyniki i ograniczenia: `plans/ade-t3-evidence/reference-6517.md`.

| Plik | Rola |
|---|---|
| `setup.sh` | HOME, git testowy, atrapa `agy`, instancja Antigravity |
| `start.sh`, `stop.sh`, `launch.zsh` | jedna kopia aplikacji (CDP 26173), zatrzymanie tylko jej |
| `acp-agent.mjs` | syntetyczny agent ACP, bez zależności |
| `lib.cjs` | CDP, rozmiar i skala, motyw, zrzuty, geometria |
| `ses01.cjs`, `states.cjs`, `bootstrap.cjs` | scenariusze |
| `explore.cjs`, `run.sh`, `push.sh`, `all.sh` | pomoc, wysyłka, pełny przebieg |
| `files.sh`, `files.config.cjs`, `files.pairs.ts`, `files.compare.cjs` | porównanie dwóch aplikacji w oddzielnych profilach na tym samym sztucznym repozytorium |

## Pliki i dokumenty

Na Studio wskaż wolny zakres portów i **nowy** krótki katalog zaczynający się od `/tmp/ade-`. Programy muszą mieć ścieżki bezwzględne. Uruchom skrypt z tego katalogu źródeł po instalacji zależności w `ade/web`. Zestaw dokumentów przyjmuje wyłącznie próbki z przypiętego commitu T3 Code, skopiowane do testowego katalogu w `/tmp/ade-…` z podkatalogami `disk-images` i `file-passwords`. Skrypt porównuje je z zapisanymi sumami SHA-256. Dane użytkownika nie są potrzebne.

```sh
bash files.sh "$FILES_RUN" "$FIRST_PORT" "$NIGHTLY_APP" "$ADE_APP" "$ADE_CLI"
bash files.sh "$DOCUMENTS_RUN" "$FIRST_PORT" "$NIGHTLY_APP" "$ADE_APP" "$ADE_CLI" "$T3_TEST_FIXTURES"
```

Dla każdej aplikacji skrypt wykonuje 72 zrzuty w przebiegu podstawowym i 84 w zestawie dokumentów, archiwów, baz danych i multimediów. Próbki EPUB z hasłem i DRM mają osobne stany. W `comparison` umieszcza obrazy obok siebie, nakładki i tabelę `measures.json` z liczbą nieidentycznych pikseli i średnim błędem bezwzględnym kanałów RGB. Sprawdza skalę, rozmiar i motyw każdej pary. Nie maskuje elementów interfejsu. Pola `referenceLoadFailed` i `appLoadFailed` oznaczają błąd pobierania. Takiej pary nie wolno uznać za potwierdzenie wyglądu dokumentu. Wynik zerowy procesu potwierdza komplet materiału do oceny, a zgodność wyglądu ocenia się osobno.

Wiersz raportu zawiera pomiar całego okna oraz obszarów `panel` i `document`. Wymiary pochodzą z drzew obu aplikacji. Jeśli ich granice się różnią, skrypt uwzględnia większy obszar obejmujący oba prostokąty. Panel obejmuje pasek kart, narzędzia, drzewo plików i podgląd. Obszar dokumentu zaczyna się na wysokości górnego końca separatora eksploratora i obejmuje całą wysokość podglądu aż do dolnej krawędzi okna. Bez otwartego dokumentu wartość `document` wynosi `null`.
