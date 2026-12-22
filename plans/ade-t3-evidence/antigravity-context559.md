# Antigravity, sesja i limity

Wiersze: AGT-12

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, Naming559.app, SHA-256 ade-tauri `3548fac0e59618d0a39c5341ce8434b206b49e686b46d4f4fe7965e5b3f110dc`.

Test: `bun run e2e e2e/antigravity-auth.e2e.ts e2e/antigravity-runtime.e2e.ts --workers=1 --timeout=42000`. Powtórzenie scenariusza `-g advertised` po dodaniu próby wprowadzenia modelu spoza listy. Testy Rust `inline_audio_obeys_capability_and_per_file_and_prompt_budgets` oraz `agy_usage_is_versioned_and_does_not_forward_untrusted_output`. Kontrola typów i lint nowych plików.

Wynik: 8/8 testów okna, w tym 5 dla AGT-12, dodatkowo 1/1 po rozszerzeniu asercji. Testy Rust limitów i audio przeszły. Symulator ACP odebrał z kompozytora /plan, /compact, /clear i /goal z zadaniem. Aplikacja odrzuciła pauzę celu oraz model spoza oferty. Pierwszy prompt zawierał audio tylko dla adaptera z odpowiednią deklaracją. Inny otrzymał odnośnik, podobnie jak dla wideo. Test Rust objął granice 20 MiB na plik i 30 MiB dla mediów. Przycisk sprawdzenia limitów odczytał wynik z fikcyjnego agy 1.5.22 dla wybranego profilu. Aplikacja pokazała 25% użycia i odmówiła odczytu bez zgody oraz w profilu Vertex.

Testy zaufanego i niezaufanego projektu sprawdziły obecność reguł i katalogu umiejętności w profilu, przekazanie globalnego serwera MCP tylko po włączeniu dla konta w zaufanym projekcie, pominięcie go w wykrywaniu modeli oraz blokadę generowania wiadomości commita. Przy obecności serwerów aplikacja prosi o wybór innego dostawcy. Pierwszy lokalny tytuł sesji pochodzi z pierwszego wiersza wiadomości użytkownika.

Zakres: lokalny symulator agy i syntetyczne pliki. Test wykazuje przekazanie komend i danych. Wewnętrzny sposób obsługi komend, pierwszeństwo katalogów projektu .gemini/.agents, interpretacja wideo przez Gemini i rzeczywiste limity pozostają po stronie zewnętrznego CLI. Bez logowania i bez zapytań do usług Google.
