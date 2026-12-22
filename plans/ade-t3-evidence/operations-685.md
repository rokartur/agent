# Aktywność w tle i diagnostyka w paczce macOS arm64

Wiersze: OPS-04, OPS-05, OPS-10, OPS-11, CLI-09

Data: 2026-12-21

Rewizja: ADE 0.1.138, Agent CLI 0.1.142. Kopia nav51 na Studio z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami w transkrypcie, odczycie limitów, wyliczaniu oszczędności i skrótach strony Usage. Archiwum `ADE-macos-arm64.zip` ma SHA-256 `74ac354da8f6cb52e78e7c2ebb6fcaf1bad115c2f40072a6dd6c9ba466b774da`, plik wykonywalny ADE `5c74a27b5a4f5f5588f38f3c613f59a825c9418afdb7667e33d4ac7fbd5dff80`, CLI `3d9e7c4c11c4c7893a291eb26de9f633a401dbdbda11298587b0a8f68e2a7290`.

Test: Na Mac Studio w `/tmp/ade-663-ui/ade/web` wykonano `bun run e2e --workers=1` dla [aktywności w tle](../../ade/web/e2e/background.e2e.ts), [diagnostyki](../../ade/web/e2e/diagnostics.e2e.ts) i [naprawy danych](../../ade/web/e2e/doctor.e2e.ts). ADE_APP wskazywała na program z paczki. Testy miały osobne HOME, atrapę agenta i lokalny odbiornik OTLP. Do prób CLI zbudowano lokalnie Agent CLI i użyto testowych kont z odpowiedziami z localhost.

Wynik: Na Studio w `/tmp/ade-663-ui` zapisano `ops.log` (11/11), `triage-final.log` (obie próby po rozszerzeniu asercji i dodaniu przypadku bez okna), `doctor.log` (3/3), `ops-background.log` (16/16), `ops-rust.log` (140/140), `cli-tests05.log` (1121 zaliczone, 4 pominięte).

- OPS-04. W czasie tury sprawdzono obecność procesu caffeinate pod PID aplikacji, zniknięcie po wyłączeniu przełącznika, powrót po włączeniu, zakończenie po turze i brak osieroconego procesu po wyjściu.
- OPS-05. Próby z zapisanym stanem przerwanej tury obejmowały ustawienie domyślne, włączenie wznawiania i kolejne restarty. Sesje zakończone, zarchiwizowane oraz oczekujące na zgodę, odpowiedź lub sekret nie dostały promptu. Dwa przerwane wznowienia pozwoliły na kolejne, trzy je zatrzymały.
- OPS-10. Z ustawień otwarto sesję diagnostyczną z osobnym folderem i szkicem. Zweryfikowano uprawnienia plików, ścieżkę do logu w kontekście i instrukcje wymagające zgody przed zmianą i przed publikacją. Sprawdzono instrukcję dla agenta, bez wykonywania zmian ani wysyłania zgłoszenia.
- OPS-11. Bez uruchamiania okna sprawdzono odmowę dla brakującego agy. Lokalny rejestrator argumentów w katalogu ze spacją potwierdził model, tryb interaktywny i adres scenariusza z osobnego katalogu triage.
- CLI-09. W oknie testowy program w PATH potwierdził brak uruchomienia do kliknięcia, pokazanie obu wyników i kodu 1. [Integracja z rzeczywistym CLI](../../cli/tests/serve/cli.rs) zweryfikowała filtr dostawcy, komunikat o jednym błędzie na dwa konta, limity 5h i 7d, brak kont oraz nieznanego dostawcę. W paczce sprawdzono też dry-run, naprawę uszkodzonego indeksu, zachowanie kopii i odmowę naprawy przy uruchomionym oknie. Te próby nie rozstrzygają migracji SQLite z OPS-06.
