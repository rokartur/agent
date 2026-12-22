# Raporty użycia z terminala i zgodność szybkiego startu

Wiersze: DOC-02

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi, macOS ARM64 na Studio. SHA-256 Ledger559.app/Contents/MacOS/ade-tauri `e78324c6e96d3b388c444fe51b62600ab3f3c8209586481bd10aa97cd2f4e342`, CLI `c8e61038d7b540fe7ddc4c3855d79513a11f72b61a52644fc7e266a714e3edae`. Odniesienie T3 3f4e5a2, apps/server/src/cli/usage.ts i packages/shared/src/usageMerge.ts.

Test: Studio, `bun run e2e e2e/usage.e2e.ts -g DOC-02` z izolowanym katalogiem domowym. W `/tmp/ade-622-47a0/chat559/dailyEB559/log` 1/1 w 5,4 s. Test Rust `one_calendar_day_can_have_23_hours_and_reversed_or_duplicate_flags_fail` w usageTests559.log. Porównanie list funkcji i pomocy w docsCards559/docs.log oraz docsCards559/help.txt. Rejestr sprawdza każdą pozycję z nagłówkiem w obu listach przez extract_docs.

Wynik: Polecenia limits, tokens i cost zwróciły po jednym obiekcie JSON. Dla próbki uzyskano 706 000 tokenów, 3,38 USD kosztu, 1,52 USD oszczędności, stan complete, jedną nieznaną cenę i dwie nierozstrzygnięte zgody. Limity z dziennika pokazały 42% wykorzystane i 58% dostępne. Nie zapisano decyzji o dostępie. Odrzucono nieistniejący 29 lutego i odwrócone daty. Test użył T3CODE_HOME i --base-dir.

11 pozycji README oraz 23 z docs/features.md mają odniesienia w tabeli. Szybki start obejmuje CLI-01, FLG-03, FLG-05, FLG-06, FLG-08, CLI-02, CLI-11, CMD-10, CMD-11 i CMD-50. Pomoc skompilowanego programu zawiera wszystkie dziewięć sprawdzanych form poleceń i opcji. Przypisania sekcji o wątkach Anthropic, StartSession i /git poprawiono odpowiednio na SET-08, TOOL-14 i CMD-42. Samo przypisanie opisu nie zalicza pozostałych prób DOC-04 ani DOC-05.

Zakres: Lokalny klient ADE korzysta z gniazda działającej aplikacji na Unix. Przykłady w docs/desktop.md. Raport nie odpytuje płatnych kont. Dane o źródłach pochodzą z dzienników ADE, bez eksportu ścieżek domowych T3. Nie sprawdzono tego klienta na Windows.
