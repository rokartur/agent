# Zadania, cele sesji i webhooki

Wiersze: AUTO-05, AUTO-06, AUTO-07, AUTO-08
Data: 2026-12-22
Rewizja: Studio macOS ARM64, drzewo robocze 31d2733e, AutomationApp559 SHA-256 ade-tauri 53644ba8cef2e2db1c7010490d30733d9a1532091000834b8753c011c029c69e.
Test: cargo test -p ade-tauri --locked --bin ade-tauri -- automations:: oraz testy ade-core policy:: w większym zestawie. W ade/web uruchomiono Vitest i bun run e2e e2e/automations.e2e.ts. Dzienniki Studio /tmp/ade-622-47a0/autocheck559.log, autocheck559-core.log, autoweb559.log i chat559/autoC559/log.
Wynik: 491/491 Tauri, 187 zaliczonych core (4 pominięte), 2707/2707 Vitest oraz 3/3 E2E z testowym agentem. Harmonogram badano z kontrolowanym zegarem, a listener na 127.0.0.1.

- AUTO-05. W oknie utworzono zadanie na poniedziałek, wykonano je ręcznie, otwarto sesję, wstrzymano i wznowiono zadanie, edytowano prompt i usunięto wpis. Testy schedule i engine sprawdzają strefę czasu, jednorazowe i powtarzalne terminy. Po 18 pominiętych terminach ruszyła jedna sesja. Powtórne otwarcie magazynu w tej samej minucie nie uruchomiło drugiej.
- AUTO-06. W engine_tests sprawdzono cele new_thread, continue, fresh_session, kolejkę, sterowanie w czasie tury, oczekiwanie na zwolnienie sesji, przeniesienie cichej sesji do Settled, usuwanie zadań po usunięciu sesji i wskazówkę po archiwizacji. Testy session_host rozróżniają turę nową, sterowaną i oczekującą.
- AUTO-07. Próby webhook::tests obejmują wartości JSON i formularza, nagłówki, zapytanie, cały obiekt żądania, brakujące wartości oraz neutralizację komend i znaczników zamknięcia w ramce danych. W oknie potwierdzono treść dostawy i redakcję nagłówka autoryzacji.
- AUTO-08. Testy obejmują HMAC surowego żądania, błędny podpis, filtry, deduplikację (7 dni), łączenie żądań, ograniczenie do 60/min i odpowiedź 429. W oknie sprawdzono wyłączone Run now, Deliveries i wygaśnięcie adresu po rotacji. Test managed_webhook_denial_blocks_saved_listener_new_requests_and_pending_launches otwiera ponownie zapisany stan z wyłączonym webhookTasks. Listener pozostaje wyłączony, żądanie dostaje 403, a oczekujący przebieg nie uruchamia sesji. Zniesienie blokady przywraca preferencję urządzenia.
