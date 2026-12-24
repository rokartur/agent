# TaskStop i WebSearch

Wiersze: TOOL-16, TOOL-25
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `d5e2b573`, kod programu z commitów `ab4dd4de`, `cecfd18b`, `14b1217a` i `47268784`. ADE 0.1.138, Agent CLI 0.1.159.

Test: Pliki i nazwy testów są w sekcjach wierszy. Testy okna uruchomiono na podpisanej wersji debug, na Studio (macOS ARM64), poleceniem `bunx playwright test serve-tasks.e2e.ts serve-events.e2e.ts environment-handoff.e2e.ts serve-workflows.e2e.ts serve-event-details.e2e.ts push-notification.e2e.ts` z `ADE_E2E_PORT=41600`.

Wynik: 43 zaliczone, 4 pominięte (3 testy powiadomień bez obsługi macOS, 1 test Video). Wcześniejszy przebieg na nieodświeżonej paczce, zbudowanej bez zmian tej gałęzi w oknie, dał 40/47: zawiódł test TOOL-25 na braku odnośnika w karcie oraz dwa sąsiednie testy na limicie czasu zamykania CEF. Po przebudowaniu przeszły wszystkie trzy.

Paczki użyte w próbach (SHA-256):

- macOS ARM64, `Agent.app/Contents/MacOS/ade-tauri`: `70e6926428c2c052f0f57198c48c61398593ec41d7481f9f102fb53c0e7ceecd`
- macOS ARM64, `cli/target/debug/agent`: `b3438ddfdf3ac4e3c1c109f08c52aaf01e93c21dcfe31e9f331a16d8f4d15bd0`
- Linux ARM64 (Ubuntu 24.04 w kontenerze), `cli/target/debug/agent`: `1180c42ee878ef03957d02ee15da5bebb035168168d53d7b3b6303227bbf2c1e`

Symulowany był model: lokalny serwer HTTP z przygotowanymi odpowiedziami. CLI, okno, procesy, gniazda, repozytorium Git i katalog domowy na czas próby były prawdziwe.

## TOOL-16

Wiersz: TOOL-16
Data: 2026-12-23, CI dopisane 2026-12-24
Rewizja: CI `0e5d347d` i `1bd2e805`; próby na Studio jak wyżej, commity `ab4dd4de`, `14b1217a` i `43337087`

Test:

- `cli/tests/acp.rs`: `task_stop_ends_a_command_tree_a_subagent_and_a_workflow_and_returns_their_final_state` (macOS, Linux i Windows)
- `cli/tests/serve/mod.rs`: `task_stop_ends_a_session_and_its_command_and_keeps_its_transcript_and_worktree` (macOS i Linux)
- `cli/src/process.rs`: `a_zombie_is_not_alive` (Linux)
- `cli/src/serve.rs`: `esc_ends_the_wait_for_a_session_that_does_not_exit`; `cli/src/tailnet.rs`: `esc_ends_the_wait_for_another_computer_and_not_its_work`
- `cli/src/tools/bg.rs`: `kill_ends_a_shell_that_ignores_sigterm_after_two_seconds` (także przerwanie czekania klawiszem Esc), `kill_reaches_children_that_outlive_the_shell`, `kill_reports_a_killed_terminal_once_without_a_follow_up`
- `ade/web/e2e/serve-tasks.e2e.ts`: „TOOL-16 TaskStop ends a shell, an agent, a workflow and a session and shows each final state” i „TOOL-16 the stop button in /tasks ends a shell together with its child process” (macOS, Linux i Windows)
- `ade/web/e2e/environment-handoff.e2e.ts`: „TOOL-16: TaskStop ends a session on the other computer and leaves its transcript and worktree there” (macOS i Linux)
- `ade/web/e2e/serve-workflows.e2e.ts`: przycisk Stop workflow

Kroki: Model uruchamia w tle polecenie Bash z procesem potomnym, który co 100 ms dopisuje znak do pliku, agenta, workflow z jednym agentem i sesję StartSession w osobnym worktree. Potem wywołuje TaskStop dla każdego z nich. Test czeka sekundę i porównuje rozmiar pliku.

Wynik: Zaliczone na macOS, Linuksie i Windows. Po commicie `43337087` powtórzono na macOS `serve-tasks`, `serve-workflows` i `environment-handoff`: 29/29 (`ade-tauri` `d0941c6e67dbea18979a343a949cc0412bd8e2a739b0e31585bccb435662386f`, CLI `7e0b8d641db1d401a92506441f699c09bbbb1e96589e5a6e42cedb5de105cbe8`). Testy CLI na Linuksie w kontenerze bez programu init: wszystkie zaliczone (CLI `143f6075f33baaff35135e7bba6bd99bcd4f3252f1f4f2530f82a3056f39b22a`). Okno na Linuksie i Windows uruchomiło potem CI, niżej.

- Bash: „Killed bt-1 "Heartbeat" (SIGTERM).”. Plik przestał rosnąć, więc skończył się też proces potomny. Powłoka z `trap '' TERM` kończy się przez SIGKILL po 2 s.
- Agent: „Stopped sa-1 … stopped: 0 tool calls, 4s. SendMessage resumes it with its whole conversation.”. Po SendMessage agent odpowiedział, a jego żądanie do modelu zawierało wcześniejszą rozmowę i nową wiadomość.
- Workflow: „Stopped wf-1 (shed-count) and its agents: stopped · 0/1 agents · 2s.” z identyfikatorem do wznowienia.
- Sesja: „Stopped session … It stays saved, with its worktree and branch”. Zniknęło gniazdo serwera, transkrypcja i gałąź `worktree-gate` zostały. Drugi TaskStop zwraca „No session … runs here.”.
- Sesja `127.0.0.1:<id>`: drugi komputer to osobny `agent serve --tailnet` z własnym katalogiem domowym na tym samym Macu. Jego gniazdo zniknęło, transkrypcja i worktree zostały u niego. Symulowany był program `tailscale` (skrypt, który podaje adres i użytkownika).
- Przycisk „Stop bt-1” w `/tasks` kończy powłokę razem z procesem potomnym. Panel pokazuje „bt-1 · killed”.

Usterki znalezione i usunięte:

- Dla agenta, workflow i sesji TaskStop odpowiadał od razu, przed końcem procesu. Teraz czeka do 5 s i podaje stan końcowy albo to, że proces nadal działa.
- Sesja zatrzymywana sygnałem daje swoim poleceniom 600 ms na zakończenie. W tym czasie tura szła dalej i następne wywołanie Bash uruchamiało powłokę, która przeżywała sesję. Test sesji wykrył to przy pierwszym uruchomieniu („the stopped session's command still runs”). Po sygnale nie rusza już żadne narzędzie, a przed wyjściem agent drugi raz sprawdza listę procesów potomnych.
- W kontenerze, którego PID 1 nie sprząta po procesach (`docker run … sleep infinity` i `docker exec`), zakończona sesja zostaje jako zombie. TaskStop czekał wtedy 5 s i odpowiadał „Asked to stop, still running”. Test sesji w takim kontenerze (Ubuntu 24.04 ARM64) zawiódł ze starym sprawdzaniem procesu i przeszedł po poprawce. Na Linuksie zombie nie liczy się już jako działający proces.
- Esc nie przerywał czekania na sesję, a dla agenta, workflow i powłoki odpowiedź mówiła o 5 s, które nie minęły. Teraz Esc przerywa czekanie, także na inny komputer, a odpowiedź mówi, że przerwał je użytkownik. Samo zatrzymanie trwa dalej.

CI:

- Przebieg `cli.yml` 51427270678 na `0e5d347d` (`main`). Na trzech systemach `ok`: `task_stop_ends_a_command_tree_a_subagent_and_a_workflow_and_returns_their_final_state`, `kill_reports_a_killed_terminal_once_without_a_follow_up`, `esc_ends_the_wait_for_another_computer_and_not_its_work`. Na macOS i Linuksie także `task_stop_ends_a_session_and_its_command_and_keeps_its_transcript_and_worktree`, `kill_ends_a_shell_that_ignores_sigterm_after_two_seconds`, `kill_reaches_children_that_outlive_the_shell` i `esc_ends_the_wait_for_a_session_that_does_not_exit`, na Linuksie `a_zombie_is_not_alive`.
- Przebieg `tauri.yml` 51427270660 na `0e5d347d`, macOS i Linux: oba testy TOOL-16 z `serve-tasks.e2e.ts`, „TOOL-16: TaskStop ends a session on the other computer and leaves its transcript and worktree there” i testy Stop workflow z `serve-workflows.e2e.ts`.
- Przebieg `win-check` 51465713445 (kod `1bd2e805`, Windows Server 2025): oba testy TOOL-16 z `serve-tasks.e2e.ts` i cztery z `serve-workflows.e2e.ts`. Pierwszy zatrzymuje powłokę, agenta, workflow i sesję, sprawdza stan końcowy każdego z nich, ciszę procesu potomnego, transkrypcję i worktree.

Na Windows powłokę kończy obiekt zadania (`TerminateJobObject`), który zatrzymuje całe drzewo razem z procesami, których rodzic już wyszedł. `taskkill /T /F` z opisu wiersza działa, gdy obiektu zadania nie ma. Test sprawdza skutek (`Killed bt-1 "Heartbeat" (exit 1).` i ciszę procesu potomnego), a nie to, które z nich zadziałało.

Nie sprawdzono:

- `<komputer>:<id>` z Windows. Test pomija się na runnerze, bo nie znajduje tam drugiego adresu lokalnego, z którego da się połączyć z 127.0.0.1. Na macOS i Linuksie przeszedł, a kod zatrzymania jest wspólny.
- Przerwanie Esc czekania na sesję i na upartą powłokę na Windows. Testy używają `trap '' TERM`, a Windows kończy proces od razu.

## TOOL-25

Wiersz: TOOL-25
Data: 2026-12-23
Rewizja: jak wyżej, commity `cecfd18b` i `47268784`

Test:

- `cli/src/tools/web/providers.rs`: `searxng_receives_time_domain_and_category_filters`, `ddg_receives_the_time_and_domain_filters`, `auto_falls_back_from_failing_searxng_to_ddg`
- `cli/src/tools/web/mod.rs`: `a_search_no_provider_answers_is_an_error_with_the_reasons`, `a_category_duckduckgo_cannot_apply_is_named_in_the_answer`
- `cli/src/agent/tests.rs`: `a_plain_query_returns_the_linked_hits_of_the_providers_own_search`, `a_fifth_pending_search_is_refused_until_one_is_collected`, `web_search_allows_another_model_step_before_the_results_arrive`
- `cli/src/agent/search.rs`: `refill_preserves_fractions_and_never_exceeds_capacity`, `parallel_workers_share_exactly_two_hundred_calls`
- `ade/web/e2e/serve-events.e2e.ts`: „TOOL-25 WebSearch filters, lists its linked results and keeps the full reply for GetSearchContent” (macOS)

Kroki z prawdziwymi wyszukiwarkami: Na Studio uruchomiono w kontenerze SearXNG 2026.12.22+3d7dbb6a3 z włączonym formatem JSON. CLI z sumą podaną wyżej dostało od sterowanego modelu po jednym wywołaniu WebSearch na uruchomienie `agent --print`, każde na pustym katalogu domowym.

Wynik: Filtry, wyniki z adresami, `responseId` i błędy działają z prawdziwymi wyszukiwarkami i w oknie. Wyszukiwanie dostawcy modelu sprawdzono tylko na przygotowanych odpowiedziach API.

Próby z prawdziwymi wyszukiwarkami:

- SearXNG, „rust programming language”, 3 wyniki: odpowiedź dostawcy, trzy tytuły z adresami i `responseId`.
- SearXNG z `domainFilter: ["doc.rust-lang.org"]`: trzy wyniki, wszystkie z tej domeny.
- SearXNG z `category: "news"` i `recencyFilter: "week"`: trzy bieżące artykuły z zdnet.com i phoronix.com.
- DuckDuckGo z domeną i `recencyFilter: "year"`: trzy wyniki, wszystkie z tej domeny.
- Drugie zapytanie do DuckDuckGo dostało odmowę usługi. WebSearch zwrócił błąd „DuckDuckGo returned status 202 (rate limited or blocked).”.
- Obie usługi pod zamkniętym portem: błąd z przyczyną dla SearXNG i dla DuckDuckGo.

Próba w oknie (atrapa SearXNG na localhost): Zapytanie miało `time_range=week`, `categories=news` i `site:example.org`. Karta `web-pears` pokazała dokładnie dwa wyniki z tej domeny, z klikalnymi adresami i menu odnośnika. Opisy nie trafiły do modelu, dopóki nie wywołał GetSearchContent z `responseId`. Po wyłączeniu usług karta podała powody obu odmów.

Limity: Piąte równoczesne wyszukiwanie jest odrzucane, także gdy gotowy wynik czeka na odbiór. Po odbiorze miejsce wraca, a odrzucone wywołania nie zużywają limitu sesji (195/200 po pięciu przyjętych). Dwieście wywołań dzielą wszystkie procesy sesji przez wspólny plik z blokadą, odnowienie to 100 na godzinę. Upływ godzin symulowano parametrem czasu.

Usterki znalezione i usunięte:

- Wyniki odrzucone przez filtr domen zużywały limit `numResults`, więc pasujących mogło nie być wcale.
- Gdy nie odpowiedział żaden dostawca, wywołanie kończyło się zwykłym tekstem. Teraz jest błędem.
- DuckDuckGo pomija `category`. Odpowiedź teraz to mówi.
- Adresy w karcie wyników były zwykłym tekstem. Teraz są odnośnikami, a treść nadal nie jest interpretowana jako Markdown.

Symulowane: Wyszukiwanie dostawcy modelu sprawdzono na przygotowanych odpowiedziach API Anthropic i Codex. Prawdziwe wymaga konta i jest płatne. Zwraca tytuły z adresami bez `responseId`, bo GetSearchContent czyta tylko wyniki lokalnego wyszukiwania i pobrane strony.
