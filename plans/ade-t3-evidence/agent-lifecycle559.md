# Cykl życia agentów, wykrywanie, limity i konta

Wiersze: AGT-35, AGT-36, AGT-37, AGT-41, AGT-42, AGT-43, AGT-44, AGT-45, AGT-46

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri dla IdleApp559 `bd13811438b2e7a80adbd3c9ececcaf628977dfb45aa5fcb2e1d6bb6fea40f6d`, FinishApp559 `24115863d21f3285bdb55002b12d3fa2242a976f3d97b82367fc3664f44a234d`, HibernateApp559 `adf153cc384d847d833104f29aecddc46f076933ba937ad24e79c7444643a3cc`.

Test: `cargo test --locked -p ade-core --lib -- agents:: store::tests::a_repos_agent_json_cannot_set_an_agent_command_variables_or_mcp_servers --test-threads=2` w oddzielnej kopii na Studio. Podpisana aplikacja z izolowanymi katalogami, fikcyjnymi procesami ACP i Codex, bez zdalnych kont. Playwright `bun run e2e e2e/agent-lifecycle.e2e.ts --workers=1` z filtrami poniższych prób, `e2e/providers.e2e.ts`, `e2e/provider-profile.e2e.ts`, oxlint i typecheck.

Wynik: 108 testów rdzenia zaliczonych, 4 celowo pominięte (nagrywanie lub regeneracja danych). Na Studio w sidecheck559 przeszły również testy Rust ochrony rodzica i zmiany konta bez handoffu. W oknie:

- AGT-35, AGT-37. IdleApp559 wykrył wszystkie 15 pozycji z kontrolowanej ścieżki. Automatyczny start Gemini zatrzymano podczas otwierania sesji. Po zmianie agenta w logu znalazł się identyfikator OpenCode bez spóźnionych zdarzeń Gemini. Po usunięciu pustego szkicu nie zostały procesy ani odczytywalna sesja. Testy rdzenia obejmują cztery adaptery i zamknięcie całej grupy, również gdy potomek ignoruje SIGTERM.
- AGT-36. Rdzeń zweryfikował zatrzymywanie terminala w tle i zgodność z codex-schema.json. W HibernateApp559 wszystkie 7 testów profili przeszło również z dodatkowymi nieznanymi polami zwracanymi przez app-server w thread/start, thread/resume i turn/start.
- AGT-41, AGT-46. IdleApp559 uruchomił dwie tury w osobnych katalogach kont Claude pod `~/.agents/app/accounts/Claude Code/`. Odmowa przełączenia w trakcie tury pozostawiła konto sprzed żądania również po zakończeniu. Parser środowiska powłoki logowania sprawdzono w rdzeniu. Nie uruchamiano ręcznie z Findera.
- AGT-42. Na HibernateApp559 po ustawieniu jednej minuty bezczynności ukryty agent zakończył proces, a sesja zachowała identyfikator. Następna tura użyła session/resume bez drugiego session/new. Procesy widocznego wątku, pracującego dziecka i jego rodzica pozostały aktywne. Test trwał około 1,3 min. Test Rust potwierdził domyślne 30 minut oraz ochronę rodziców i wątków pobocznych.
- AGT-44. Dwa jednoczesne wywołania statusu uruchomiły tylko jeden proces. W trakcie oczekiwania działało providers_view. Po 20 s proces został zatrzymany, auth.state był unknown i odczyt z pamięci podręcznej nie wywołał kolejnej sondy. Sprawdzono polecenie logowania urządzenia oraz wyłączenie dostawcy. Te trzy próby na IdleApp559 przeszły w 26,6 s.
- AGT-45. Najpierw potwierdzono przypisywanie limitu poprzedniego konta nowemu po zmianie bez handoffu. Po poprawce na FinishApp559 tryb ask tylko sugerował, a auto przełączył konto jednokrotnie, bez starego limitu. Sprawdzono też Wait, Stop, SwitchAgent i ponowne zgłoszenie tego samego rekordu. W `providers.e2e.ts` przeszły wszystkie 4 próby przekazania przerwanego promptu i ochrony szkicu.

Częściowo sprawdzono też AGT-40. Zadziałały argumenty, zmienne, polecenie, ochrona przed konfiguracją z repozytorium i test odczytu odwołań do sekretów na podstawionym procesie. Te pomiary nie potwierdzają domyślnego trybu ani akcentu agenta.

AGT-43. Na Closing559.app (SHA-256 ade-tauri `765bef7ae14e71a03e027e2c33b48b01d25c3b42bb7f343abe6766fdc7b6db4a`) E2E oznaczył niedokończoną turę jako aborted. Zamknięcie aktywnej sesji wysłało do procesu odpowiedź cancelled na pytanie o uprawnienia, zachowało wynik w dzienniku i poczekało na zakończenie procesu. Na IdleApp559 przeszły także 3/3 próby OPS-05 w `e2e/background.e2e.ts`, w tym domyślnie wyłączone wznawianie, pojedyncze wznowienie kwalifikującej się sesji i granica kolejnych przerwanych prób.

Start z Findera i dwa konta Codex dla AGT-41 sprawdza późniejszy przebieg: `plans/ade-t3-evidence/agent-accounts-w1.md`.
