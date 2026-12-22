# Strzałka w dół z pustego pola wiadomości

Wiersze: KEY-27

Data: 2026-12-21

Rewizja: ADE 0.1.138, 31d2733e ze zmianami roboczymi. Studio, macOS, Pills559.app (SHA-256 pliku ade-tauri a02587b76439b7a511e9be4700d34103d72be50d383ade4a39a0169282ecc0d4), CLI agent (SHA-256 4b924d0f8e287963813f3c0e98f553796f18892c19343cab543dabb401a8fd0f).

Test: Punktem odniesienia były obsługa Down w cli/src/tui/input.rs, pill_tabs i agents_key w cli/src/tui/session_panels.rs oraz footer_agents i footer_workflows w cli/src/tui/footer.rs. Na Studio w ade/web uruchomiono `bun run e2e e2e/serve-tasks.e2e.ts e2e/serve-workflows.e2e.ts -g 'KEY-27|BAR-29|requires confirmation to stop|PKEY-22'` z rzeczywistym procesem agent serve i lokalnym symulatorem modelu oraz `bun run test src/composer-background src/composer-history`. Logi w /tmp/ade-622-47a0/key27/pills2.log i unit.log.

Wynik: 4/4 testy okna, 20/20 testów Vitest. TypeScript i oxlint bez błędów. Puste pole ze strzałką w dół przekazuje fokus do grup pod edytorem. Próby objęły dwie powłoki, agenta, harmonogram, sesję potomną i workflow. Lista pomija zakończone zadania, a agenta należącego do workflow nie liczy dwukrotnie. Dla pustej listy pole zachowuje fokus. Cztery strzałki zmieniają wybór między grupami, Esc oraz strzałka w górę z początku listy wracają do edytora. Enter otwiera wybraną grupę lub wskazany workflow, X zatrzymuje wybrany workflow. Strzałki nadal przywracają ostatnią wiadomość i pusty szkic. Szkic z tekstem zachowuje swoją treść. Historia serwera nie zmieniła się po nawigacji.

Zakres: Lista jest odczytywana na żądanie z prywatnych odpowiedzi /tasks i /workflows. Próby nie obejmowały systemów Windows i Linux. Lokalna aplikacja przeszła codesign -v. Chromium zapisało ostrzeżenia dotyczące uprawnień rozszerzenia piaskownicy i kategorii podpisu testowego.
