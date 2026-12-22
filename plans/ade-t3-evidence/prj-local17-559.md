# Dodanie lokalnego folderu i wybór katalogu WSL

Wiersze: PRJ-01

Data: 2026-12-22

Rewizja: ADE 0.1.138, baza 31d2733e ze zmianami roboczymi, odniesienie T3 Code 3f4e5a2. Studio na macOS, McpApp559.app z SHA-256 ade-tauri `481e820c801d29e72f4ecd5c7d95f828c585d1f3ad8e2add47e07110d3a3d23b`.

Test: Playwright na Studio, log `/tmp/ade-622-47a0/diff17/pj19.log`, add-project.e2e.ts. Model ścieżek w diff17/unitpj01.log oraz katalog bazowy w diff17/pj11.log.

Wynik: 10/10 E2E łącznie, w tym cztery próby lokalnego folderu, 30/30 modelu ścieżek.

1. Wybór istniejącego folderu, Tab, Mod+Enter, odmowa pliku i niewłaściwej ścieżki, utworzenie brakujących katalogów oraz przekazanie testowej odpowiedzi systemowego wyboru folderu przeszły. Po wskazaniu podkatalogu repozytorium bez commitów komunikat wymienił korzeń oraz instrukcję dodania go lub utworzenia pierwszego commitu. Sprawdzono brak wpisu projektu i brak utworzenia nowego podkatalogu w sytuacji odmowy. Sam korzeń można dodać, a podkatalog po pierwszym commicie. Bezpośrednie add_project nie utworzyło sesji.
2. W Local folder na Windows z wykrytą dystrybucją Open WSL folder przekazuje systemowemu selektorowi ścieżkę UNC domyślnej dystrybucji. Test modelu sprawdził wybór dystrybucji, zachowanie ścieżki oraz wyłączenie opcji przy braku dystrybucji i na innym systemie. Studio nie ma Windows ani WSL, więc okno wyboru na Windows i faktyczne otwarcie udziału nie zostały uruchomione. Jest to wybór ścieżki z Windows, bez automatycznego uruchomienia zdalnego agenta Linux.
