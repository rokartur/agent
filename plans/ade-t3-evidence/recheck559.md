# Poprawianie wyniku edycji i pomiar przeglądu

Wiersze: DOC-04

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64, SessionMenu559.app, CLI cronSuite559.

Test: bun run e2e e2e/serve-lsp.e2e.ts e2e/serve-review.e2e.ts -g 'DOC-04|eval-builder in the Diff|code-review sends the requested'. Dziennik /tmp/ade-622-47a0/chat559/docCheckB559/log.

Wynik: 3/3. W prawdziwej sesji Agent Serve lokalny serwer LSP zgłosił błąd po pierwszym zapisie. Do modelu trafił tylko nowy błąd. Drugi zapis usunął błąd językowy, ale nie przeszedł polecenia z edit-hooks.json. Trzeci zapis usunął też ten problem. Log polecenia zawierał kolejno Apple i Plum, bez dodatkowej tury użytkownika.

Polecenie /code-review odczytało REVIEW.md, sprawdziło różnice Git i obsłużyło błędną referencję. /eval-builder przesłało pełne kryteria większości, raportowania przeoczeń, szumu i oddzielenia zbioru kontrolnego. Okno wyświetliło wynik z wykrytym i przeoczonym błędem. Odpowiedzi modelu były kontrolowane. Test sprawdza mechanizm przekazywania kryteriów i wyniku, nie trafność modelu komercyjnego.
