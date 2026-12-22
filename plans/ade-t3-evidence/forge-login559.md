# Wybór konta GitHub

Wiersze: FORGE-02
Data: 2026-12-22
Rewizja: Studio macOS ARM64, ADE 0.1.138 ForgeLogin559 5c74011e6dab109dcb8ec22d9ff16b1345a19a7ebf9db6b69619ab3fb43b77ca. Wzorzec T3 Code 3f4e5a2, FeatureFlags.ts, GitHubAppSignIn.ts.
Test: bun run e2e e2e/forge.e2e.ts -g FORGE-02 oraz testy Rust forge, agents i client_access. Logi Studio /tmp/ade-622-47a0/chat559/oauthA559/log, oauthcheck559-core.log i oauthcheck559.log.
Wynik: 1/1 w oknie, 145/145 rdzenia i 286/286 Tauri. Testy używają lokalnych odpowiedzi curl i gh oraz fikcyjnych danych. Nie przeprowadzono logowania do rzeczywistego konta.

AGENT_FEATURE_FLAGS=github_app_client_id=… aktywuje logowanie kodem urządzenia w ustawieniach kontroli wersji. Brak identyfikatora ukrywa opcję. Sprawdzono otwarcie procedury, kod, wylogowanie, ponawianie z dłuższym odstępem, wygasanie, odświeżanie i odrzucanie innego adresu weryfikacji. Tylko stan i kod dla użytkownika docierają do interfejsu. Logowanie aplikacji działa w bieżącym procesie i wygasa przy wyjściu z programu. Nie zapewnia przywracania logowania po restarcie.

Testy wyboru konta sprawdzają repozytorium, właściciela, host i aktywne konto gh. Wybrany token otrzymuje gh, a Git i inne narzędzia zachowują własną konfigurację. Konta per repozytorium działają dla zaufanych lokalnych agentów. OpenCode korzysta z własnego logowania także po zmianie polecenia w profilu, a serwer Enterprise zachowuje własne poświadczenia.
