# Wyszukiwanie i pobieranie treści

Wiersze: TOOL-25, TOOL-26
Data: 2026-12-22
Rewizja: Studio macOS ARM64, roboczy Agent 0.1.142, SHA-256 d691bfa72f5d24d2d7603d8da940be18fac3cf656fa2380ba2865a8e56c13ec5.
Test: W cli wykonano cargo build -j 2 --locked i cargo test -j 2 --locked --bin agent -- --test-threads=4. Dzienniki Studio /tmp/ade-622-47a0/webtools559/build.log i window.log.
Wynik: 1024 zaliczone, 4 pominięte. Testy korzystają z lokalnego serwera HTTP, kontrolowanych odpowiedzi dostawców i lokalnego repozytorium Git. Nie wykonywano płatnego wyszukiwania.

- TOOL-25. web_search_allows_another_model_step_before_the_results_arrive sprawdza zapytanie do SearXNG z domeną, zakresem tygodnia i kategorią news w dwóch trybach obsługi narzędzi. Odpowiedź wraca raz, a GetSearchContent odczytuje opis po responseId. Na Studio nie ustawiono SEARXNG_URL. Testy providers sprawdzają odpowiedzi, powtórzone adresy, niedostępność SearXNG, przejście na DuckDuckGo i błąd dostawcy. Testy api obejmują odpowiedzi natywne i cytowania. Zgodnie z cli/docs/tools.md limit sesji to cztery oczekujące wywołania. web_search_slots_are_shared_until_collected_and_fetch_rules_are_scoped sprawdza odmowę piątego i odzyskanie miejsc po odebraniu wyników. Limit płatnych zapytań Anthropic dotyczy osobno każdego żądania.
- TOOL-26. Ten sam test potwierdza w trybie Ask zgodę tylko dla pasującego adresu z reguły WebFetch. check_permission_asks_once_per_grant_and_a_closed_reply_denies sprawdza pytanie bez reguły. Testy web::fetch i web::github potwierdzają treść HTML w trybie raw, linki w czytelnym tekście po przekierowaniu, błędy HTTP i DNS, stronicowanie, płytki checkout gałęzi i commitu, ponowne użycie kopii oraz jej wymianę po forceClone. Marker pozostaje przy odczycie z cache i znika po wymuszonym pobraniu.
