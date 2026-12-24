# Kolejność plików instrukcji

## SET-59

Wiersz: SET-59
Data: 2026-12-23
Rewizja: kod aplikacji 02fe118a, test w tym samym commicie co ten plik. macOS 27.3 ARM64, pakiet debug `Agent.app`. SHA-256 programu `ade-tauri`: `bb3b19bd63f88fb86fb22108b0f29d2a15f8de735fb3a8a1ec71bf6212d7c641`, CLI: `76ee0e561258d3da932feb1f6f5d6db065b74c9584dd44889be034a86eaad9a0`.

Wynik: przeszło 3/3 na macOS, razem z oboma przypadkami brzegowymi. Zarządzany `CLAUDE.md` leży w katalogu systemowym, więc sprawdza go tylko CI: test przeszedł z nim na macOS, Ubuntu i Windows w `tauri.yml` 51495962207 (rewizja a63fd238).

Test: `e2e/serve-session-settings.e2e.ts -g SET-59`.

1. W katalogu domowym i projekcie zapisano osiem plików instrukcji, w innej kolejności niż ta, w której mają się wczytać. Prawdziwe CLI wysłało do modelu: `~/.claude/CLAUDE.md`, `~/.claude/rules/mine.md`, `~/.agents/AGENTS.md`, a z projektu `CLAUDE.md`, `.claude/CLAUDE.md`, `.claude/rules/style/plain.md`, `CLAUDE.local.md` i `AGENTS.md`.
2. `CLAUDE.md` i `CLAUDE.local.md` importują ten sam `shared.md`. Jego treść jest w prompcie raz, za `CLAUDE.md`. W `CLAUDE.local.md` został tekst `@shared.md`.
3. Reguła z `paths: src/api/**/*.ts` nie dotarła do modelu na starcie ani po odczycie `src/plums.ts`. Po odczycie `src/api/pears.ts` była w rozmowie raz, a drugi odczyt tego pliku jej nie powtórzył.
4. W oknie `/memory` pokazuje źródła w tej samej kolejności, z regułą `api.md` na końcu, bo doszła w trakcie sesji.

Na komputerze CI test zapisuje też zarządzany plik i oczekuje go na pierwszym miejscu, a potem go usuwa. Na komputerze użytkownika tego nie robi.

Symulowane: model to skrypt na lokalnym adresie. Sprawdzono katalog roboczy równy głównemu katalogowi projektu; katalogi nad nim obejmuje test Rust `claude_files_load_in_the_order_of_claude_code_2_1_357`.
