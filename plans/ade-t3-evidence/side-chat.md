# Fork od odpowiedzi i rozmowy poboczne — oczekiwania, brzegi, dowody

Obszar: CHAT-66, CHAT-69, CHAT-70, CHAT-71, CHAT-72 i okienna część CMD-06 z `plans/ade-t3-parity.md`: fork od
wskazanej odpowiedzi w osobnym worktree, rozmowa poboczna (side chat) z kontekstem, folderem, modelem i uprawnieniami
rodzica, ścieżki `/btw` i `/side`, odniesienie do rodzica i powrót, cykl życia.
**Nie obejmuje CMD-48** (`/btw` w `agent serve` — osobne okno z anulowaniem, inny wykonawca: `serve-side-question`),
akcji w `ThreadView` (inny wykonawca; tu jest tylko kontrakt propsów) ani wpięć w `workspace`, `SessionThread`,
`main`/IPC/Cargo i menu (główny wątek).

Wzorzec: T3 Code `0.1.18-nightly.20261220.6517` (`3f4e5a218213c8885d9fe10f2c4478829385e5fc`) —
`docs/user/thread-sidebar.md` („Side chats”, „Open a thread beside the one you are in”),
`apps/web/src/components/chat/{useSideChat.ts,SideThreadPane.tsx,AssistantSelectionToolbar.tsx}`,
`packages/client-runtime/src/{sideThread.ts,unconfirmedSideChatFork.ts}`,
`apps/server/src/orchestration-v2/ThreadForkService.ts`, `packages/contracts/src/settings.ts` (`SideThreadOpenTarget`).
Wspólna logika: GPUI `ade/src/session.rs` (`fork_events`), `ade/src/main.rs` (`fork`, `fork_with`, `fork_with_summary`,
`fork_worktree`), `ade/src/ui/composer.rs` (`side_question`), testy `WinTest.{a_fork_from_a_reply_holds_the_events_up_to_it_and_none_after_in_its_own_worktree,
mod_shift_s_opens_a_side_chat_copy_in_the_right_panel_that_reports_to_none,a_btw_prompt_goes_to_a_side_chat_and_not_to_the_thread}`.
Agent HEAD `5361bbe1`, `@rokartur/ui` 6.0.1.

Pliki tej pracy (wyłącznie nowe): `ade/tauri/src/branches.rs`, `ade/tauri/src/branches/*`,
`ade/web/src/side-chat-*`, `ade/web/e2e/side-chat*.e2e.ts`, ten dokument.

## Zasady (obowiązują każdy wiersz)

1. **Źródło nigdy nie jest zmieniane.** Fork i rozmowa poboczna tylko czytają log rodzica. Żadna ścieżka błędu nie
   dopisuje rekordu, nie zmienia szkicu, tytułu, stanu tury ani worktree rodzica.
2. **Prywatność `--no-session`.** Sesja prywatna nie ma transkryptu na dysku i żadna kopia go nie tworzy: lokalna kopia
   jest odmawiana, zanim powstanie jakikolwiek plik; transkrypt sesji prywatnej nie jest też doklejany do promptu innej
   sesji (`mention_blocks`).
3. **Egzekwowanie po stronie Rust.** Strona podaje tylko id źródła, liczbę tur i (opcjonalnie) tekst ostatniego
   zachowanego promptu; treść kopii, folder, polecenie agenta, konto, limit uprawnień i ścieżka worktree są liczone w
   Rust z zapisanego stanu. Usuwanie i kaskady działają wyłącznie na sesjach oznaczonych `side`.
4. **Albo wszystko, albo nic.** Błąd przed powstaniem sesji (walidacja, podsumowanie, zgoda, worktree) nie zostawia
   wpisu w indeksie ani osieroconego logu. Błąd skryptu setup zostawia sesję z worktree i stanem `failed`, jak każda
   sesja w worktree (GIT-01), ze szkicem bez zmian.
5. **Ponowienie nie dubluje.** Id nowej sesji wybiera strona raz na próbę; powtórzenie z tym samym id po sukcesie
   kończy się „That session already exists…”, a strona otwiera istniejącą (odpowiednik `unconfirmedSideChatFork`).
6. Zgoda na skrypt setup to dokładny tekst skryptu (`worktrees::prepare`); zmiana tekstu = odmowa bez worktree.

## Model

`SessionMeta`: `forked_from` = id źródła, `side` = rozmowa poboczna (ten sam folder), `handoff = true` (pierwszy prompt
niesie historię — mechanika 16), `parent = ""` (nie raportuje do nikogo). `extra.branch = {records, turns, draft}`:
ile rekordów i promptów skopiowano oraz szkic początkowy — po tym poznaje się „nieużytą” rozmowę poboczną.
Tytuły jak w T3: `Side chat`, `<tytuł> fork`.

`turns` w kontrakcie = liczba promptów zachowanych w kopii, czyli dla odpowiedzi w wierszu `ix` liczba wierszy `user`
przed `ix` (`promptsBefore(rows, ix)`; GPUI `turns_through`). Strona nie zna `seq`, więc pozycję chroni `expected` —
tekst ostatniego zachowanego promptu, jak w `rewind_session`.

## Tabela scenariuszy

Stan: `test` = test automatyczny zapisany i zielony w izolacji na Studio; `do-integracji` = kod gotowy, wymaga wpięcia
przez główny wątek i uruchomienia na zbudowanej aplikacji; `otwarte` = nie zrobione / wymaga decyzji.

### A. Kopia zdarzeń (`branches/copy.rs`, czysta logika)

| ID | Czynność → oczekiwany wynik | Brzeg | Wiersz | Test |
|---|---|---|---|---|
| SC-01 | `copy(records, turns)` zwraca rekordy sprzed promptu nr `turns` (liczone od 0), z `seq` od 0 i zachowanym `at`. Bez `Started` (id sesji agenta, której kopia nie może wznowić), `Replay`, `Title` (tytuł źródła), `Rewind` (już zastosowany) oraz zdarzeń jednorazowych `OpenPage`, `Link`. | `turns ≥ liczba promptów` → cała rozmowa; `turns = 0` → pusto; **zdarzenia po wskazanej odpowiedzi nie trafiają do kopii** | CHAT-69, CMD-06 | `copy_*` |
| SC-02 | Rekordy wycofane przez `Rewind` nie są kopiowane ani liczone jako tury. | `Rewind` ze starym `seq` nie może wycofać niczego w kopii (znacznik jest pomijany) | CHAT-69 | `copy_skips_rewound_*` |
| SC-03 | Tura ucięta w połowie (kopia w trakcie tury rodzica) jest zamykana `TurnEnd{end_turn}`: kopia nie pokazuje pracy ani otwartej prośby o zgodę, na którą nikt nie czeka. | zamknięta tura nie dostaje drugiego `TurnEnd` | CHAT-70 | `copy_closes_*` |
| SC-04 | `expected` ≠ tekst ostatniego zachowanego promptu → „The conversation changed. Select the reply again.”, nic nie powstaje. | `expected = None` pomija kontrolę (fork całej rozmowy z paska bocznego) | CHAT-69 | `position_*` |
| SC-05 | „Użyta” = w logu jest `User` o `seq ≥ branch.records` albo szkic różni się od początkowego. | brak `extra.branch` (sesja sprzed tej zmiany) → zawsze „użyta”, nigdy nie jest kasowana | CHAT-71 | `used_*` |

### B. Fork od odpowiedzi (`branches/fork.rs`) — CHAT-69, CMD-06

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| SC-10 | `branch_fork(source, id, turns, expected, summary=false, quote, consent)` na lokalnej sesji w repozytorium: nowa sesja z kopią do wskazanej odpowiedzi, `forked_from = source`, `side = false`, `handoff = true`, tytuł `<tytuł> fork`, to samo polecenie agenta, konto i limit uprawnień; **własny worktree** od commita `HEAD` folderu źródła (`workspace_session` → `worktrees::prepare`), `cwd` = ścieżka worktree, agent startuje dopiero, gdy worktree jest gotowy. Źródło bez zmian. | niezatwierdzone zmiany zostają w folderze źródła (notka w wyniku); `quote` trafia do szkicu forka, niewysłany; szkic źródła nie jest kopiowany | `fork_*` (Rust, repo git) + e2e |
| SC-11 | Folder poza Git (także scratch): fork działa w tym samym folderze, `worktree = false`, z notką „This folder is not a Git repository, so the fork works in the same folder.” (jak GPUI `fork_worktree → None`). | — | `fork_outside_git_*` |
| SC-12 | Zgoda: `branch_options` zwraca skrypt setup do zatwierdzenia (`script`, `file`), gdy nie jest zatwierdzony w tym tekście. `consent = tekst` uruchamia go, `consent = null` tworzy worktree bez skryptu. | tekst zmieniony po pokazaniu → błąd z `prepare`, **bez worktree, bez sesji, bez logu** | e2e `a changed setup script…` |
| SC-13 | Awaria przed utworzeniem (zły ref, zajęty katalog, projekt nie sklonowany) → błąd, brak sesji i logu. Awaria skryptu setup → sesja istnieje, `setup_status = failed`, worktree zostaje, prompt odmówiony do „Continue without setup”. | log setup w `worktree_setup`, jak dla każdej sesji w worktree | e2e `a failing setup script…` |
| SC-14 | Źródło w trakcie tury → odmowa „Wait for the current turn to finish, then fork again. Nothing was created.” (CMD-06: `/clone` czeka podczas tury; T3: trwającego przebiegu nie da się rozgałęzić). | — | `fork_refuses_running_*` |
| SC-15 | Fork z podsumowaniem (`summary = true`): tura poboczna agenta źródła (`side_turn`, limit 120 s, historia do 64 000 bajtów) z prośbą jak w GPUI; log forka to jeden `Report{session: source, title: "summary of <tytuł>", text}`. | **błąd lub limit czasu → „No summary for the fork: <błąd>”, nic nie powstaje, źródło nietknięte**; agent bez tur pobocznych (TUI, `agent serve`) → opcja wyłączona z powodem | `summary_*` (czysta część) + e2e |
| SC-16 | Odmowy z powodem: źródło prywatne (zasada 2), zarchiwizowane („Unarchive the session before forking it.”), bez żadnego promptu („Nothing to fork yet. Send a message first.”), `turns = 0`, id zajęte lub niepoprawne, źródło zamknięte. | po odmowie w katalogu `sessions/` nie ma nowego pliku | `fork_refuses_*` |

### C. Rozmowa poboczna (`branches/side.rs`) — CHAT-70, CHAT-66

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| SC-20 | `branch_side_chat(source, id, quote)`: nowa sesja z kopią całej rozmowy, `side = true`, `forked_from = source`, `handoff = true`, `parent = ""`, tytuł `Side chat`, **ten sam** `cwd`, projekt, polecenie agenta, konto i `max_mode`; bez worktree i bez skryptu setup. Historia rodzica nie dostaje żadnego rekordu. | działa **w trakcie tury rodzica** i jej nie przerywa (`running` rodzica bez zmian); ucięta tura zamknięta (SC-03) | `side_*` |
| SC-21 | `/btw pytanie` i `/side pytanie` (adaptery ACP, Codex, terminal): rozmowa poboczna + prompt `pytanie` wysłany **do niej** (`send_prompt(side, …)`); rodzic nie ma tego promptu. `/btw` i `/side` bez treści otwierają pustą rozmowę poboczną. Rozpoznanie jak GPUI `side_question`: całe słowo na początku. | `/btwx`, `see /btw`, `/sidebar` to zwykły tekst; błąd wysyłki → nieużyta rozmowa jest kasowana, szkic rodzica bez zmian, „Could not send the side chat message.” | `sideQuestion*` (TS) + e2e |
| SC-22 | „Ask in side chat” (CHAT-66): `onSideChat(quote)` → rozmowa poboczna ze szkicem = cytat (`> ` przed każdą linią i pusta linia), **nic nie jest wysyłane**, szkic rodzica bez zmian. | pozycja jest dostępna dopiero, gdy worktree rodzica jest gotowy: `setup_status` ∈ {`preparing`, `failed`, `interrupted`, `missing`} → „Side chats are not ready yet. Try again in a moment.” | `side_waits_for_setup_*`, `quoteDraft*` |
| SC-23 | Odmowy jak w T3: z rozmowy pobocznej („Side chats cannot start side chats.”), z sesji podrzędnej (`parent ≠ ""`: „Subagent threads cannot start side chats.”), przed pierwszym promptem („Side chats start after the first message.”), sesja prywatna (zasada 2, wskazuje `/btw` serwera). | zwykły fork rozmowy pobocznej jest dozwolony | `side_refuses_*` |
| SC-24 | Model i uprawnienia: `branch_inherit(id)` startuje agenta rozmowy pobocznej i ustawia mu opcje `model`, `thought_level`, `mode` na wartości rodzica (z jego ostatniego `Config`/`Mode`), o ile agent je oferuje i mieszczą się w `max_mode`. | wartość nieoferowana → zostaje domyślna, notka; błąd nie usuwa rozmowy („Could not set the side chat's permission mode.”) | `inherit_*` (czysta część) + e2e |
| SC-25 | `ade::SideChat` (Mod+Shift+S) i menu `+ → Side chat` wołają `onSideChat()` bez cytatu: pusta rozmowa poboczna w prawym panelu. | — | e2e (po wpięciu) |

### D. Odniesienia i cykl życia (`branches/relations.rs`) — CHAT-71

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| SC-30 | `branch_relations(id)`: `context` = sesja źródłowa („Context from” → otwiera rodzica), `side_chats` i `forks` = sesje z `forked_from = id`. Rozmowy poboczne są na liście „Side chats” w szczegółach sesji i **nie** w głównym pasku (`branches::listed`). | źródło usunięte → `context.missing = true`, link nieaktywny | `relations_*` |
| SC-31 | Zamknięcie karty nieużytej rozmowy pobocznej ją usuwa (`branch_close` → `true`); użyta zostaje. | w trakcie tury lub przygotowania worktree nigdy nie jest usuwana; fork nigdy nie jest usuwany przez zamknięcie | `close_*` |
| SC-32 | Archiwizacja rodzica archiwizuje jego rozmowy poboczne, przywrócenie je przywraca, usunięcie rodzica je usuwa (`branch_cascade`). Zwykłe forki są niezależne i zostają. | kaskada kończy najpierw agenta dziecka; błąd jednego dziecka nie przerywa pozostałych i jest zwracany | `cascade_*` |
| SC-33 | „Add to chat”: `branch_mention(id)` zwraca wzmiankę `ade://session/<id>` dla rodzica; dostępne po pierwszej własnej wiadomości rozmowy pobocznej („Available after the first message.”). Przy wysyłce promptu rodzica `mention_blocks` dokleja transkrypt wzmiankowanej sesji (jak GPUI `@thread:<id>`). `@` w kompozytorze rodzica podpowiada jego rozmowy poboczne. | sesja prywatna i nieistniejąca są pomijane; wzmianka tej samej sesji raz | `mention_*` |
| SC-34 | „Delete side chat”: potwierdzenie `Delete side chat "<tytuł>"?` / „This permanently clears its conversation history.” → `branch_delete(id)` usuwa wpis i log, zamyka agenta. | tylko `side = true`; inne id → odmowa; błąd → „Could not delete the side chat” | `delete_*` |
| SC-35 | Karta usuniętej rozmowy pobocznej pokazuje „This side chat was deleted.” | — | `side-chat-pane` (TS) |

### E. Miejsce otwarcia (`side-chat-prefs.ts`, `side-chat-model.ts`) — CHAT-72

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| SC-40 | `sideThreadOpenTarget`: `panel` (domyślnie) albo `main`, zapis na urządzeniu, tolerancyjny odczyt, wspólny dla okien. | nieznana wartość → `panel`; nieznane pola dokumentu przetrwają zapis | `prefs_*` |
| SC-41 | `resolveOpenTarget({preference, intent, panelAvailable})`: klik → preferencja; Cmd/Ctrl+klik lub środkowy przycisk → drugie miejsce; bez panelu (widok kompaktowy) → `main`. | `openIntentOf`: `button = 1` albo `metaKey` (macOS) / `ctrlKey` (inne) | `resolveOpenTarget*` |
| SC-42 | **Zmiana ustawienia nie przenosi otwartych rozmów**: ustawienie czytane jest tylko w chwili otwarcia. | — | `prefs_do_not_move_*` + e2e |
| SC-43 | Ustawienia → Chat: wiersz „Open subagents and side chats in” z wyborem „Side panel” / „Main view”, opisem jak w T3 i przywróceniem domyślnej. | — | `side-chat-settings` (TS) |

### F. `agent serve` (`branches/served.rs`)

| ID | Czynność → oczekiwany wynik | Brzeg | Test |
|---|---|---|---|
| SC-50 | Sesja serwera: pełna kopia przez istniejące sterowanie `/clone` (panel potwierdzenia → `/clone confirm <ticket>`), okno dostaje sesję klona (`open_cli_session`) oznaczoną `forked_from`/`side`. Serwer pozostaje źródłem prawdy; lokalnie nie powstaje transkrypt. | w trakcie tury serwer odmawia (`ready_for_change`) i jego komunikat jest pokazany; odpowiedź bez wyboru `/clone confirm` → nic nie jest potwierdzane | `served_*` (czysta część) + e2e z fixture |
| SC-51 | Sesja prywatna serwera: odmowa **przed** wysłaniem sterowania — prywatne `/clone` przenosi wszystkich klientów do kopii i zamyka oryginał, więc nie jest kopią. | — | `served_refuses_private_*` |
| SC-52 | Fork od **wcześniejszej** odpowiedzi i własny worktree forka na serwerze wymagają zmiany CLI (kopia w punkcie, bez panelu, dozwolona w trakcie tury dla rozmowy pobocznej). | do czasu zmiany: odmowa z powodem, pełna kopia działa | `otwarte` — do ustalenia z głównym wątkiem |

## Dowody

Uzupełniane po uruchomieniu na Studio (sekcje `Wiersz:` niżej).
