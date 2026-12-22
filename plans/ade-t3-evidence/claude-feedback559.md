# CHAT-41 · Odrzucenie z komentarzem

Na Studio podpisana Frame559.app przeszła oba scenariusze CEF w `ade/web/e2e/approval-feedback.e2e.ts` i `ade/web/e2e/child-approvals.e2e.ts` (2/2, feed41-1.log). Izolowany adapter testowy Claude ACP sprawdził puste pole, treść komentarza, adresata oraz kolejność wstrzyknięcia uwagi i odmowy. Nie powstała dodatkowa tura. Rust zaliczył 948 testów Tauri i 331 core (6 pominiętych), w tym `permission_feedback_only_targets_a_known_top_level_call_in_its_own_session`.

Zainstalowany claude-agent-acp 0.116.0 obsługuje odpowiedź przez identyfikator opcji. ADE korzysta z deklarowanego przez adapter sterowania aktywną sesją i odrzuca prośbę dopiero po przyjęciu komentarza. Działa to dla rozmowy głównej i oddzielnych sesji potomnych. Dla wewnętrznego podzadania bez własnego adresu ACP pozostaje zwykła odmowa, aby nie przekazać prywatnej uwagi innemu agentowi. Nie uruchamiano płatnej usługi Claude.

Powtórka z 2026-12-22: test przestał przechodzić, bo ADE pozwala teraz uruchomić wątek podrzędny tylko w trybie, który potwierdził rodzic, a testowy agent nie podawał trybu. Uzupełniono test, bez zmiany zabezpieczenia. Przeszedł na macOS (1/1, SHA-256 `0e3b8db9559c8893fdaa52b27e020d26d6f5bf649d516d54e19ce818d3a4fc54`) i Ubuntu (2/2, SHA-256 `7bbe7266e67ce1ba313726450c49266b880a705eb13583d3928357ca8401e5f1`).
