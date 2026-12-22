# Wspólna sesja CLI i zimny start ACP

Wiersz: SES-02
Data: 2026-12-21
Rewizja: 47a0e73e, testy tej zmiany, Studio, macOS, ADE 0.1.138, Agent CLI 0.1.158
Test: `ade/web/e2e/serve.e2e.ts` (SES-02) i `ade/web/e2e/thread.e2e.ts` (CHAT-19 oraz oba przypadki SES-15)
Wynik: 4/4 na zbudowanym ADE. Po Stop kolejka czeka na Resume zgodnie z CHAT-19.

SHA-256 plików wykonywalnych na Studio

- `Browser640.app/Contents/MacOS/ade-tauri` — `f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc`
- `agent` 0.1.158 — `90f5001dd1bdd824484659b80a01b090944332bd3bc56206fe9beb9e5ab1728b`

W `ade/web` ustawiono `ADE_APP` i `ADE_AGENT_CLI` na powyższe pliki oraz `ADE_E2E_PORT=31450`. Każdy test dostał osobny HOME. Polecenie `bun x playwright test serve.e2e.ts thread.e2e.ts -g "SES-02|cold launch"`.

1. SES-02. Dostawca HTTP na localhost zleca prawdziwemu `agent serve` dopisanie wiersza do pliku. Dwa połączenia widzą to samo `permission-N`. Esc w terminalu zamyka kartę w oknie, odmowa z karty też nie tworzy pliku. Spóźniona zgoda na poprzedni identyfikator nie rozstrzyga następnej prośby. Po Allow once ten sam rozkaz ponownie wymaga decyzji. Po Allow for this session powtórzenie nie pyta. Na dysku są trzy wiersze. Po zamknięciu ADE z inną prośbą Enter w terminalu dopisuje czwarty wiersz. Każda decyzja ma jedno `resolved`. Osobny test `racing approval` przeszedł również przy dwóch równoczesnych zgodach.
2. SES-15. Proces testowy ACP czeka przed rozpoczęciem protokołu. Po wysłaniu `hold` pasek pokazuje Working. Wpis `next` czeka w kolejce. Po Stop i odblokowaniu procesu dopiero Resume uruchamia `next`, dokładnie raz. Przy braku programu albo niepotwierdzonym limicie `plan` okno pokazuje błąd, nie dodaje wiadomości użytkownika i zachowuje szkic zarówno w edytorze, jak i w indeksie.

## Limity

Wiersze: SES-02, SES-12
Data: 2026-12-21
Rewizja: 47a0e73e z lokalnymi zmianami CLI spoza tej rewizji, Studio, macOS, ADE 0.1.138, Agent CLI 0.1.142
Test: `ade/web/e2e/serve.e2e.ts`, `bun x playwright test serve.e2e.ts -g "SES-02|SES-12"` z prywatnym HOME testu oraz ADE_APP i ADE_AGENT_CLI.
Wynik: Oba scenariusze przeszły z CLI obsługującym `session_controls`. Samo 47a0e73e nie zawiera tej implementacji CLI. Serwer 0.1.158 ogłasza tylko `events` i test SES-12 jest wtedy pomijany.

- SHA-256 `Browser640.app/Contents/MacOS/ade-tauri` — `f527f9a47446e4956628e48e18225e94418f7150342bdd750d85a50a6d96cdbc`
- SHA-256 `agent` 0.1.142, zbudowanego przez `CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked` w kopii katalogu `cli` na Studio — `92091e83435d50a90f288fd7edf464b6a9b6eb03e7eef09b9692a3249f5b2916`

1. Powtórz SES-02 z tego dokumentu, w tym odpowiedź z terminala po zamknięciu okna.
2. W indeksie testowej sesji ustaw `max_mode=ask` i otwórz ponownie okno. Menu zawiera tylko Ask i Plan. Serwer odrzuca trzy błędne powitania z limitem — bez `session_controls`, bez obu wymaganych możliwości i z nieznanym trybem.
3. Podczas odpowiedzi w oknie wyślij z terminala `/permissions accept-edits`. Serwer odmawia rozszerzenia dostępu. Po zakończeniu tury ta sama komenda działa. Okno nie może już wysłać promptu i zachowuje szkic. Klient z tym samym limitem dostaje odmowę komendy `/permissions full-access`. Dostawca odebrał tylko pierwszy prompt.

## Otwarte różnice

- SES-10. Z CLI 0.1.142 testy `SES-10` i `switching model keeps context` potwierdziły odrzucenie braku `nth` lub `files`, błędnego typu i niezgodnego `expected`, powrót tekstu do edytora, oba warianty cofania oraz ochronę późniejszej edycji. Nie potwierdzono blokady przy współdzielonym worktree ani raportu dla wielu repozytoriów.
- SES-11. Na Studio w Hooks622.app z CLI 0.1.142 (`agent-ses11`) testy `Steer joins` i `SES-11` przeszły. Po końcu tury oba polecenia zwracają „The turn already ended”. Próba z dwiema kolejkami przeszła jeszcze 3/3 razy. Okno wysyła teraz `/context` już w pierwszej turze, gdy klient CLI zlecił drugą. Polecenie czeka do końca drugiej tury. Jednokrotne ponowienie dotyczy tylko jawnej odmowy przed wykonaniem. Osobny test `/goal accepts` przeszedł. Logi Studio w `/tmp/ade-622-47a0/{checkhooks,checkqueue,checkgoal}.log`.
- Pozostaje różnica w zakresie poleceń natychmiastowych. CLI określa go przez `MidTurn::Runs` i `waitCommands`, w tym `/btw` wymagane przez CMD-48 i komendy wtyczek. To więcej niż samo `/goal` wskazane w SES-11.
