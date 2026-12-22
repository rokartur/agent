# Zdarzenia PR i zakończenie procesu w tle

Wiersze: AUTO-12, AUTO-13
Data: 2026-12-22
Rewizja: Studio macOS ARM64. ChildrenB559.app SHA-256 deded452aa1264c26b00375aceb84d29879f03d4485e04b8532621f14168f6e3. Notes559.app SHA-256 79ed03a2f4a675498ee42bdfc38b65c6af9c35f5a59e72cd6f1a0d1cd3db3b70.
Test: bun run e2e e2e/forge-watch.e2e.ts oraz bun run e2e e2e/command-wake.e2e.ts. Dzienniki /tmp/ade-622-47a0/chat559/ownerPrA559/log, chat559/notesPrA559/log, ownershipTests559.log i ownershipTests559-core.log.
Wynik: 7/7 scenariuszy obserwacji PR, 3/3 dodatkowe próby ustawień i 4/4 scenariusze PTY. Rust 1065 Tauri oraz 350 core, 6 pominiętych w core.

Dwie sesje wysłały różne commity do tej samej gałęzi prawdziwego lokalnego repozytorium bare. Obie zamówiły obserwowanie tej samej PR. Na kolejnym odczycie pozostała tylko obserwacja ostatniej sesji. Symulowana recenzja w gh trafiła wyłącznie do niej. Test Rust oddziela repozytoria, gałęzie i wątki bez zamówionej obserwacji. ADE rejestruje udane wysłanie zmian w akcjach Git sesji. Nie przypisuje poleceń wykonanych w niezależnej powłoce do rozmowy i nie włącza tam obserwacji bez zgody.

W trybie React nieudany test budzi sesję raz. Po Stop kolejny wynik nie budzi jej wcale. Ignore nie wywołuje tury, a Context przekazuje następną wiadomością opis zdarzenia oznaczony jako niezaufane dane. Sprawdzono ponowne otwarcie, archiwizację, uszkodzony plik i podrobione zdarzenie UI. Testy zegara i automatu stanu obejmują 30 dni, konflikt, scalenie, zmianę stanu kontroli i powtórzenie przy zajętej sesji. [Próby działania w tle](command-wake559.md) opisują też zachowanie po restarcie i ograniczenie kontekstu dla agent serve.
