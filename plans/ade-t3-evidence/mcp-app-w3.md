# Aplikacje MCP: kontekst wątku po restarcie i po /clear

Uzupełnia [chat559.md](chat559.md#aplikacje-mcp-serwerów-codeksa), gdzie opisano wywołania narzędzi, zapis plików i pierwszą próbę z prawdziwym Codeksem. Żądania aplikacji od Claude przez ACP są wyłączone decyzją właściciela z 2026-12-22.

## CHAT-76

Wiersz: CHAT-76
Data: 2026-12-23
Rewizja: ADE 0.1.138, commit `3be46c58` na bazie `32d7a042`. macOS 27.3 arm64, `Agent.app` w wersji debug, podpis ad hoc, `ade-tauri` SHA-256 `29621c3f200648da03b8d5b19061a6dd88dbabf8280185c94426d7c7c12751ba`.
Test: `ade/web/e2e/mcp-app-codex.e2e.ts` (oba testy, drugi z `ADE_REAL_CODEX=/opt/homebrew/bin/codex`), `ade/web/e2e/mcp-app.e2e.ts`, `what_an_app_told_the_agent_outlives_a_restart_and_a_handoff_and_ends_with_a_clear` w `ipc::state`, `a_new_agent_hears_only_what_followed_the_last_clear` w `ade-core`, `thread.test.ts`.
Wynik: Przeszło na macOS: cztery powtórzenia obu testów Codeksa z rzędu. Cały wiersz działa, razem z restartem i `/clear`.

Luka przed zmianą: kontekst aplikacji żył tylko w pamięci procesu agenta, a sesja Codeksa w oknie nie miała `/clear`. Teraz kontekst jest zdarzeniem w dzienniku wątku. Nowy proces agenta dostaje go przed pierwszą wiadomością.

| Krok | Co dostał agent |
|---|---|
| Aplikacja przekazuje „Row 2 is picked”, użytkownik wysyła wiadomość | `additionalContext` z tym tekstem, oznaczony jako niezaufany |
| Zamknięcie i ponowne otwarcie Agenta, wiadomość | `thread/resume` tego samego wątku i ten sam kontekst |
| Restart agenta z rozmową w pierwszej wiadomości | Nowy `thread/start`, wcześniejsza rozmowa i ten sam kontekst |
| `/clear`, wiadomość „Something new” | Nowy `thread/start`, sama nowa wiadomość, bez rozmowy i bez kontekstu. W wątku zostają stare wiadomości, pod nimi linia „New session” |

Ten sam test sprawdza resztę wiersza: narzędzie tylko do odczytu działa bez pytania, zmieniające po zgodzie, zapis pliku po zgodzie, a aplikacja, która opuszcza własną stronę, zostaje zatrzymana. Wiadomość do wątku i link po zgodzie oraz pełny ekran zamykany `Esc` sprawdza `mcp-app.e2e.ts`.

Drugi test używa prawdziwego `codex-cli` 0.180.0. Po restarcie agenta żądanie Codeksa do modelu zawierało „Row 2 is picked” i wcześniejszą rozmowę. Po `/clear` nie zawierało żadnego z nich.

`/clear` odmawia w prywatnym wątku, w trakcie tury, z załącznikiem i przy niepustej kolejce. Po nim wcześniejszej rozmowy nie dostaje też agent, na którego użytkownik później przełączy wątek, ani podsumowanie dla odgałęzienia. Zakres historii sprawdza test w `ade-core`; samego przełączenia agenta po `/clear` w oknie nie uruchamiano.

### Przebiegi

- `mcp-app-codex.e2e.ts`, cztery powtórzenia obu testów na tej paczce, z prawdziwym Codeksem w drugim: 8 z 8, przy obciążeniu Studia 52–76.
- `mcp-app.e2e.ts` na poprzedniej paczce tej gałęzi (`320b9ef72344f2dc11a1fe1bd425414fcb62fccc64486eb2a384e923ac06cd98`, różni się tylko `browser.rs`): 2 z 2.
- Na wcześniejszych paczkach pierwszy test kończył się czasem na watchdogu Chromium przy zamykaniu okna, w jednej serii 4 z 5 razy przy obciążeniu 27–79 ([teardown.md](teardown.md)). Sprawdzenia przed zamknięciem przechodziły.
- `cargo test -p ade-tauri` 1821, `ade-core` 569, Vitest 3036: przeszły.

### Co było symulowane

- W pierwszym teście app-server Codeksa jest skryptem. W drugim skryptami są model i serwer MCP. Kont nie używano.
- Test jest pominięty na Windows, bo app-server uruchamia skrypt POSIX.
