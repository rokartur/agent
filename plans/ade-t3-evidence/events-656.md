# Zdarzenia sesji w paczce macOS arm64

Wiersze: EVT-05, EVT-06, EVT-11, EVT-13, EVT-14

Data: 2026-12-21

Rewizja: ADE 0.1.138, Agent CLI 0.1.142. Kopia nav51 na Studio z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami w transkrypcie, odczycie limitów, wyliczaniu oszczędności i skrótach strony Usage. Archiwum `ADE-macos-arm64.zip` ma SHA-256 `74ac354da8f6cb52e78e7c2ebb6fcaf1bad115c2f40072a6dd6c9ba466b774da`, plik wykonywalny ADE `5c74a27b5a4f5f5588f38f3c613f59a825c9418afdb7667e33d4ac7fbd5dff80`, CLI `3d9e7c4c11c4c7893a291eb26de9f633a401dbdbda11298587b0a8f68e2a7290`.

Test: Na Mac Studio w katalogu /tmp/ade-663-ui/ade/web uruchomiono `bun run e2e --workers=1 e2e/serve-context.e2e.ts e2e/serve.e2e.ts --grep "EVT-|/compact|Steer joins"` z ADE_APP wskazującym na zapakowany Agent.app, osobnymi HOME, rzeczywistym CLI i lokalnym serwerem odpowiedzi modelu.

Wynik: Wszystkie sześć prób zaliczono. Log na Studio w `/tmp/ade-663-ui/event-all.log`. [Scenariusze](../../ade/web/e2e/serve.e2e.ts) uzupełniają [testy kontraktu CLI](cli-contracts.md#evt-06).

- EVT-06. Podczas pracy narzędzia wysłano wiadomość przez Steer. Sprawdzono jej położenie po wyniku narzędzia w żądaniu do modelu oraz kolejność wiadomości w oknie. Queue rozpoczęło kolejną turę, a spóźniona próba sterowania zachowała szkic.
- EVT-13. Po pierwszym prompcie „Record the orchard.” sprawdzono nazwę `project｜Shared window` w tytule terminala, rekordzie `session_info` w JSONL oraz odpowiedzi `cli_sessions`. Wiersz tej samej sesji na pasku bocznym pokazał temat „Shared window”.

- EVT-05. Po jednorazowej zgodzie testowy proces odczytał plik z sadu. Po rozwinięciu aktywności sprawdzono wiersz „sa-1 Harvest report”, stan „done”, jedno wywołanie, czas w sekundach, 200 tokenów wejścia, 20 wyjścia i 0 z cache.
- EVT-11. [Test kompakcji](../../ade/web/e2e/serve-context.e2e.ts) sprawdził pustą sesję oraz żądanie złożone w trakcie tury. Dwie linie streszczenia pojawiły się w transkrypcie, licznik przeszedł z 10% na 0% do następnego pomiaru. Sprawdzono zapis w dzienniku i treść następnego żądania po restarcie, w tym zachowanie ostatnich wiadomości. Test jednostkowy strumienia sprawdził również koszt po zmianie rozmiaru okna kontekstu.
- EVT-14. Lokalny model recenzenta zezwolił na dopisanie jednego wiersza do receipt.txt i odrzucił utworzenie extra.txt. Obie decyzje i powody znalazły się w aktywności tury. Sprawdzono pliki na dysku i powód odmowy w kolejnym żądaniu do modelu.
