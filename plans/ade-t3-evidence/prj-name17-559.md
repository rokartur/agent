# Automatyczne nazwy gałęzi po pierwszej turze

Wiersze: PRJ-08

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Odniesienie T3 Code 3f4e5a2, ade/src/session.rs i ade/core/src/workspace.rs. Studio na macOS, Naming559.app z SHA-256 ade-tauri `3548fac0e59618d0a39c5341ce8434b206b49e686b46d4f4fe7965e5b3f110dc`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj21.log`, workspaces.e2e.ts. Testy Rust w namingTests559-core.log i namingTests559.log, w tym ipc::branch_naming i nazwy w workspace::tests. Zestaw web w namingWeb559.log.

Wynik: 4/4 scenariusze E2E w 19,4 s, 304 zaliczone testy rdzenia, pięć pominiętych, 807/807 Tauri, 2716/2716 web. Każdy test używał lokalnego Gita i tymczasowego HOME. W dwóch scenariuszach rolę dostawcy odgrywał izolowany proces ACP z kontrolowaną odpowiedzią.

1. Domyślne Manual zachowuje pierwotną nazwę i nie uruchamia dodatkowego modelu. Nawet przy żądaniu semantic w repozytorium agent.json samo repo nie mogło włączyć nazywania. Użytkownik może je włączyć w sekcji Worktrees. W ustawieniach opisano koszt oraz możliwość ujawnienia tekstu zadania w nazwie gałęzi.
2. Przy kolizji podgląd zgłosił zajęte t3/add-project-search i zaproponował t3/add-project-search-2. Static po pierwszej turze zastosował tę nazwę. Semantic i Custom wykonały po jednej dodatkowej turze w osobnym katalogu i zastosowały odpowiednio feat/find-projects i team/custom-name. Druga wiadomość nie zmieniła nazw i nie wywołała kolejnego generatora. Główna gałąź pozostała main.
3. Niepoprawna odpowiedź, brak bezpiecznego dostawcy i puste instrukcje własne prowadzą do lokalnej reguły Static. Obsługa dotyczy nowych lokalnych, niewysłanych gałęzi ADE bez innych sesji. Pomija prywatne rozmowy, sesje zdalne i wielorepozytoryjne układy. Nie wykonano rzeczywistych płatnych wywołań modelu ani push.
