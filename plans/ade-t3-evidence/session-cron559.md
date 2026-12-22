# Harmonogram działającej sesji

Wiersze: TOOL-17

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64. CronPage559.app, SHA-256 df5a14ef2b10965332b122e6bc9df2cd0ea2d56d1569f38369d25610837055f9. CLI repoSuite559 w oknie i cronSuite559 z dodatkowym testem jednostkowym.

Test: bun run e2e e2e/serve-tasks.e2e.ts -g TOOL-17. Dziennik /tmp/ade-622-47a0/chat559/cronOrder559/log. cargo test --locked --bin agent oraz cargo test --locked --test acp w cli, dzienniki cronSuite559/window.log i acp.log.

Wynik: 2/2 w oknie. Po wywołaniu CronCreate model przez CronList zobaczył zadanie cykliczne cr-1. Ustawienia → Scheduled tasks → Session schedules odczytały ten sam identyfikator i treść. Po anulowaniu w oknie CronList zwróciło pustą listę. W drugiej próbie po zakończeniu tury jednorazowe zadanie na najbliższą minutę uruchomiło następną turę z właściwym identyfikatorem i tekstem. CronList potwierdziło usunięcie. Proces serve i zegar systemowy były rzeczywiste, odpowiedzi modelu lokalne.

Testy CLI objęły dokładny komunikat dla czterech pól, dopasowanie minut lokalnych, dni, zakresów i kroków, CronDelete i powtórne anulowanie oraz przekazanie zadań przy przeładowaniu. Przeszło 1045 testów (4 pominięte), 129 ACP, Clippy i fmt. Zadania procesu pozostają w Crons do zakończenia sesji. Niezależne trwałe automatyzacje aplikacji pozostają w osobnej sekcji, bez kopiowania zadań sesji.
