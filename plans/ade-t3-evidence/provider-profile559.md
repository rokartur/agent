# Ręczna konfiguracja kont Codex i Claude

Wiersze: AGT-02, AGT-03, AGT-07

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, DefaultsApp559.app, SHA-256 ade-tauri `61c235be6975aa34440ab107c53a8cabdbd304cb90c6fb903858e66d975d6a64`.

Test: `bun run e2e e2e/provider-profile.e2e.ts --workers=1 --timeout=29000`, `bun run typecheck`, oxlint. Podpisana aplikacja używa tymczasowych katalogów i osobnych procesów testowych implementujących kontrakty Codex app-server oraz Claude ACP po stdio. Bez rzeczywistych kont i połączeń z usługami.

Wynik: 3/3 E2E w 8,7 s. Kontrola typów i lint bez błędów.

- AGT-02. W ustawieniach dostawcy zapis nieistniejącej binarki pokazuje komunikat. Po poprawieniu ścieżki proces obsługujący turę otrzymał właściwy CODEX_HOME i dokładne argumenty, w tym jeden argument zawierający spację.
- AGT-03. Osobne katalogi kont korzystają ze wspólnej historii i bazy SQLite. Plik prywatny pozostaje w pierwszym katalogu. Zapis profilu z już zajętym katalogiem sesji został odrzucony. Po zmianie konta okno wznowiło pierwotny identyfikator przez thread/resume, bez thread/start ani przekazania historii w nowym poleceniu.
- AGT-07. Claude odmówił zmiany katalogu konta z zapisaną sesją oraz przełączenia tej sesji na konto z innym katalogiem. Wspólny katalog umożliwił session/resume z poprzednim identyfikatorem. Osobne procesy ACP otrzymały odpowiednio adres OpenRouter i adres lokalnego routera, własne CLAUDE_CONFIG_DIR oraz progi 1 000 000 i 100 000 tokenów. Obie wartości poza zakresem zostały odrzucone.

Na Studio w agtprofcheck559.log przeszły 203 testy, w tym trzy próby providers::profile sprawdzające limity argumentów, rozłączne ścieżki, istniejące katalogi i współdzielenie wyłącznie danych rozmów oraz blokad.
