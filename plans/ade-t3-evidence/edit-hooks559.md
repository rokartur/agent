# Ponowienie edycji hooków projektu

Wiersze: INT-10

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64. McpApp559.app, SHA-256 `481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b`.

Test: Playwright, `ade/web/e2e/tool-settings-ui.e2e.ts`, przypadek INT-10. W oknie projektu otwarto Tools i zmieniono istniejący edit-hooks.json. Wpis zawierający równocześnie {file} i {files} narusza reguły CLI.

Wynik: Próba przeszła w 7,9 s. Po odmowie zapisu poprzedni plik pozostał bez zmian i pole nadal zawierało pełną próbę edycji. Po korekcie zapisano dokładnie podany tekst, w tym wcięcia i brak końcowego znaku nowego wiersza. Przycisk zapisu stał się nieaktywny. W tej serii osobny test axe wykrył rozbieżność nazwy przycisku w sugestiach umiejętności. Log na Studio `/tmp/ade-622-47a0/chat559/integrationsC559/log`.

Po poprawieniu etykiety ponowiono cały zestaw na Naming559.app. W integrationsD559/log przeszło 7/7, w tym test axe.
