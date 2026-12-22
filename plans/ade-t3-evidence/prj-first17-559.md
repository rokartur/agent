# Pierwsza wiadomość po przeniesieniu agenta

Wiersze: PRJ-13

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. Studio, Policy559.app SHA-256 ade-tauri `faee0cdb0761d1adf5ac61842a73b715052adc2bfeff4cd1c3e44e48e11e4af1`.

Test: Playwright ade/web/e2e/workspaces.e2e.ts PRJ-13, 4/4 zaliczone w /tmp/ade-622-47a0/diff17/pj32.log, sprawdzenie typów tc13.log.

Wynik: Start bez agenta, wcześniej uruchomiony agent, start zablokowany przed połączeniem i wybór innego agenta przed wysłaniem. W każdym przypadku projekt z defaultThreadEnvMode ustawionym na worktree miał tylko jeden checkout przed wysłaniem. Wysłanie pierwszej wiadomości zachowało identyfikator i katalog projektu. Test wstrzymał setup w nowym katalogu, odblokował spóźniony start w starym i potwierdził jego zamknięcie. Niezależny proces zapisał nazwę uruchomionej komendy oraz katalog roboczy. Po drugiej wiadomości były dwa checkouty i dokładnie dwie wiadomości w tym samym wątku.

Użyto rzeczywistego Git i procesu testowego ACP zamiast płatnego modelu. Jawny wybór checkoutu przez workspace_session pozostał osobną operacją. Testy wykonywały polecenia przez IPC okna na macOS.

Dodatkowo na tej samej paczce przeszedł 1/1 test Playwright ade/web/e2e/serve-worktrees.e2e.ts PRJ-13, diff17/pj33.log. Po rozgrzaniu prawdziwego procesu agent serve dla pierwotnego katalogu pierwszy prompt wywołał jedno żądanie do lokalnego modelu HTTP. Dziennik CLI sesji docelowej zawierał ścieżkę nowego checkoutu, prompt i odpowiedź. SHA-256 CLI `e5743d66da2c475820fe4c1c4f69dd2ee497bd077671dd409e706b0ef5b46573`.
