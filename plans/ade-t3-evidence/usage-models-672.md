# Ceny modeli i filtrowanie historii

Wiersze: USE-04, USE-05

Data: 2026-12-21

Rewizja: ADE 0.1.138 na macOS arm64, baza nav51 na Studio `0f671972cccd99a23e75447e19194781da4b5e05` ze zmianami lokalnymi. SHA-256 paczki `ADE-macos-arm64.zip` to `ff10067052e801958dd044745831557ae4dbd2dc296814f425fb279c3c7dbed7`, pliku wykonywalnego `7bc1f106e083f83d254ca0f338531e1f92aa8cf068ecaab900d8304aba973212`. Sprawdzono archiwum i podpis lokalny aplikacji.

Test: W katalogu `/tmp/ade-663-ui/ade/web` na Studio uruchomiono [testy Playwright](../../ade/web/e2e/usage.e2e.ts) na Agent.app z osobnym HOME i lokalnymi dziennikami sesji. Wzorzec T3 Code `3f4e5a218213c8885d9fe10f2c4478829385e5fc` obejmuje `packages/contracts/src/usage.ts`, `apps/server/src/usage/usageAggregation.ts` i `apps/web/src/components/usage/usagePriceTable.ts`.

Wynik: W `/tmp/ade-663-ui/models-check.log` przeszły cztery próby, w tym zapis ceny i układ wąskiego okna.

- USE-04. Próba „Map to” odrzuciła alias do siebie. Po przypisaniu mystery-model do claude-opus-5-5 suma wzrosła z co najmniej 3,38 USD do 3,41 USD i przetrwała restart. Usunięcie aliasu przywróciło ostrzeżenie o braku ceny. Wpisanie czterech stawek zerowych usunęło ostrzeżenie i dało 0,00 USD w wierszu modelu.
- USE-05. Próba „filter original model IDs” przy dwóch dostawcach tego samego modelu wykluczyła jednego z nich przed mapowaniem. Zostało jedno żądanie, a w sesji cli-c i w podsumowaniu widniało 0,03 USD. Po zastąpieniu filtra nieprawidłowymi wpisami i odświeżeniu wróciły 4 sesje, 5 żądań i suma 7,41 USD.

W `models-rust.log` przeszło 56 testów modułu użycia, w tym jawnie pusta lista dozwolonych modeli. W `models-unit.log` przeszło 2625 testów frontendu, 2 pominięto. Sprawdzono również typy, zgodność interfejsu IPC, formatowanie, lint i Clippy ze wszystkimi celami oraz ostrzeżeniami jako błędami.

W pełnym przebiegu strony Zużycie przeszło 27 z 27 prób Playwright (`models-all.log`, 1,1 min).
