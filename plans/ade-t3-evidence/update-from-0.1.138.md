# Przejście z ADE 0.1.138 (gpui) do nowej aplikacji i z powrotem (#515)

Próba 26.12.2026 na Mac Studio (macOS, arm64), wirtualny ekran „ADE beta win”, dom `/tmp/ade-win-home`. Prawdziwy
`~/.agents` nie był używany.

| Program | Skąd | SHA-256 pliku wykonywalnego |
|---|---|---|
| stary | tag `v0.1.138`, `cargo build --release`, `scripts/bundle.sh` | `851e86fb7127fcef1a56bf484565004c0e0a8eb1f0a6dead8c88d8092c4f25e4` |
| nowy, pierwsze otwarcie | `5797ca32`, build debug | `e0c8a982ba072b5be833511413b6941f303cb913b8ee19e50290c0cff8ac2e36` |
| nowy, drugie otwarcie | to samo z poprawką trybu ciemnego | `5cf7f9c6226389e5ddb16bcf29db824b370761ec14ac1be86598ca6792f6a392` |

Wydanie v0.1.138 nie ma paczki na macOS, więc stary program jest zbudowany z tagu. Nowy program był uruchomiony obok
starego na tych samych danych. Podmiana `Agent.app` w Aplikacjach i Gatekeeper nie były sprawdzane. Agentem był
`--fake-agent`.

## Kroki i wyniki

1. **Stary zapisuje.** Trzy sesje (jedna z niewysłanym szkicem), czat boczny, podzielony prawy panel, terminal
   z tekstem, własny skrót paska bocznego i ustawienia: `appearance` dark, `hibernate_minutes` 45, `tool_calls` failed,
   `keep_awake` false, `thread_details` false, `worktree.branchPrefix` trial/. Zamknięty Cmd+Q.
2. **Nowy otwiera.** Są wszystkie 4 sesje z historią i szkicem, podzielony panel z czatem bocznym, skrót i ustawienia.
   Kopia indeksu zostaje w `index.log.pre-migration`. **Błąd:** okno było jasne mimo `appearance` dark. Poprawione
   w `ade/tauri/src/themes.rs`; test w `ade/web/e2e/migration.e2e.ts` pada bez poprawki.
3. **Nowy zapisuje.** Nowa sesja „Made by the new app”, wiadomość w starej sesji, `hibernate_minutes` 120,
   `enter_sends` false, inny układ. Zamknięty.
4. **Stary otwiera z powrotem.** Są wszystkie 5 sesji, wiadomość z nowej aplikacji, szkic, terminal z tekstem i tryb
   ciemny. `settings.json` bez zmian. Wiadomość wysłana w sesji ze szkicem dostaje odpowiedź.
5. **Nowy otwiera drugi raz.** Są wszystkie 5 sesji i wiadomość z kroku 4, układ zapisany przez starą aplikację i tryb
   ciemny.

## Co użytkownik traci

- Do nowej: karty terminala się nie otwierają (bufor zostaje w `terminals/`, stara aplikacja go pokazuje). Motyw
  zaimportowany w starej aplikacji trzeba zaimportować jeszcze raz (z kodu, nie z próby).
- Do starej: układ okna wraca do domyślnego, bo stara aplikacja nie czyta zapisu w wersji 2. Ukryta karta szczegółów
  wątku pokazuje się znowu, bo nowa aplikacja przenosi to ustawienie do pamięci okna.
