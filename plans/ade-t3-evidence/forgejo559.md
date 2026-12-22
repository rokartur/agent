# Obserwacja PR przez agenta i obsługa Forgejo

Wiersze: FORGE-12, FORGE-14 (częściowo)

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, ReqWatch559.app, SHA-256 pliku ade-tauri b9df7a59609ab848f629867cbbbb50331fd2c96f65d4cb6a11798904230cfdf7. Punkt odniesienia T3 Code 3f4e5a2, pullRequestReads.graphql i mcp/toolkits/pullRequests/tools.ts.

Test: bun run e2e e2e/forge-watch.e2e.ts e2e/cli-mcp-launch.e2e.ts. Na Studio w /tmp/ade-622-47a0 zachowano chat559/fjWatchD559/log, reqCheck559.log oraz reqCheck559-core.log.

Wynik: 12/12 w podpisanej aplikacji, 1215 wybranych testów Tauri i 360 rdzenia (6 pominiętych w rdzeniu). Próby korzystały z oddzielnych katalogów domowych, prawdziwego Git, procesu MCP i kontrolowanych odpowiedzi gh, gt i adaptera ACP.

- W zaufanej sesji narzędzia watch_pull_request i unwatch_pull_request dodały obserwację, rozpoznały ponowienie i usunęły obserwację bez odpięcia PR. Odrzucono obcy wątek, inne repozytorium i ponowne żądanie po cofnięciu zaufania.
- Wymagany test może zakończyć się powodzeniem przed opcjonalnym. Późniejszy błąd opcjonalnego testu wybudził sesję osobno. Odpowiedź dotycząca innego commita nie zgłosiła wyjścia z kolejki. Przy niepełnym odczycie dodatkowym pozostaje zbiorczy wynik gh.
- Dla Forgejo sprawdzono odczyt na hoście z remote, najnowszy stan każdego zadania, zmianę interwału z 30 na 120 sekund oraz zakończenie obserwacji po scaleniu i usunięciu gałęzi. Testy Rust sprawdzają też konflikt, zamknięcie, limit dziesięciu kolejnych wybudzeń komentarzem, osiem błędów odczytu i przerwanie po zmianie stanu sesji.
- Odczyt listy i szczegółów zgłoszenia Forgejo nie obejmuje edycji ani Azure DevOps. Nie wykonano próby z działającą usługą Forgejo. Nie potwierdzono zdalnego kierowania między środowiskami ani trybu oczekiwania until z T3. Częściowe wyniki pozostają poza końcowym odbiorem.
