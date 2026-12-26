# Stan tury w prawdziwych czytnikach ekranu

Wiersze: NAV-04, NAV-05

Data: 2026-12-26

Rewizja: pakiety testowe `e2e-app-*` z przebiegu GitHub Actions 51996880685, ze wszystkimi poprawkami opisanymi niżej. SHA-256 artefaktów: macOS `456f2832b3a288706b703398dd1c064f11f1c2f62b7dac9de0403571d0626e71`, Windows `7044b204a771fad13e089825c38e1eee0bd884157ac76d4d84e91f2e094c1fef`, Ubuntu `cae71f1d8bc36fc8ae85aa42397a25224c6ab628bf8e7539031aabfd90a99fdf`.

Test: jednorazowy test Playwright uruchamiał pakiet na runnerze GitHuba obok włączonego czytnika i zapisywał czas każdego przypadku. Wypowiedzi pochodzą z dziennika czytnika, nikt ich nie odsłuchiwał. Czasy są w UTC.

| Czytnik | System | Przebieg i zadanie |
|---|---|---|
| VoiceOver | macOS 26.7.3 (25G342), obraz macos-26-arm64 20261215.0569.1 | 52000824212, 160780444449 |
| NVDA 2026.3.3 | Windows Server 2025, 10.0.26100, obraz 20261213.340.1 | 51999383949, 160775760802 |
| Narrator 10.0.26100.34029 | jak wyżej | 51999383949, 160775760650 |
| Orca 46.1 | Ubuntu 24.04.5, obraz 20261129.29.1 | 52002674383, 160786366645 |

Wynik: każdy z czterech czytników powiedział start tury, prośbę o zgodę, koniec, błąd i koniec tury w sesji, której okno nie pokazuje. W dziennikach NVDA i Orki każdy stan pada dokładnie raz i we właściwej kolejności.

| Przypadek | VoiceOver | NVDA | Narrator | Orca |
|---|---|---|---|---|
| Kontrola: fokus na przycisku New terminal | 20:04:53.529 `New terminal button main` | 19:49:23.028 `'New terminal', 'button'` | 19:49:19.450 `New terminal, button,` | 20:20:02.796 `New terminal push button.` |
| Start tury | 20:05:05.385 `Agent working` | 19:49:32.645 `Agent working ` | 19:49:31.268 `Agent working` | 20:17:20.632 `Agent working` |
| Prośba o zgodę | 20:05:11.555 `Needs approval` | 19:49:39.242 `Needs approval ` | 19:49:40.267 `Needs approval` | 20:17:26.727 `Needs approval` |
| Koniec po kliknięciu Allow once | 20:05:18.389 `Agent done` | 19:49:46.534 `Agent done ` | 19:49:49.931 `Agent done` | 20:17:33.460 `Agent done` |
| Koniec po zgodzie klawiszem Enter, odpowiedź po 8 s | 20:05:47.188 `Agent done` | 19:50:14.375 `Agent done ` | 19:50:24.368 `Agent done` | 20:18:00.679 `Agent done` |
| Koniec po zgodzie klawiszem Enter, odpowiedź od razu, trzy razy | 20:06:08.589, 20:06:31.377, 20:06:52.850 `Agent done` | 19:50:33.859, 19:50:53.752, 19:51:13.368 `Agent done ` | 19:50:48.694, 19:51:13.085, 19:51:37.520 `Agent done` | 20:18:19.629, 20:18:38.625, 20:18:57.727 `Agent done` |
| Błąd dostawcy | 20:07:04.844 `Agent failed` | 19:51:23.693 `Agent failed ` | 19:51:49.834 `Agent failed` | 20:19:07.320 `Agent failed` |
| Koniec tury w sesji w tle, trzy razy te same słowa | 20:08:06.143, 20:08:24.821, 20:08:47.969 `Orchard report: Finished` | 19:52:17.553, 19:52:33.918, 19:52:55.332 `Orchard report: Finished` | 19:52:52.649, 19:53:16.292, 19:53:39.914 `Orchard report: Finished` | 20:20:13.002, 20:20:29.384, 20:20:50.596 `Orchard report: Finished` |

Przy Narratorze czas to chwila, w której test odczytał ostatnią wypowiedź, około 8 s po zmianie stanu.

## Co było zepsute

| Zachowanie przed poprawką | Próba | Poprawka | Test okna |
|---|---|---|---|
| Orca czytała `Working for1s`, `Working for2s` co sekundę, a `Agent done` dwa razy. VoiceOver i NVDA czytały całe wiersze rozmowy. | 51957917153, 51960833487 | Rozmowa (`role="log"`) nie jest regionem żywym. | `thread.e2e.ts`, start i koniec tury |
| Orca pomijała `Agent failed`, bo zaraz po nim szedł pilny alert z treścią błędu. | 51957917153 | Alert błędu ma `aria-live="polite"`, a każdy stan stoi w regionie co najmniej 500 ms. | `serve-events.e2e.ts`, EVT-01 i `thread.e2e.ts` |
| Po Allow once żadna kontrolka nie miała fokusu i VoiceOver nie mówił ani startu, ani końca. | 51957917153 | Fokus wraca do pola wiadomości. | `panel-keys.e2e.ts`, PKEY-02 i `question.e2e.ts`, SES-01 |
| Orca milczała o każdej sesji w tle, a VoiceOver o drugim końcu z tymi samymi słowami. | 51957917153 | Każdy komunikat to nowy element, a powtórzenie kończy się twardą spacją. | `activity.e2e.ts`, NAV-05 |
| Gdy tura kończyła się zaraz po zgodzie, region zostawał na `Needs approval`. | 51993221256, VoiceOver | Koniec liczy się także po odpowiedzi na prośbę. | `serve.e2e.ts`, NAV-04 |

Kontrola na macOS: na pakiecie z `main` 801954bf, bez poprawek, padło wszystkie 7 nowych i zmienionych testów okna. Na pakiecie z poprawkami przeszły wszystkie, a na Windowsie i Ubuntu po trzy razy (52004376388).

Powrót fokusu do pola otwierał drogę do innego błędu: Enter przytrzymany na zgodzie uruchamiał polecenie czekające w polu (51989413315). Pole pomija teraz powtórzenia klawisza, pilnuje tego `panel-keys.e2e.ts`, PKEY-02.

500 ms liczy się od narysowania tekstu. Liczone od zmiany stanu dawało w zajętym oknie 183 ms (51987889829), po poprawce od 503 do 515 ms (51993221256). Opóźnione rysowanie wymuszał test jednorazowy, stałego testu na to nie ma.

## Jak powtórzyć

- VoiceOver: `npx @guidepup/setup setup --ci`, potem `VoiceOverStarter` i co 50 ms `osascript -e 'tell application "VoiceOver" to get content of last phrase'`.
- NVDA: wersja przenośna z syntezatorem `silence`, `nvda.exe --log-level=12 --log-file=nvda.log`. Wypowiedzi to wiersze `Speaking [...]`.
- Narrator: Caps Lock+Ctrl+X przez `SendInput` kopiuje ostatnią wypowiedź do schowka.
- Orca: `dbus-run-session` pod Xvfb i openboxem, moduł `sd_dummy` w speech-dispatcherze, `orca --debug-file=orca.log`. Wypowiedzi to wiersze `SPEECH OUTPUT`. Po wczytaniu strony trzeba nacisnąć prawdziwy klawisz: `xdotool key ctrl`.

## Granice

- Klawisze Playwrighta nie docierają do Orki, więc bez `xdotool` czyta ona dalej wczytaną stronę. W 51999383949 to czytanie trafiło na usunięty element, Orca uznała, że żadne okno nie jest aktywne (`Live region source is not in active tab`), i przemilczała drugi i trzeci koniec tury w tle. Po naciśnięciu klawisza powiedziała wszystkie trzy.
- Dziennik VoiceOver zapisuje zmiany ostatniej wypowiedzi, a Narrator podaje tylko ostatnią. Żaden z nich nie pokaże tych samych słów powiedzianych dwa razy pod rząd.
- Próba na Windowsie szła na Windows Server 2025, który ma ten sam numer kompilacji co Windows 11 24H2.
