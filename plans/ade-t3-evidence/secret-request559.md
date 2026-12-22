# Karta żądania sekretu

Wiersze: CHAT-36

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. macOS ARM64, MacLna559.app, SHA-256 `0e3b8db9559c8893fdaa52b27e020d26d6f5bf649d516d54e19ce818d3a4fc54`. Ubuntu ARM64, SHA-256 `7bbe7266e67ce1ba313726450c49266b880a705eb13583d3928357ca8401e5f1`.

## Co zmieniono

Agenci ACP i Codex mają narzędzie `request_secret`. Karta nad polem wiadomości pokazuje tytuł, powód, odnośnik do strony, od jednego do ośmiu pól, „Save securely” i „Decline”. Pola są zamaskowane, z przyciskiem podglądu. Wartości trafiają do prywatnych plików (0600), usuwanych po około 24 godzinach, jeśli ADE wtedy działa, a agent dostaje tylko ich ścieżki. Jeżeli zapis się nie uda, karta zostaje otwarta. Pojedynczą wartość można podać jako odwołanie 1Password, o ile jest ono skonfigurowane.

## Testy

`ade/web/e2e/secret-request.e2e.ts` na macOS (2/2) i Ubuntu (6/6, trzy powtórzenia):

- wpisanego hasła nie ma w odpowiedzi narzędzia ani w żadnym innym pliku katalogu domowego, łącznie z profilem przeglądarki; jest tylko w pliku o prawach 0600;
- pole opcjonalne można pominąć, a pusty wymagany formularz nie daje się zapisać;
- wklejenie jednego klucza do wiadomości wypełnia kartę, ale jej nie wysyła;
- odmowa, upływ czasu i zatrzymanie tury dają agentowi różne odpowiedzi.

Ten test wykrył błąd: po zatrzymaniu tury agent dowiadywał się, że użytkownik odmówił. Dotyczyło to także [karty hooków](agent-pull-requests559.md). Teraz zatrzymanie jest zgłaszane osobno.

## Różnice względem T3 Code

- Sekret trafia zawsze do pliku. Brak jednorazowego `secretRef`, bo żadne narzędzie ADE go nie przyjmuje.
- Brak `clientRequestId` do ponawiania tej samej prośby.
- Narzędzie działa w głównych wątkach lokalnych w zaufanym projekcie. Na Windows zwraca błąd, bo ADE nie zapisuje tam prywatnych plików.
- Odczyt z 1Password sprawdzono testem jednostkowym, bez prawdziwego sejfu.
