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
Data: 2026-12-23
Rewizja: jak wyżej, commity `ab4dd4de` i `14b1217a`

Test:

- `cli/tests/acp.rs`: `task_stop_ends_a_command_tree_a_subagent_and_a_workflow_and_returns_their_final_state` (macOS i Linux)
- `cli/tests/serve/mod.rs`: `task_stop_ends_a_session_and_its_command_and_keeps_its_transcript_and_worktree` (macOS i Linux)
- `cli/src/tools/bg.rs`: `kill_ends_a_shell_that_ignores_sigterm_after_two_seconds`, `kill_reaches_children_that_outlive_the_shell`, `kill_reports_a_killed_terminal_once_without_a_follow_up`
- `ade/web/e2e/serve-tasks.e2e.ts`: „TOOL-16 TaskStop ends a shell, an agent, a workflow and a session and shows each final state” i „TOOL-16 the stop button in /tasks ends a shell together with its child process” (macOS i Linux)
- `ade/web/e2e/environment-handoff.e2e.ts`: „TOOL-16: TaskStop ends a session on the other computer and leaves its transcript and worktree there” (macOS)
- `ade/web/e2e/serve-workflows.e2e.ts`: przycisk Stop workflow

Kroki: Model uruchamia w tle polecenie Bash z procesem potomnym, który co 100 ms dopisuje znak do pliku, agenta, workflow z jednym agentem i sesję StartSession w osobnym worktree. Potem wywołuje TaskStop dla każdego z nich. Test czeka sekundę i porównuje rozmiar pliku.

Wynik:

- Bash: „Killed bt-1 "Heartbeat" (SIGTERM).”. Plik przestał rosnąć, więc skończył się też proces potomny. Powłoka z `trap '' TERM` kończy się przez SIGKILL po 2 s.
- Agent: „Stopped sa-1 … stopped: 0 tool calls, 4s. SendMessage resumes it with its whole conversation.”. Po SendMessage agent odpowiedział, a jego żądanie do modelu zawierało wcześniejszą rozmowę i nową wiadomość.
- Workflow: „Stopped wf-1 (shed-count) and its agents: stopped · 0/1 agents · 2s.” z identyfikatorem do wznowienia.
- Sesja: „Stopped session … It stays saved, with its worktree and branch”. Zniknęło gniazdo serwera, transkrypcja i gałąź `worktree-gate` zostały. Drugi TaskStop zwraca „No session … runs here.”.
- Sesja `127.0.0.1:<id>`: drugi komputer to osobny `agent serve --tailnet` z własnym katalogiem domowym na tym samym Macu. Jego gniazdo zniknęło, transkrypcja i worktree zostały u niego. Symulowany był program `tailscale` (skrypt, który podaje adres i użytkownika).
- Przycisk „Stop bt-1” w `/tasks` kończy powłokę razem z procesem potomnym. Panel pokazuje „bt-1 · killed”.

Usterki znalezione i usunięte:

- Dla agenta, workflow i sesji TaskStop odpowiadał od razu, przed końcem procesu. Teraz czeka do 5 s i podaje stan końcowy albo to, że proces nadal działa.
- Sesja zatrzymywana sygnałem daje swoim poleceniom 600 ms na zakończenie. W tym czasie tura szła dalej i następne wywołanie Bash uruchamiało powłokę, która przeżywała sesję. Test sesji wykrył to przy pierwszym uruchomieniu („the stopped session's command still runs”). Po sygnale nie rusza już żadne narzędzie, a przed wyjściem agent drugi raz sprawdza listę procesów potomnych.

Nie sprawdzono: Windows. Zakończenie drzewa przez `taskkill` i pozostałe stany mają pokazać pierwszy test z listy w `cli.yml` oraz oba testy z `serve-tasks.e2e.ts` w `tauri.yml`. Test zdalnej sesji na komputerze bez drugiego adresu lokalnego się pomija.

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

Wynik prób z prawdziwymi wyszukiwarkami:

- SearXNG, „rust programming language”, 3 wyniki: odpowiedź dostawcy, trzy tytuły z adresami i `responseId`.
- SearXNG z `domainFilter: ["doc.rust-lang.org"]`: trzy wyniki, wszystkie z tej domeny.
- SearXNG z `category: "news"` i `recencyFilter: "week"`: trzy bieżące artykuły z zdnet.com i phoronix.com.
- DuckDuckGo z domeną i `recencyFilter: "year"`: trzy wyniki, wszystkie z tej domeny.
- Drugie zapytanie do DuckDuckGo dostało odmowę usługi. WebSearch zwrócił błąd „DuckDuckGo returned status 202 (rate limited or blocked).”.
- Obie usługi pod zamkniętym portem: błąd z przyczyną dla SearXNG i dla DuckDuckGo.

Wynik w oknie (atrapa SearXNG na localhost): Zapytanie miało `time_range=week`, `categories=news` i `site:example.org`. Karta `web-pears` pokazała dokładnie dwa wyniki z tej domeny, z klikalnymi adresami i menu odnośnika. Opisy nie trafiły do modelu, dopóki nie wywołał GetSearchContent z `responseId`. Po wyłączeniu usług karta podała powody obu odmów.

Limity: Piąte równoczesne wyszukiwanie jest odrzucane, także gdy gotowy wynik czeka na odbiór. Po odbiorze miejsce wraca, a odrzucone wywołania nie zużywają limitu sesji (195/200 po pięciu przyjętych). Dwieście wywołań dzielą wszystkie procesy sesji przez wspólny plik z blokadą, odnowienie to 100 na godzinę. Upływ godzin symulowano parametrem czasu.

Usterki znalezione i usunięte:

- Wyniki odrzucone przez filtr domen zużywały limit `numResults`, więc pasujących mogło nie być wcale.
- Gdy nie odpowiedział żaden dostawca, wywołanie kończyło się zwykłym tekstem. Teraz jest błędem.
- DuckDuckGo pomija `category`. Odpowiedź teraz to mówi.
- Adresy w karcie wyników były zwykłym tekstem. Teraz są odnośnikami, a treść nadal nie jest interpretowana jako Markdown.

Symulowane: Wyszukiwanie dostawcy modelu sprawdzono na przygotowanych odpowiedziach API Anthropic i Codex. Prawdziwe wymaga konta i jest płatne. Zwraca tytuły z adresami bez `responseId`, bo GetSearchContent czyta tylko wyniki lokalnego wyszukiwania i pobrane strony.
