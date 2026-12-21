# Skróty klawiszowe: TanStack Hotkeys, keybindings.json, nagrywanie, IME, edytor i terminal

- **Wzorzec:** T3 Code `0.1.18-nightly.20261220.6517`, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, `packages/shared/src/keybindings.ts` (`DEFAULT_KEYBINDINGS`), `apps/web/src/keybindings.ts`, `apps/desktop/src/window/DesktopApplicationMenu.ts`.
- **Biblioteka:** `@tanstack/hotkeys` i `@tanstack/react-hotkeys` `1.0.1` (`ade/web/package.json`).
- **Pliki:** [keys.ts](../../ade/web/src/keys.ts), [hotkeys.ts](../../ade/web/src/hotkeys.ts), [shortcuts.tsx](../../ade/web/src/shortcuts.tsx), [keys.test.ts](../../ade/web/src/keys.test.ts), [keys.e2e.ts](../../ade/web/e2e/keys.e2e.ts). `workspace.tsx` czeka na integrację (niżej).

## Oczekiwany rezultat i przypadki brzegowe (zapisane przed zmianami)

| ID | Czynność i oczekiwany wynik | Przypadek brzegowy |
|---|---|---|
| KEY-01 | Każda komenda działa na klawiszu z `~/.agents/app/keybindings.json`; wpis `null` odbiera klawisz, brak wpisu daje domyślny. Format pliku bez zmian (`secondary-shift-]`, gpui), więc plik działa w ADE gpui i w oknie. | Wpis nadpisuje też klawisze alternatywne; nieznany modyfikator, pusty klawisz i sekwencja (`ctrl-k ctrl-s`) zostają bez klawisza z komunikatem w konsoli. |
| KEY-02 | Domyślne klawisze są T3 Code dla akcji dostępnych w oknie: `mod+b`, `mod+alt+b`, `mod+j` (terminal), `mod+n`/`mod+shift+o` (nowa sesja), `mod+n` w terminalu (nowy terminal), `mod+k`, `mod+p`, `mod+shift+f`, `mod+d` (zmiany), `mod+w`, `F6`/`Shift+F6` z `mod+F6`/`mod+Shift+F6`, `mod+,`. | Klawisz zajęty w T3 przez akcję, której okno nie ma (`mod+shift+j` podgląd, `mod+shift+[`/`]` wątki), zostaje przy komendzie ADE o tym samym miejscu. `mod+j` z ADE (skoczek) ustępuje terminalowi, skoczek ma `null` i jest w palecie. |
| KEY-03 | Klawisz działa po naciśnięciu, nawet z fokusem w polu tekstowym (`ignoreInputs: 'auto'` puszcza ctrl/cmd, F-klawisze i Escape). | Przytrzymany przełącznik (`mod+j`, `mod+b`, nowa sesja) działa raz na naciśnięcie; nawigacja kart i paneli powtarza się. |
| KEY-04 | Podczas kompozycji IME (`isComposing`, `keyCode 229`, `key: "Process"`) żadna komenda się nie uruchamia, a nagrywarka nic nie zapisuje. | Ten sam klawisz po zakończeniu kompozycji działa. |
| KEY-05 | Terminal: `ctrl`+litera bez innych modyfikatorów trafia do powłoki (`ctrl-w` usuwa słowo, `ctrl-b` dla tmux), jak dotąd poza macOS, teraz na każdej platformie. | Komendy terminala (`mod+n` nowy terminal, `mod+j` przełącznik, jak `terminal.new`/`terminal.toggle` w T3) mają pierwszeństwo przed powłoką. |
| KEY-06 | Edytor (CodeMirror) zachowuje `mod+/` (komentarz) i `mod+d` (następne wystąpienie); poza edytorem te klawisze otwierają arkusz skrótów i zmiany. | Inne skróty okna działają w edytorze. |
| KEY-07 | Arkusz skrótów nagrywa klawisz przez `useHotkeyRecorder` (`recordBy: 'code'`) i zapisuje go w formacie gpui; konflikt pokazuje komunikat i zostawia nagrywanie. | Escape przerywa nagrywanie bez zamykania okna dialogowego; Tab wychodzi; Backspace bez nagranego klawisza kończy bez zmian; sam modyfikator czeka; klawisze okna są wstrzymane na czas nagrywania. Konflikt liczy się tylko tam, gdzie konteksty komend się pokrywają (`mod+n` sesja vs terminal to nie konflikt). |
| KEY-08 | Lista komend ma `ade::OpenCliSession` „Open Agent CLI session” bez domyślnego klawisza. | Da się mu przypisać klawisz w arkuszu. |

## Mapowanie domyślnych skrótów

| Komenda | Było | Jest | Źródło T3 |
|---|---|---|---|
| `ade::NewSession` | `secondary-n` | `secondary-n`, `secondary-shift-o`, kontekst `!Terminal` | `chat.new` |
| `terminal::NewTerminal` | brak | `secondary-n`, kontekst `Terminal` | `terminal.new` |
| `terminal::ToggleTerminal` | `ctrl-\`` | `secondary-j`, `ctrl-\`` | `terminal.toggle` |
| `ade::JumpPalette` | `secondary-j` | brak (paleta komend) | brak odpowiednika; `mod+j` to terminal |
| `ade::ReviewChanges` | brak | `secondary-d`, kontekst `!Terminal && !Editor` | `diff.toggle` |
| `ade::FocusNextPane` / `FocusPreviousPane` | `f6` / `shift-f6` | dodatkowo `secondary-f6` / `secondary-shift-f6` | `workspace.focusNext/Previous` |
| `ade::ShowShortcuts` | `secondary-/` | `secondary-/`, kontekst `!Editor` | brak w T3; CodeMirror |
| `ade::OpenCliSession` | — | brak | — (Agent CLI) |
| Pozostałe | bez zmian | bez zmian | `mod+b`, `mod+alt+b`, `mod+k`, `mod+p`, `mod+shift+f`, `mod+w`, `mod+,` zgodne |

## Błąd z `/tmp/ade-t3-6517.S7fUck/before-e2e.log`

`keys.e2e.ts:23` („the shortcut sheet records…”) padł po 60 s na `toHaveCount(0)` po Escape. Odtworzenie na tej samej paczce `before` (`/tmp/ade-t3-hotkeys-before-e2e.log`, ślad `/tmp/ade-t3-hotkeys-before-results/…/trace.zip`) zatrzymało się w innym kroku: `Click` na „Command palette → Change” trwał 52,3 s (5689→57996 ms), a `DEBUG=pw:api` pokazuje pętlę „element is not stable” i oczekiwanie na stabilność bez końca. Kolejny przebieg na tej samej paczce przeszedł w 42 s zamiast ~8 s. Logika arkusza nie odpowiada za to: test zatrzymuje się w różnych miejscach, za każdym razem na oczekiwaniu na klatkę (sprawdzanie stabilności i przejście zamknięcia okna dialogowego czekają na `requestAnimationFrame`), a log jest pełen `cc/tiles/tile_manager.cc: tile memory limits exceeded, some content may not draw` dokładnie przed tym testem. Najbardziej prawdopodobna przyczyna: renderer CEF przestaje planować klatki, gdy strona chwilę nic nie animuje, i nie wznawia ich na czas po otwarciu okna dialogowego; ciągła pętla `requestAnimationFrame` usuwa objaw (wyniki niżej). Brak wydzielonego ekranu testowego (`ade/scripts/test-studio.sh` i `e2e-display.swift` są usunięte w drzewie roboczym) i obciążenie maszyny innymi buildami mogą to nasilać. Asercje zostały bez zmian. Następny krok poza moim zakresem: przebieg przez `test-studio.sh` (przywrócony) albo pomiar klatek przy otwartym arkuszu z `backdrop-blur` i bez niego.

Osobno, w mojej izolowanej paczce ten sam test padał przez niezgodność wersji frontend/backend w kopii (backend z indeksu git zwraca `()` z `set_keybinding` i nie ma `refs` w `changes`, przez co `diff-tab.tsx` rzuca `Cannot read properties of undefined (reading 'map')` i odmontowuje całe okno). To artefakt kopii, nie drzewa roboczego, w którym backend zwraca mapę i `refs`. Kopię dopasowałem łatkami tylko w `/tmp/ade-t3-hotkeys-build`.

## Integracja w `workspace.tsx` (do wykonania przez właściciela pliku)

1. `import { useCommandHotkeys } from "./hotkeys";`
2. Zastąp cały `useEffect` z komentarzem „Capture: the terminal's xterm stops the keys…” (pętla po `keys` z `toTerminal` i `[data-recording]`) wywołaniem, w tym samym miejscu przed `if (!workspace) return null;`:
   ```ts
   // Every command but Quit on its keys, through TanStack Hotkeys (hotkeys.ts): in capture, before xterm and CodeMirror,
   // in each command's context, never during an input method's composition or while the shortcut sheet records.
   // Quit is held while agents work, so useQuitHold takes its key.
   useCommandHotkeys(run, { skip: ["ade::Quit"] });
   ```
3. Usuń funkcję `toTerminal` (zastępuje ją `shellOwns` w `keys.ts`).
4. Zostaw `useKeys()`, `useQuitHold(keys.get("ade::Quit") …)` i `matches` w `useQuitHold`: `matches` odrzuca teraz kompozycję IME; warunek `[data-recording]` w `useQuitHold` nadal działa, bo arkusz ustawia ten atrybut na czas nagrywania.
5. W `run` dodaj obsługę `ade::OpenCliSession` (otwarcie sesji Agent CLI); do tego czasu komenda z palety nic nie robi.
6. `ShortcutSheet` przyjmuje `keys` opcjonalnie i go nie używa (czyta wszystkie klawisze, z alternatywnymi, sam); można przestać go przekazywać.

Łatka w wersji z 15:04 (przed późniejszymi zmianami `useQuitHold` innego agenta): `/tmp/ade-t3-hotkeys-workspace.patch`.

## Wyniki

| Kontrola | Wynik |
|---|---|
| `bunx vitest run` (cały `ade/web`) | 16 plików, 158 testów zaliczonych; `keys.test.ts` 13 testów |
| `bun run typecheck`, `bun run lint`, `bun run fmt` | czyste |
| `keys.e2e.ts` na paczce z integracją (`/tmp/ade-t3-hotkeys-build/target/release/bundle/macos/ADE.app`, `ADE_E2E_PORT=19833`) | 11 z 12 zaliczonych w dwóch przebiegach (`/tmp/ade-t3-hotkeys-after-e2e-1.log`, `-2.log`): nowe testy KEY-02 (`mod+j`, `ctrl+\``, przytrzymanie, `mod+d`), KEY-05 (`mod+n` w terminalu), KEY-04 (IME), KEY-06 (edytor), KEY-07 (Escape, Backspace, modyfikator) i wszystkie dotychczasowe. Test „the shortcut sheet records…” pada na zatrzymaniu klatek jak w `before` |
| Ten sam test z ciągłą pętlą `requestAnimationFrame` wstrzykniętą w kopii diagnostycznej (`/tmp/ade-t3-hotkeys-debug/e2e/debug.e2e.ts`, log `/tmp/ade-t3-hotkeys-debug/gap.log`) | zaliczony: nagranie, konflikt, Reset, Remove, zapis pliku i klawisze po zmianie bez zmian w asercjach |

Paczka testowa: rdzeń i `ade/tauri` z indeksu git (drzewo robocze `ade/core` było w trakcie zmian innego agenta i się nie kompilowało: brak `workspace/recover.rs`, błąd typów w `workspace.rs:498`), frontend z drzewa roboczego z łatką integracji w `workspace.tsx`, oraz dwie łatki zgodności tylko w kopii (`set_keybinding` zwraca mapę, `refs ?? []` w `diff-tab.tsx`). Wyłączenie `backdrop-filter` nie usunęło zatrzymań (`/tmp/ade-t3-hotkeys-debug/noblur.log`: 40 s przerwy między zdarzeniami), więc hipoteza `backdrop-blur` z sekcji wyżej jest słabsza niż brak nowych klatek przy bezczynnej stronie.

## Pozostałe ryzyka

- Sekwencje klawiszy gpui (`ctrl-k ctrl-s`) nadal nie działają, choć TanStack je obsługuje: `Stroke` w API `keys.ts` jest pojedynczy, a `palette.tsx` i `useQuitHold` go używają.
- Dopasowanie po fizycznym położeniu (`event.code`) jak w gpui: na układzie AZERTY/QWERTZ skrót leży pod tym samym klawiszem, nie pod tą samą literą. T3 dopasowuje po znaku.
- `mod+shift+j` (szukanie w sesjach) i `mod+shift+[`/`]` (karty) zderzą się z T3 `preview.toggle` i `thread.previous/next`, gdy okno dostanie te akcje.
- Poza macOS `ctrl+j` i `ctrl+n` w terminalu trafiają teraz do komend terminala zamiast do powłoki (jak w T3); `ctrl+w` dalej do powłoki (zachowane zachowanie ADE, T3 zamyka nim terminal).
- Poza macOS w edytorze `ctrl+shift+[`/`]` (zwijanie w CodeMirror) przełączają karty, jak przed zmianą.
