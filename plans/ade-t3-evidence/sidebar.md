# Pasek boczny: sesje, projekty, grupy, półki, przeciąganie, menu i gesty jak w T3 Code

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc` (MIT), `apps/web/src/components/Sidebar.tsx`, `Sidebar.logic.ts`, `Sidebar.snooze.ts`, `Sidebar.drag.ts`, `Sidebar.pointer.ts`, `threadActionMenu.logic.ts`, `sidebar/SidebarThreadRow.tsx`, `SidebarDraftBlock.tsx`, `SidebarListMarkers.tsx`, `SidebarProjectFolderHeader.tsx`, `SidebarProjectScopeMenu.tsx`, `SidebarEnvironmentFilter.tsx`, `SidebarThreadGroup.tsx`, `SidebarThreadUndoNotice.tsx`, `SidebarFolderDrop.tsx`, `sidebarRowLayout.ts`. Zrzuty wzorca na Studio: `/tmp/ade-t3-6517.S7fUck/reference-{home,scratch}-*.png`, `reference-data/shots/*.png`.
- **Biblioteki:** `@tanstack/react-virtual` `3.14.34` (`@tanstack/virtual-core` `3.20.0`), `@tanstack/react-hotkeys` `1.0.1` (komendy wątku przez `sidebar-commands.ts`, klawisze u właściciela `keys.ts`/`workspace.tsx`), `@rokartur/ui` `6.0.1` (menu, popover, hover-card, dialog).
- **Pliki:** [sidebar.tsx](../../ade/web/src/sidebar.tsx), [sidebar-model.ts](../../ade/web/src/sidebar-model.ts), [sidebar-list.tsx](../../ade/web/src/sidebar-list.tsx), [sidebar-row.tsx](../../ade/web/src/sidebar-row.tsx), [sidebar-menu.tsx](../../ade/web/src/sidebar-menu.tsx), [sidebar-filters.tsx](../../ade/web/src/sidebar-filters.tsx), [sidebar-dialogs.tsx](../../ade/web/src/sidebar-dialogs.tsx), [sidebar-settings.tsx](../../ade/web/src/sidebar-settings.tsx), [sidebar-prefs.ts](../../ade/web/src/sidebar-prefs.ts), [sidebar-ipc.ts](../../ade/web/src/sidebar-ipc.ts), [sidebar-commands.ts](../../ade/web/src/sidebar-commands.ts), [sidebar.css](../../ade/web/src/sidebar.css), [sidebar_views.rs](../../ade/tauri/src/sidebar_views.rs); testy [sidebar.test.tsx](../../ade/web/src/sidebar.test.tsx), [sidebar-model.test.ts](../../ade/web/src/sidebar-model.test.ts), [sidebar-list.test.tsx](../../ade/web/src/sidebar-list.test.tsx), [sidebar-row.test.tsx](../../ade/web/src/sidebar-row.test.tsx), [sidebar-dialogs.test.tsx](../../ade/web/src/sidebar-dialogs.test.tsx), [sidebar-settings.test.tsx](../../ade/web/src/sidebar-settings.test.tsx), [sidebar-t3.e2e.ts](../../ade/web/e2e/sidebar-t3.e2e.ts); zgodność z istniejącymi [sidebar.e2e.ts](../../ade/web/e2e/sidebar.e2e.ts), `navigation.e2e.ts`, `projects.e2e.ts`, `thread.e2e.ts`, `window.e2e.ts`.
- **Data i rewizja:** 2026-12-20, drzewo robocze na `5361bbe1` (bez commitów, zgodnie z poleceniem). W tabeli: „WT@5361bbe1”.

## Decyzje

1. **Dwa tryby listy.** Domyślnie lista uwagi T3: szkice na górze, Pinned, Active, potem spacer i półki Working, Snoozed, Settled (zwinięte, stan per urządzenie). „Group by project” z ADE zostaje osobnym trybem (lista `by_project` z ade-core, foldery projektów z menu projektu); przycisk przeszedł z nagłówka do `.sidebar-extra`, a miejsce filtra listy w nagłówku zajmuje zakres projektów T3 (`Project scope`). Labs „Boring sidebar” T3 to preferencja `boringSidebarEnabled` i używa tej samej listy core.
2. **Stan paska w sesji.** Settle, snooze, wake, grupa, auto-settle, odrzucenie szkicu i kolejność trafiają do `SessionMeta` przez `sidebar_views_update` (zwraca poprzedni stan do Cofnij). Bez zarejestrowanych komend (starszy backend) zmiany sekcji idą przez `file_sessions`/`restore_sessions` ADE, a auto-settle i odrzucanie szkiców są wyłączone, żeby nic nie zginęło.
3. **Cofnij w stopce.** Komunikat `role="status"` zastępuje odstęp w stopce, jak `SidebarThreadUndoNotice` T3 obok nawigacji: „Settled,”, „Archived 3,”, przycisk Undo, 5 s. `thread.undo` działa przez `runSidebarCommand`.
4. **Ochrona przy pierwszym auto-settle.** Pierwsze uruchomienie na urządzeniu zapisuje `sidebarAutoSettleSince`; wątki bezczynne od dawna liczą 7 dni od tej chwili, a nie od ostatniej tury. Inaczej aktualizacja zamknęłaby od razu całą listę użytkownika (i seedowane sesje E2E z `updated: 1..4`).
5. **Odrzucenie szkicu.** Szkic bez tytułu: `discardedAt` ukrywa go od razu, sesja z załącznikami jest kasowana po 5 s bez Cofnij. Niewysłany szkic tytułowanego wątku: `save_draft(id, "", [])`, Cofnij przywraca tekst i ścieżki. Szkic w otwartym wątku czyści kompozytor (zdarzenie `ade:discard-draft`).
6. **Nowa sesja bez otwartego wątku (WIN-27).** „New thread” bez otwartego wątku przy istniejących projektach otwiera `NewSessionProjectMenu` (onboarding); wybór startuje sesję w projekcie, „No project” w osobnym folderze scratch, Esc niczego nie tworzy. Bez wątku i bez projektów przycisk jest wyłączony (ekran powitalny ma „Start without a project”).

## Tabela wierszy

Stany: **do sprawdzenia** (zrobione, testy jednostkowe zielone, czeka na przebieg w zbudowanej aplikacji i porównanie z zrzutami 6517), **zablokowane** (dokładna przyczyna w kolumnie Braki), **wyłączone ze względu na T3 Connect** (z uzasadnieniem). Żaden wiersz nie jest jeszcze **zweryfikowany**: E2E paczki CEF i `cargo test` czekają na zgodę koordynatora.

| Wiersz | Data | Rewizja | Wynik | Test \| porównanie | Braki |
|---|---|---|---|---|---|
| BAR-01 | 2026-12-20 | WT@5361bbe1 | poza zakresem | `navigation.e2e.ts` (Toggle main sidebar) zgodny | `mod+b` i przeniesienie przycisków na górny pasek: `keys.ts`, `window-controls.tsx`, `workspace.tsx` (koordynator). |
| BAR-02 | 2026-12-20 | WT@5361bbe1 | poza zakresem | „Resize Sidebar” zachowany (`ResizeRail`) | Chowanie poniżej minimum i uchwyt przy lewej krawędzi: `window-controls.tsx`/`navigation.ts`. |
| BAR-03 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | Terminal i `keys.ts`. |
| BAR-04 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` („Project scope”); E2E `sidebar-t3.e2e.ts` „the project scope lists one project's threads until All projects (BAR-04)” (nieuruchomiony) | Wybór per urządzenie (`sidebarProjectScope`), Shift-klik/Shift+Enter wiele projektów, pin i ustawienia w opcji. Brak: porównanie wizualne popovera z zrzutem 6517. |
| BAR-05 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`toggleEnvironment`, `scopeRows`) | Filtr pokazuje się przy więcej niż jednej maszynie (`SessionView.host`); ukrycie ostatniej maszyny wybranego projektu zapamiętuje zakres i przywraca go. Brak: ADE ma dziś jedną maszynę na listę, więc w aplikacji widać tylko „Local”. |
| BAR-06 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.e2e.ts` test 2 (chipy Agent/Status, liczności 3 i 1) zgodny z nową listą; `sidebar.test.tsx` (Search threads, Filters) | Pusty wynik: „No matching sessions”; „Clear filters” jest w pasku chipów, nie w stanie pustym. |
| BAR-07 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (projectMenu pin/unpin) | Pin/Unpin projektu w menu folderu i w zakresie projektów (`set_project`). Brak: projekt na wielu maszynach (zależność od zdalnych hostów). |
| BAR-08 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | Archiwizacja projektu: Ustawienia → Projekty (nie moje pliki). |
| BAR-09 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (projectMenu hide/show), przełącznik „Show hidden projects” | Ukryty projekt dalej przyjmuje sesje (core). |
| BAR-10 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.test.tsx` (BAR-10, `ProjectMark`), `sidebar-model.test.ts` (`projectMonogram`: CD, AT, T3, 東) | Monogram, emoji, obraz z `projectIcons`. Brak: okno wyboru ikony i favicon (`ProjectIconPickerDialog`) w Ustawieniach → Projekty, nie moje pliki. |
| BAR-11 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Preferencje `sidebarProjectGroupingMode`/`Overrides` są czytane i zachowane, ale łączenie repozytoriów między środowiskami wymaga wielu hostów na jednej liście; ADE listuje jedną maszynę. |
| BAR-12 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`threadOrder`) | Sortowanie wątków `updated_at`/`created_at` działa. Brak: ręczna kolejność folderów przeciąganiem (`manual`) i jej trwałość. |
| BAR-13 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | brak testu automatycznego | Upuszczenie folderu z systemu poza wierszem: `onDragDropEvent` Tauri → `add_project`; plik odrzucany komunikatem `Could not add "<nazwa>": it is not a folder.` Brak: Playwright nie wyśle natywnego upuszczenia do CEF; trzeba sprawdzić ręcznie w paczce. |
| BAR-14 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`newThreadIntent`, WIN-27); E2E „New thread with no thread open asks for the project; Escape starts nothing (WIN-27)” (nieuruchomiony) | `mod+n` i Shift-klik: skróty koordynatora; TitleBar i `ade::NewSession` w `workspace.tsx` dalej tworzą sesję bez menu. |
| BAR-15 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | `chat.newLocal`: skróty i `workspace.tsx`. |
| BAR-16 | 2026-12-20 | WT@5361bbe1 | poza zakresem | `sidebar.e2e.ts` test 5 (`getByTitle("New session")`) zgodny | Folder scratch tworzy core; skrót u koordynatora. |
| BAR-17 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | Menu tytułu sesji. |
| BAR-18 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (threadMenu Organize → Turn into project) | `sidebar_views_turn_into_project` (`git init`, przeniesienie sesji folderu). Brak: `cargo test` (zgoda). |
| BAR-19 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | „Sleep project” nie było w menu projektu paska ADE; funkcja poza moimi plikami. |
| BAR-20 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` (szkic „New session” raz, pod podglądem), `sidebar-row.test.tsx` (BAR-20, BAR-22), `navigation.e2e.ts` test 3 zgodny | Szkic po wysłaniu przechodzi do wątków (core: tytuł niepusty). |
| BAR-21 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`draftMenu`: Copy nieaktywne bez ścieżki i gałęzi) | — |
| BAR-22 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.test.tsx`; E2E „a discarded draft waits out its Undo, then its session is deleted” (nieuruchomiony) | Brak: przy tytułowanym wątku pliki załączników odrzuconego szkicu zostają na dysku (`save_draft` nie kasuje blobów). |
| BAR-23 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` (BAR-23, BAR-27); E2E „Pin from the context menu…” (nieuruchomiony) | `thread.pin` jako `runSidebarCommand`; klawisz `mod+shift+p` u koordynatora. |
| BAR-24 | 2026-12-20 | WT@5361bbe1 | wyłączone ze względu na T3 Connect (część) | `sidebar-model.test.ts` (`dropIntent` reorder) | Przestawianie w Pinned/Active (`drop_session`) działa lokalnie. Synchronizacja kolejności między urządzeniami idzie w T3 przez serwer zdalny i Connect; ADE nie łączy urządzeń. |
| BAR-25 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-dialogs.test.tsx` (BAR-25, BAR-40, BAR-42), `sidebar-settings.test.tsx` | Potwierdzenie domyślnie wyłączone jak w T3; Cofnij przywraca sekcję i pozycję przez `sidebar_views_restore`. |
| BAR-26 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.test.tsx` (BAR-26) | Glify wiersza; dzwonek (`bell.tsx`) nie jest moim plikiem. Brak: porównanie wizualne. |
| BAR-27 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx`, `sidebar-list.test.tsx`, `sidebar.e2e.ts` test 1 („Group by project”, wiersz b widoczny) | Zwinięcie półek w `sidebarShelves` per urządzenie. Brak: styl karty `PullRequest` z `Settings.sidebar_card`. |
| BAR-28 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`dropIntent`: własne miejsce → brak zapisu) | — |
| BAR-29 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` (wątek pracujący pod zwiniętym Working, `thread.e2e.ts`) | Grupa zatrzymuje wątki w grupie (`sectionOf`). |
| BAR-30 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | E2E „Settle files a thread under the Settled shelf and Undo brings it back (BAR-30, BAR-33)” (nieuruchomiony), `sidebar-model.test.ts` (sections) | Wiadomość do zakończonego wątku otwiera go ponownie po stronie paska (`reopened`). Do zrobienia u koordynatora: `send_prompt` w `thread.rs` także czyści `settledAt`, gdy pasek nie jest zamontowany. |
| BAR-31 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Zamykanie bezczynnych terminali i skrypty `stopOnSettle`/`runOnSettle` wymagają terminali i skryptów projektu (`terminal.rs`, ustawienia projektu), nie moje pliki. Settle zatrzymuje dziś tylko obserwację PR (`forge::stop_watches`). |
| BAR-32 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`settleRange`), `sidebar-list.test.tsx` (`data-sweeping`) | Esc anuluje gest (`useSweep`). |
| BAR-33 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.e2e.ts` test 1 (Undo w `role=status` przywraca trzy sesje) zgodny; E2E BAR-30 | Kolejka offline „Pending / Waiting to sync”: wyłączone ze względu na T3 Connect (ADE nie ma zdalnego serwera). |
| BAR-34 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`autoSettleCandidates`, ochrona pierwszego uruchomienia) | — |
| BAR-35 | 2026-12-20 | WT@5361bbe1 | zablokowane (część) | `sidebar-model.test.ts` (ochrona otwartego PR) | Ochrona sesji z otwartym PR działa. Auto-settle po scaleniu/zamknięciu PR wymaga zdarzeń stanu PR z `forge.rs`, nie moje pliki. |
| BAR-36 | 2026-12-20 | WT@5361bbe1 | zablokowane (część) | `sidebar-model.test.ts` (`autoSettle: "never"` wyklucza) | Pozycja w menu tytułu sesji jest poza moimi plikami. |
| BAR-37 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-settings.test.tsx` (BAR-37), `sidebar-model.test.ts` (`validateSnoozePresets`); E2E „the clock snoozes a thread…” (nieuruchomiony) | — |
| BAR-38 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-dialogs.test.tsx` (BAR-38), `sidebar-model.test.ts` (`customSnoozeUntil`) | — |
| BAR-39 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (wcześniejsze wybudzenie przy needs_you/failed po uśpieniu) | Wybudzenie trwa, dopóki pasek jest zamontowany (efekt `storing`). |
| BAR-40 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.e2e.ts` test 1 zgodny; menu blokuje Archive w trakcie tury | — |
| BAR-41 | 2026-12-20 | WT@5361bbe1 | zablokowane (część) | przełącznik „Show archived”, Unarchive w menu | Wiersz zarchiwizowany jest tylko do odczytu na pasku. Odrzucanie wiadomości od agentów i zadań w backendzie: nie moje pliki. |
| BAR-42 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-dialogs.test.tsx` (potwierdzenie usunięcia) | `sidebar_views_delete` najpierw zatrzymuje sesję (`Sessions::forget`). Brak: `cargo test`. |
| BAR-43 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Bezpieczne usunięcie worktree przed usunięciem sesji wymaga `worktrees`/`workspace.rs`; dziś worktree zostaje na dysku. |
| BAR-44 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | E2E „the arrow keys walk the rows and Enter opens one (BAR-44)” (nieuruchomiony), `sidebar-model.test.ts` (`moveFocus`) | Brak: po przejściu wiersza na zwiniętą półkę fokus nie zostaje na wierszu. |
| BAR-45 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | E2E „a double click renames a thread in place, and Escape keeps the old title (BAR-45)” (nieuruchomiony) | F2 i podwójne kliknięcie. |
| BAR-46 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.tsx` (ContextMenu/Shift+F10 kotwiczy menu przy wierszu) | Brak testu automatycznego. |
| BAR-47 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | ADE nie ma generatora tytułów dla istniejącej sesji; pozycja ukryta (`supportsTitleRegeneration: false`). |
| BAR-48 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (threadMenu: Mark unread niedostępne w trakcie tury) | `thread.toggleRead` przez `runSidebarCommand`. |
| BAR-49 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (Copy: brak gałęzi = nieaktywne) | Link `agent://threads/<id>`. |
| BAR-50 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (Organize, Hand off) | „Continue on another machine” pokazuje się po przekazaniu `handOff` z `workspace.tsx`; ustawienia projektu po `openProjectSettings` (inaczej strona Projects). |
| BAR-51 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.e2e.ts` test 1 („3 selected”, archive-selected, Undo) zgodny | Pin/Settle/Archive/Mark read na zaznaczeniu; zaznaczenie zostaje przy błędzie zapisu. |
| BAR-52 | 2026-12-20 | WT@5361bbe1 | wyłączone ze względu na T3 Connect | `readOnly` wyłącza akcje zmieniające | Klient tylko do odczytu to w T3 zdalny klient bez zakresu operate (przez Connect); ADE nie ma takiego klienta. |
| BAR-53 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-dialogs.test.tsx` (BAR-53) | `sidebar_views_move` odmawia w trakcie tury, dla zdalnej sesji i dla worktree innego repozytorium. Brak: `cargo test`. |
| BAR-54 | 2026-12-20 | WT@5361bbe1 | poza zakresem | — | Baner brakującego katalogu jest w czacie. |
| BAR-55 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` (BAR-55), `sidebar-row.test.tsx`, `sidebar-list.test.tsx` | Przełączenie z palety (`action:toggle-boring-sidebar`) u koordynatora. |
| BAR-56 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-settings.test.tsx` (BAR-56) | — |
| BAR-57 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` („a drop on a row of another folder asks to move the thread there”) | Brak: przestawianie folderów przy Manual. |
| BAR-58 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-dialogs.test.tsx` (BAR-58, BAR-59), `sidebar-settings.test.tsx` | Wyłączenie Labs ukrywa grupy bez kasowania przypisań. |
| BAR-59 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.test.tsx` (BAR-58, BAR-59), `sidebar-model.test.ts` (`groupMenu`, `groupUrgency`) | Pusta nazwa odrzucona w `GroupDialog`. |
| BAR-60 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-model.test.ts` (`dropIntent` group, `groupMenu`) | Brak: dziedziczenie wybudzenia przy dodaniu do całkiem odłożonej grupy. |
| BAR-61 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Automatyczne dołączanie forków wymaga przypisania grupy przy tworzeniu sesji w backendzie (`fork`, subagenci). |
| BAR-62 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-settings.test.tsx` (BAR-62) | — |
| BAR-63 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-row.test.tsx` (BAR-26, BAR-63), `sidebar-list.test.tsx` (karta wokół wątku, nie szkicu) | `session_card` dopiero po otwarciu karty, cache 30 s. Brak: ostatnia odpowiedź na karcie (tylko podgląd szkicu). |
| BAR-64 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar-list.tsx` (pliki odrzucane na wierszu zarchiwizowanym) | Na otwarty wątek pliki idą do kompozytora zdarzeniem `ade:attach-files` (integracja). |
| BAR-65 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Układ linii wiersza (`sidebarRowLayout`) jest zachowany w preferencjach, ale bez edytora w Ustawieniach → Wygląd (nie moje pliki) i bez `t3_theme_set`. |
| BAR-66 | 2026-12-20 | WT@5361bbe1 | zablokowane (część) | `sidebar-model.test.ts` (`hiddenByTags`) | ADE nie ma tagów sesji w UI. |
| BAR-67 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | komunikaty core (`notices`) w `role=status` | Brak: bieżący krok konfiguracji worktree w calloucie. |
| BAR-68 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Brak pomiaru pamięci, dysku i obciążenia hosta w backendzie ADE. |
| BAR-69 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Jak BAR-68, plus wymuszone zatrzymanie agenta. |
| BAR-70 | 2026-12-20 | WT@5361bbe1 | zablokowane | — | Jak BAR-68. |
| NAV-21 | 2026-12-20 | WT@5361bbe1 | poza zakresem | `sidebar-model.test.ts` (`applySavedView`) | Menu zapisanych widoków na stronach Pull Requests/Issues nie jest moim plikiem; model nieistniejącego filtra jest gotowy. |
| NAV-22 | 2026-12-20 | WT@5361bbe1 | do sprawdzenia | `sidebar.test.tsx` (NAV-22), `sidebar-settings.test.tsx` | `NavigationEntries` dla `settings-page.tsx` (Fable). Ukryta pozycja dalej z palety i `mod+u`: koordynator. |

## Regresja nav14: lista rosła bez końca

- **Objaw (koordynator):** po `/clear` z `data-theme=light`, szkicem i aktywną sesją `.sb-list-inner` miał 11400 px, potem 19400 px; spacer 0 px, `shelf:settled` `translateY(11360px)`; trzy ciągłe przejścia `height`/`transform`.
- **Przyczyna:** `sidebar-list.tsx` czytał rozmiar spacera z `virtual.measurementsCache` przed `getTotalSize()`. W `virtual-core` 3.20 ten cache odświeża się leniwie, więc miał wartość sprzed klatki, a spacer był jednocześnie mierzony. Wypełnienie liczyło się jako `viewport − reszta − (spacer_teraz − spacer_poprzednio)`: rekurencja niestabilna, spacer na przemian 0 i coraz większy. Przejścia 0,01 ms z reduced motion (`transition-property` domyślnie `all`) podtrzymywały ruch, który widział `paintedTheme`.
- **Test czerwony na starej logice** (`sidebar-list.test.tsx`, „the list's geometry (nav14)”, prawdziwy `Virtualizer`, 10 klatek renderu i pomiaru, szkic, separator, dwa wątki, spacer, półka Settled, viewport 600 px): wysokość 527 → 308 → 819 → 235 → 1184 → 235 → 1549 → 235 → 1914 px (przyrost o wypełnienie 365 px co drugą klatkę).
- **Poprawka:** `listLayout()`: spacer nie jest mierzony (bez `measureElement`), jego miejsce w wirtualizatorze zostaje 0 px; wypełnienie = `max(0, floor(viewport − getTotalSize()))`; elementy za spacerem przesunięte o wypełnienie; wysokość = suma + wypełnienie. `sidebar.css`: `transition-property: none` na `.sb-list-inner` i `.sb-slot-item`. `e2e/theme.ts` bez zmian.
- **Po poprawce:** od pierwszej klatki stałe `{height: 600, fill: 365, shelf: 560}`, a przy liście dłuższej niż viewport `fill: 0`. E2E „with a draft, an open thread and a fresh one the list keeps its height and stops moving (nav14)” sprawdza `paintedTheme` (jasny i ciemny), wysokość równą viewportowi, półkę przy dole i brak zmian po 1,5 s. Czeka na przebieg na nowej paczce.

## Wyniki (Studio, `/tmp/ade-t3-6517-sidebar-S7fUck`, `bun` 1.x)

- `bun x vitest run src/sidebar.test.tsx src/sidebar-list.test.tsx src/sidebar-model.test.ts src/sidebar-row.test.tsx src/sidebar-settings.test.tsx src/sidebar-dialogs.test.tsx`: **107/107**.
- Kolejność czerwony → zielony: `newThreadIntent` (TypeError → zielony), `buildProjectItems` (3 czerwone → zielone), ochrona auto-settle (1 czerwony → zielony), `sidebar.test.tsx` (`IntersectionObserver is not defined` w starym `sidebar.tsx` → 8/8), geometria nav14 (jak wyżej).
- `bun x tsc --noEmit -p tsconfig.json` (obejmuje `src` i `e2e`): **0 błędów** w plikach paska; reszta projektu ma 32 błędy w cudzych plikach (`composer-*`, `file-*`, `settings-page.test.tsx`, `transcript-markdown.tsx`).
- `bun x oxlint` na plikach paska i `e2e/sidebar-t3.e2e.ts`: 0 ostrzeżeń, 0 błędów. `bun x oxfmt --check` na tych plikach i `sidebar.css`: bez uwag.
- Pełny `vitest run` (kopia `src` z drzewa roboczego, 2026-12-20): **1459/1484**. 25 porażek w 5 cudzych plikach: `settings-page.test.tsx` (20, m.in. czeka na zamontowanie `NavigationEntries`, którego etykieta „Navigation entries: 3 of 3 on” zgadza się z moim komponentem), `internationalization.test.ts` (3, brak polskich tłumaczeń stron ustawień), `appearance-model.test.ts` (2, kontrast palety), `bundling.test.ts` i `file-package.test.ts` (w mojej kopii brak `web/bundling.ts` i `e2e/document-fixture.ts`: artefakt kopii). Żadna nie dotyczy plików paska.
- **Nieuruchomione:** E2E paczki CEF (`sidebar-t3.e2e.ts`, 9 testów; `sidebar.e2e.ts`, `navigation.e2e.ts`, `projects.e2e.ts`, `thread.e2e.ts`, `window.e2e.ts`) i `cargo test` dla `sidebar_views.rs` (8 testów) czekają na zgodę koordynatora. Porównanie wizualne z zrzutami 6517 wymaga paczki.

## Integracja (pliki koordynatora i innych)

1. `ade/tauri/src/main.rs`: `mod sidebar_views;`. `commands.rs` (`all!`): `sidebar_views::{sidebar_views_state, sidebar_views_set_pref, sidebar_views_update, sidebar_views_restore, sidebar_views_delete, sidebar_views_move, sidebar_views_turn_into_project, sidebar_views_attach}`. `capabilities/default.json`: `allow-sidebar-views-state`, `-set-pref`, `-update`, `-restore`, `-delete`, `-move`, `-turn-into-project`, `-attach`. Typy TS są ręczne w `sidebar-ipc.ts`, bez generowania bindings. `SessionView` ma `draft_text` i `draft_paths` (Cofnij odrzucenia).
2. `settings-page.tsx` (Fable): `NavigationEntries`, `SidebarThreadSettings`, `SidebarConfirmationSettings`, `SidebarLabsSettings` z `useSidebarPrefs()`.
3. Klawisze (`keys.ts`/`workspace.tsx`): `runSidebarCommand("thread.undo" | "thread.settle" | "thread.pin" | "thread.toggleRead")` zwraca `false`, gdy nie ma czego zrobić.
4. Kompozytor: zdarzenia okna `ade:discard-draft` `{id}` i `ade:attach-files` `{id, files}` dla otwartego wątku.
5. `thread.rs`: `send_prompt` czyści `settledAt`/`snoozedUntil`, gdy pasek nie jest zamontowany (pasek robi to sam, gdy jest).
6. `workspace.tsx`: opcjonalne propsy `openProjectSettings`, `popOut`, `handOff`, `shortcutLabel`, `readOnly`; dla WIN-27 to samo `NewSessionProjectMenu` w TitleBar i `ade::NewSession`, gdy nie ma otwartego wątku; usunięcie otwartej sesji (pasek otwiera następną z listy).
7. Paleta: akcja przełączenia „Boring sidebar” (`setPref("boring", …)` przez `useSidebarPrefs`).

## Otwarte problemy: wpływ, odtworzenie, następny krok

| Problem | Wpływ | Odtworzenie | Następny krok |
|---|---|---|---|
| Brak przebiegu w paczce CEF | Nic nie jest jeszcze **zweryfikowane** | — | Zgoda koordynatora, potem `sidebar-t3.e2e.ts` i istniejące specyfikacje paska na nowej paczce, zrzuty do porównania z 6517. |
| `cargo test` dla `sidebar_views.rs` | Komendy Rust nieskompilowane w mojej kopii | — | Rejestracja (punkt 1), potem `cargo test -p ade-tauri sidebar_views` po zgodzie. |
| Pliki załączników po odrzuceniu szkicu tytułowanego wątku (BAR-22) | Zajęte miejsce na dysku | Szkic z załącznikiem w tytułowanym wątku → Discard draft → po 5 s pliki zostają w blobach | Usunięcie blobów w `sidebar_views_update`, gdy `discardedAt` minie bez Cofnij. |
| BAR-31, BAR-35 (scalenie PR), BAR-43, BAR-47, BAR-61, BAR-68–70 | Brak zachowań T3 opisanych w wierszach | Jak w tabeli | Backend poza moimi plikami. |
| Upuszczenie folderu (BAR-13) | Niesprawdzone w CEF | Przeciągnij folder z Findera na pusty obszar paska | Ręczny test w paczce; Playwright nie wysyła natywnego upuszczenia. |
| Fokus po zmianie półki (BAR-44) | Po Settle z klawiatury fokus znika | Fokus na wierszu → `mod+shift+s` | Przenieść fokus na następny wiersz w `sidebar.tsx` po akcji. |

**Następny otwarty scenariusz:** retest nav14 i `sidebar-t3.e2e.ts` na nowej paczce, potem porównanie zrzutów listy uwagi, folderów i menu z `reference-data/shots`.
