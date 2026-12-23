# Aplikacje MCP: kontekst wątku po restarcie i po /clear

Uzupełnia [chat559.md](chat559.md#aplikacje-mcp-serwerów-codeksa), gdzie opisano wywołania narzędzi, zapis plików i pierwszą próbę z prawdziwym Codeksem. Żądania aplikacji od Claude przez ACP są wyłączone decyzją właściciela z 2026-12-22.

## CHAT-76

Wiersz: CHAT-76
Data: 2026-12-23, poprawki po przeglądzie 2026-12-24
Rewizja: ADE 0.1.138, commity `3be46c58` i `a0757b31` na bazie `32d7a042`. macOS 27.3 arm64, `Agent.app` w wersji debug, podpis ad hoc, `ade-tauri` SHA-256 `79b289f926fd559efd319086f6ffd2309bfe6ae3c97084960535d446a1a73ef1`.
Test: `ade/web/e2e/mcp-app-codex.e2e.ts` (oba testy, drugi z `ADE_REAL_CODEX=/opt/homebrew/bin/codex`), `ade/web/e2e/mcp-app.e2e.ts`, `what_an_app_told_the_agent_outlives_a_restart_and_a_handoff_and_ends_with_a_clear` w `ipc::state`, `an_app_from_before_a_clear_tells_the_new_agent_nothing` tamże, `a_cut_above_a_clear_continues_the_conversation_and_one_below_keeps_the_clear` w `branches::copy`, `a_new_agent_hears_only_what_followed_the_last_clear` i `a_note_an_app_repeats_changes_nothing` w `ade-core`, `thread.test.ts`.
Wynik: Przeszło na macOS: cztery powtórzenia obu testów Codeksa. Cały wiersz działa, razem z restartem i `/clear`.

Luka przed zmianą: kontekst aplikacji żył tylko w pamięci procesu agenta, a sesja Codeksa w oknie nie miała `/clear`. Teraz kontekst jest zdarzeniem w dzienniku wątku. Nowy proces agenta dostaje go przed pierwszą wiadomością.

| Krok | Co dostał agent |
|---|---|
| Aplikacja przekazuje „Row 2 is picked”, użytkownik wysyła wiadomość | `additionalContext` z tym tekstem, oznaczony jako niezaufany |
| Zamknięcie i ponowne otwarcie Agenta, wiadomość | `thread/resume` tego samego wątku i ten sam kontekst |
| Restart agenta z rozmową w pierwszej wiadomości | Nowy `thread/start`, wcześniejsza rozmowa i ten sam kontekst |
| `/clear`, wiadomość „Something new” | Nowy `thread/start`, sama nowa wiadomość, bez rozmowy i bez kontekstu. W wątku zostają stare wiadomości, pod nimi linia „New session” |
| Aplikacja sprzed `/clear`, wciąż widoczna nad linią, znów przekazuje „Row 2 is picked”, potem wiadomość „Still new” | Aplikacja dostaje błąd „The agent started anew after this app was shown and no longer hears it.”, a agent samą wiadomość |
| Odgałęzienie od ostatniej odpowiedzi nad linią, wiadomość „Go on” | Wcześniejsza rozmowa i kontekst aplikacji, bez „Something new” |

Ten sam test sprawdza resztę wiersza: narzędzie tylko do odczytu działa bez pytania, zmieniające po zgodzie, zapis pliku po zgodzie, a aplikacja, która opuszcza własną stronę, zostaje zatrzymana. Wiadomość do wątku i link po zgodzie oraz pełny ekran zamykany `Esc` sprawdza `mcp-app.e2e.ts`.

Drugi test używa prawdziwego `codex-cli` 0.180.0. Po restarcie agenta żądanie Codeksa do modelu zawierało „Row 2 is picked” i wcześniejszą rozmowę. Po `/clear` nie zawierało żadnego z nich, także gdy aplikacja sprzed `/clear` ponowiła swój tekst.

`/clear` odmawia w trakcie tury, przy niepustej kolejce zatrzymanej przyciskiem Stop i z załącznikiem. Tekst zostaje wtedy w polu, a agent nie startuje od nowa. Odmowa w prywatnym wątku wynika tylko z kodu: sprawdza ją pole wiadomości i `restart_provider` w Rust. Po `/clear` wcześniejszej rozmowy nie dostaje też agent, na którego użytkownik później przełączy wątek, ani podsumowanie dla odgałęzienia od odpowiedzi pod linią. Zakres historii sprawdza test w `ade-core`; samego przełączenia agenta po `/clear` w oknie nie uruchamiano.

### Błędy znalezione w przeglądzie

Pierwsza wersja `/clear` czyściła tylko kontekst zapisany do tej chwili. Aplikacja nad linią „New session” mogła potem znów przekazać tekst nowemu agentowi. Teraz agent słucha tylko aplikacji pokazanych po ostatnim `/clear`. T3 Code osiąga to samo, porównując numer tury.

Odgałęzienie od ostatniej odpowiedzi nad linią kopiowało też samą linię, więc jego agent nie znał rozmowy, którą pokazywało. Teraz takie odgałęzienie kończy się przed linią. Boczny czat i odgałęzienie całego wątku zachowują linię, więc ich agent zaczyna tak jak agent źródła.

Tekst, który agent już ma, nie trafia ponownie do dziennika. Każda zmiana tekstu to nadal jeden wpis, najwyżej 16 KiB.

### Przebiegi

- `mcp-app-codex.e2e.ts` w ostatecznej postaci na tej paczce, z prawdziwym Codeksem w drugim teście: 8 z 8, przy obciążeniu Studia 32–49. Wcześniejsze próby nowych kroków kończyły się błędem samego testu: nazwa przycisku „Stop” pasowała też do „You stopped after…”, a zastępczy app-server i model reagowały na tekst z przekazanej historii.
- `mcp-app.e2e.ts`, `side-chat.e2e.ts`, `side-chat-ui.e2e.ts`, `portable-handoff.e2e.ts` i `environments.e2e.ts` na tej paczce: 45 przeszło, 2 pominięte (WSL, tylko Windows).
- `cargo test`: `ade-tauri` 1823, `ade-core` 570. Clippy całego obszaru roboczego i Vitest (3036, 2 pominięte) przeszły.

### Co było symulowane

- W pierwszym teście app-server Codeksa jest skryptem. W drugim skryptami są model i serwer MCP. Kont nie używano.
- Test jest pominięty na Windows, bo app-server uruchamia skrypt POSIX.
