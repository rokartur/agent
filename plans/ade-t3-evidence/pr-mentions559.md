# Wzmianki o pull requestach w kompozytorze

Wiersze: CHAT-28

Data: 2026-12-21

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 programu ADE w Media559 wynosi `ddbdd325508a8a6b0b536448bbddcbde50dcd6e872ad26fe92dec999dc526384`, a CLI `agent` `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`.

Test: `bun run test src/composer-menu-items.test.ts src/composer-pull-request.test.ts src/composer-triggers.test.ts`, `bun run typecheck`, Oxlint zmienionych plików i `bun run e2e e2e/serve-pr-mentions.e2e.ts`. Studio, macOS arm64, Tauri z CEF, osobny katalog domowy i lokalne repozytorium Git. Test używa CLI Agent, lokalnego dostawcy HTTP i odpowiedzi programu `gh` zarejestrowanych w plikach testowych. Nie odczytuje ani nie zmienia repozytorium na GitHubie.

Wynik: 49/49 testów Vitest. Kontrola typów i lint bez błędów.

Na Media559 przeszły oba testy E2E w 29,6 s.

- Powiązane PR-y 7 i 51 pojawiły się przed 120. Lista zawierała scalony PR 7 pomimo jego braku na ostatniej stronie dostawcy. PR 51 obecny w obu źródłach pojawił się tylko raz. Wpisanie `#120` i `#pears` zawęziło wyniki odpowiednio do jednego i dwóch wierszy. Tab wstawił `#7` i dodał jeden plik `pull-request-7.md`. Żądanie odebrane przez model zawierało numer, tytuł, opis i dokładnie jedno wystąpienie dodanej linii diffu.
- W repozytorium bez zdalnego hosta po wpisaniu `#` pojawiło się wyjaśnienie bez propozycji. Escape zachował szkic. Nie wysłano dodatkowego żądania do modelu.
