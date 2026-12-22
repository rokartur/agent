# Opcje zależne od modelu Codex

Wiersze: CHAT-89
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, Traits559.app, SHA-256 ade-tauri daea453446c49b6cda5542510d3215b47fb693e69177834ffea044a88acbe4c3.
Test: W ade uruchomiono `cargo test --locked -p ade-core --lib -- agents::codex` w ramach testów modułów. W ade/web uruchomiono `bun run e2e e2e/codex-integration.e2e.ts -g CHAT-89`. Na Studio logi w /tmp/ade-622-47a0/traitsTests559-core.log i chat559/codexTraitsC559/log.
Wynik: W oknie wybrano Persistent, Fast i Daybreak Blue. Kontrolowany app-server otrzymał wszystkie trzy wartości w drugim turn/start. W spisie modelu nie było Daybreak Red, a okno go nie proponowało. Pierwsze dwie próby zakładały, że selektory mieszczą się na pasku. Po uwzględnieniu menu dla wąskiego widoku test przeszedł.

Test catalog_traits_are_scoped_to_the_current_model_and_sent_only_when_selected potwierdził też odrzucenie niedostępnego wyboru, zniknięcie opcji przy przejściu na model bez tych cech i brak poprzednich wartości w kolejnym żądaniu. Źródłem uprawnień jest katalog zwrócony dla bieżącego konta. Nie używano płatnego konta ani nie zmieniano uprawnień u dostawcy.
