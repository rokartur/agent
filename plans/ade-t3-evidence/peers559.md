# Wiadomości i koordynacja załogi

Wiersze: CLI-14, CLI-15

Data: 2026-12-21

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS arm64. SHA-256 programu `agent` z poprawkami ACP wynosi `9f8f83292ebb5758f8898f7b7175cc2bdb649d34cf7099b28c8f21064d2813ff`. SHA-256 pliku wykonywalnego Math559 wynosi `18decf30a005ff1990d1be430b6249c37bcfaaceb1c1ce0314e046da102b9c59`, a Draw559 po poprawieniu nazw raportów `a91579cbc5e4a4848163b1c49b299f65452b53e3464ad6595c55b7cfbad0e330`.

Test: `bun run e2e e2e/serve-peers.e2e.ts` z `ADE_APP` i `ADE_AGENT_CLI` na Studio. Osobny katalog domowy w każdej próbie, lokalny dostawca HTTP ze sterowanymi odpowiedziami. Prawdziwe procesy CLI, gniazdo ADE, ACP i okno Tauri z CEF. Dodatkowo `bun run typecheck`, Oxlint pliku testowego, `cargo test --locked -p ade-tauri -- ipc::peers:: permissions::only_local ipc::state::` (8/8 przed poprawieniem nazw raportów), a w CLI `env CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked --test acp` (124/124).

Wynik: CLI-14 przeszedł na Math559. Na Draw559 po poprawce CLI-14 i CLI-15 przeszły razem (2/2 w 14,4 s). Podczas części wcześniejszych prób przy zamykaniu CEF zadziałał limit czasu. Testy zachowują kontrolę zamknięcia procesu.

- CLI-14. Brak sesji lub tekstu kończy polecenie kodem 1 i wyświetla składnię. Nieznany cel zwraca błąd. W trakcie tury wiadomość czeka. Po jej zakończeniu odbiorca i model dostają tę wiadomość raz, z informacją, że nadawcą jest inny agent i nie może on zatwierdzać działań. Szkic pozostaje w polu edycji i nie trafia do modelu. Zwykła sesja odrzuca pytanie do koordynatora.
- CLI-15. Paleta otwiera nowego koordynatora. Błędna składnia, duplikat i nieznana zależność są odrzucane. Zlecenia czekają na odpowiedź użytkownika. Wiadomość drugiego agenta nie rozstrzyga pytania. Po decyzji najpierw rusza `api`, a dopiero po jego raporcie rusza `docs`. W oknie są oba wyniki. Indeks potwierdza dwie sesje pod właściwym rodzicem. Nazwy raportów pochodzą z zapisanych zleceń, nawet jeśli dostawca zmieni tytuły wątków.
