# Procesy potomne i wiadomości między sesjami

Wiersze: TOOL-09, TOOL-12, TOOL-13
Data: 2026-12-22
Rewizja: 31d2733e ze zmianami roboczymi, Agent CLI 0.1.142, Studio macOS ARM64.
Test: W cli uruchomiono `cargo test --locked --test acp -- foreground_agents_respect`, `a_busy_child_receives` i `the_agent_lists_remote` oraz `cargo test --locked --bin agent`. Dzienniki w `/tmp/ade-622-47a0/movedCli559/{batchA,steerA,peer,window}.log`.
Wynik: 3/3 nowych prób z rzeczywistym serwerem sesji, procesami potomnymi i kontrolowanym API modelu. 1034 testy jednostkowe zaliczone, 4 pominięte.

- Przy współbieżności 2 dwie odpowiedzi HTTP mogły jednocześnie czekać. Trzecie dziecko wystartowało po pierwszej parze. Explore dostał wyłącznie Read i Grep. Zwykłe dziecko nie dostało Agent, StartSession, AskUserQuestion ani narzędzi sieciowych WebSearch i WebFetch. ListAgents po zakończeniu pokazał wszystkie trzy identyfikatory, opisy i stan done. Rodzic otrzymał trzy odpowiedzi.
- Przy max_running równym 1 drugi start w tle został odrzucony. ListAgents widział stan running. Wiadomość skierowana po nazwie dotarła po narzędziu dziecka. Po zakończeniu kolejna wiadomość, tym razem po identyfikatorze, wznowiła tę samą historię. Odpowiedź wróciła do rodzica.
- Odbiorca protokołu 5 na pętli zwrotnej podał dwie sesje. W wyniku były katalogi, working, idle i started by you. Pusta treść, nieznany adresat i zdalne powiadomienie o bezczynności zwróciły osobne błędy. Do odbiorcy dotarła jedna poprawna wiadomość z właściwym identyfikatorem nadawcy. Testy peers i tailnet sprawdzają też lokalne powiadomienie o bezczynności oraz podproces uruchomiony na kontrolowanym hoście. Nie używano drugiego fizycznego komputera.
- [Próba okna](child-sessions559.md) potwierdza ograniczenie trybu dostępu i blokadę kolejnej generacji.
