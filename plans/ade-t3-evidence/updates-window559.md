# Aktualizacja i przywracanie okna oraz CLI

Wiersze: OPS-19, OPS-20

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, SkillGate559.app, SHA-256 `f4de34ede5bce3dcf326efbcfc2613493e56c15bdab2437a6b5be846405a03dd`.

Test: Playwright, updates.e2e.ts na kopiach pakietu, kontrolowany kanał aktualizacji i testowy program agent z PATH. Rust, cargo test -p ade-tauri --locked --bin ade-tauri z filtrem updates:: w większym zestawie. Testy nie zmieniały instalacji użytkownika.

Wynik: 10/10 w `/tmp/ade-622-47a0/chat559/updatesG559/log`, cała seria Rust 923/923 w updateTests559.log. Prawidłowo podpisana wersja testowa została przygotowana do restartu z zachowaniem starej. Próba pobrania przed ofertą, obcy podpis, przerwane pobranie, zmiana pakietu przed instalacją oraz nieudany restart pozostawiły działającą wersję. W oknie potwierdzono usunięcie kopii po udanym starcie i automatyczny powrót przy czwartym starcie po powtarzającym się błędzie.

W About sprawdzono widoczny postęp aktualizacji CLI, nową wersję, błąd z kodem wyjścia i zatrzymanie procesu wraz z potomkiem przed podmianą pliku. Zainstalowana kopia zachowała treść. W cli/src/update.rs na macOS publikacja gotowego pliku następuje jednym rename. Windows stosuje osobny mechanizm i wymaga testu systemowego.
