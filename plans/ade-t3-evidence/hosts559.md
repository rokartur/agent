# Sesje CLI i wybór hosta w ADE

Wiersze: CLI-03, CLI-04, HOST-15, HOST-17, HOST-18, HOST-19, HOST-20
Data: 2026-12-22
Rewizja: macOS ARM64 Studio, zmiany robocze 31d2733e, SHA-256 agent c787b84554db1370747108ea280d44dc857cc00a54cb8f53a79d4ba8383d1127, Frame559.app 0f236a54870505cd6c8300d1b12395fb1effd3e05a50d9a68f4bf33da7df2d69, Visual559b.app 21c498a7f2d03f3b6bc28c19add9f9e2cf6403f2491460770f5af8719626fa91.
Test: Studio /tmp/ade-622-47a0, cargo test --locked --test acp -- serve:: (connectCli559.log), cargo test --locked --bin agent -- tailnet:: service:: (hostCli559.log), cargo test --locked --test service (serviceCli559.log). W ADE cargo test -p ade-tauri --locked --bin ade-tauri z filtrem environments:: i pozostałymi pakietami w envTests559.log. W web bun run e2e e2e/serve.e2e.ts -g 'a new project session|an answer in the TUI|a terminal session opens|CHAT-64|CLI picker|DOC-07|SESO-09|racing approval|SESO-02' oraz bun run e2e e2e/environments.e2e.ts -g 'the list is two|this computer accepts|another computer is checked|host shortcut'.
Wynik: CLI 85/85, 41/41 i 6/6. Tauri 982/982. CEF 9/9 na Frame559 (chat559/hostServeA559/log) i 4/4 na Visual559b (chat559/hostEnvD559/log).

Sprawdzono odkrywanie dopiero po wyborze hosta, wznowienie z dysku, połączenie z działającą sesją, prywatny start, ścisłe dopasowanie identyfikatora i PID, odmowę dla złego katalogu i niepoprawnych argumentów. Okno i terminal współdzielą jedną decyzję. Po powrocie połączenia okno odbiera prośbę z czasu rozłączenia, bez duplikatów. Zamknięcie okna pozostawia działający serwer.

Dwa odrębne katalogi domowe używały prawdziwego sshd, agent connect i agent serve --tailnet. Tailscale i launchctl zastąpiono lokalnymi narzędziami testowymi. Sprawdzono odrzucenie obcego właściciela, wymaganie serve_tailnet, zaufanie do klucza hosta, odmowę po jego zmianie, instalację i zatrzymanie usługi. Bez zmian w sieci użytkownika. Nie zweryfikowano instalacji usługi w systemd, Windows ani WSL. CLI-06 pozostaje otwarte.

ADE sprawdza poprawność nazwy i zachowuje poprzednią wartość przy błędzie. Tryb auto w oknie wybrał preferowany host dopiero po zapisie sesji z tej ścieżki. Przy pozostałych trzech wagach wybrano lokalny komputer. Testy place obejmują awaryjny wybór często niedostępnego hosta. Samodzielne agent --on auto w CLI porównuje obciążenie na CPU, wagi ADE są ustawieniem urządzenia w aplikacji.

Po zmianie sprawdzenie i rezerwacja hosta odbywają się pod jedną blokadą. Testy wymuszają drugi start przy trwającym zadaniu, wygaśnięcie biletu po 300 sekundach, jednorazowe użycie, anulowanie, odczyt od wskazanego numeru i ukrycie odpowiedzi SSH w historii. Próby nie otwierały publicznego portu ani tunelu.
