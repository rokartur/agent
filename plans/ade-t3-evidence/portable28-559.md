# Przekazanie rozmowy do nowej sesji

Wiersze: CMD-28

Data: 2026-12-22

Rewizja: agent 31d2733e ze zmianami roboczymi. Mac Studio, macOS, podpisana Port559.app, SHA-256 pliku ade-tauri 08185e924ff29cc057b422a871db6bf5bafd42f7abbd5ff117d1339d4e317b6d. Porównano z T3 Code 3f4e5a2, docs/user/portable-handoffs.md i packages/provider-core/src/server/handoffBudget.ts.

Test: Testy CLI serve::handoff_replaces_the_session_and_replays_its_generated_prompt_once i serve::handoff_summary_failure_keeps_the_original_session_and_messages sprawdzają wygenerowany prompt, jego jednokrotne odtworzenie i błąd HTTP 400. Po błędzie pozostają ten sam identyfikator sesji, wcześniejsza odpowiedź i pamięć dostępna w kolejnym zapytaniu.

Okno korzysta z osobnego katalogu domowego i lokalnego symulatora ACP. W e2e/portable-handoff.e2e.ts rozmowa zawiera 100 tur i ponad 200 tys. bajtów tekstu. Test porównuje zawartość bloków, które faktycznie odebrał agent. Sprawdza zachowanie pierwotnego żądania, ostatniej części odpowiedzi i bieżącej wiadomości bez ponownego kopiowania jej do historii. Osobne przypadki obejmują restart przez paletę, fork bez natywnego wznowienia, załącznik wypełniający zgłoszone okno, ponowne przepełnienie, odmowę automatycznego powtórzenia pracy po wywołaniu narzędzia i pełny tekst 130 000 bajtów UTF-8 przy nieznanym oknie. Test w thread.e2e.ts dodatkowo sprawdza zmianę agenta w kompozytorze.

Budżet historii: domyślnie 16 000 tokenów. T3CODE_CONTEXT_HANDOFF_TOKEN_CAP ma pierwszeństwo przed handoff_tokens. Zakres od 1024 do 64 000. Zgodnie z kodem T3 szacunek historii to cztery bajty na token z osobnym limitem 64 000 bajtów. Przy wyliczaniu wolnego miejsca koszt wiadomości szacowany jest ostrożnie z rozmiaru JSON, obrazu jako 8192 i innego załącznika jako 4096. Ten szacunek tekstu zmniejsza jedynie budżet historii. O przyjęciu samego tekstu decyduje dostawca.

Wynik: na Studio przeszły 2/2 przypadki CLI, 58/58 testów wybranych modułów ade-core i 3/3 testy ade-tauri obejmujące wyliczenie budżetu i zakres dostępności polecenia restartu. Logi w /tmp/ade-622-47a0/acptest559/handoff.log, portcoreB559.log i porttauriB559.log. Playwright 7/7 (16,4 s), log cmd28/port.log. TypeScript i oxlint bez błędów.

Zakres: Próba w oknie wykorzystuje ACP i symuluje odpowiedzi dostawcy. Nie używa zewnętrznych usług ani płatnych kont. Agent serve zachowuje własną obsługę /reload i /handoff. Automatyczna próba odzyskania kontekstu obejmuje pojedyncze odrzucenie przez lokalny adapter przed uruchomieniem narzędzi lub wygenerowaniem odpowiedzi.

Po zmianie zapisu wyników narzędzi na Studio ponownie przeszło 58/58 testów ade-core, w tym event::portable_history_prioritizes_the_request_and_recent_partial_output. W FocusNav559.app (SHA-256 c634be34df506627c50a32648a35e31ea23267c8cb6e76ba2a493866d2b25e31) przeszło 6/6 testów portable-handoff i 1/1 zmiany agenta w thread.e2e.ts. Logi w /tmp/ade-622-47a0/focuscore559.log, chat559/portfinal559/log i chat559/portchange559/log.
