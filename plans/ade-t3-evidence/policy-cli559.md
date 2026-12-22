# Polecenia administracyjne Agent ADE

Wiersze: CFG-24
Data: 2026-12-22
Rewizja: Studio macOS ARM64, Policy559.app, SHA-256 ade-tauri faee0cdb0761d1adf5ac61842a73b715052adc2bfeff4cd1c3e44e48e11e4af1.
Test: Agent policy check, show, settings i templates w podpisanej aplikacji, z katalogiem tymczasowym. Dziennik /tmp/ade-622-47a0/admin559.log. Dodatkowo policyCTests559.log i policyCTests559-core.log.
Wynik: cztery poprawne wywołania z kodem 0, sześć odmów z kodem 1 i przyczyną. Testy Rust w wybranych modułach zaliczyły 938 przypadków Tauri i 323 core (6 pominiętych).

Próba porównała SHA-256 z niezależnie znormalizowanym JSON. Sprawdziła brak polityki systemowej, domyślne wartości, profil zawierający znaki specjalne przez plutil i plistlib oraz zgodność identyfikatorów między ADMX i ADML przez parser XML. Błędne dane, nieznane klucze i brak pliku zatrzymują walidację, a generator z błędnym plikiem nie tworzy katalogu.

Użyto nazw i ścieżek Agent. Polecenie show dotyczy źródła zainstalowanego na dysku. Nie porównuje z działającym procesem. Nie wdrażano profili na urządzeniach ani w Windows GPO. Pełny zakres źródeł i limitów nadal wymaga weryfikacji w CFG-22 i CFG-23.
