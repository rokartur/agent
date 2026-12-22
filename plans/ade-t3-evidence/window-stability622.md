# Zamykanie odłączonego okna w trakcie zmian na dysku

Wiersze: WIN-110
Data: 2026-12-21
Rewizja: Studio, macOS ARM64, ADE 0.1.138, program Next622.app o SHA-256 `115467e5d798552193d71ce1e4c74c8ab1ff3930763ac89469885c635ec725d8`.
Test: W katalogu `ade/web` wykonano `ADE_TEST_CYCLES=5 bun run e2e e2e/stability.e2e.ts`, następnie z `ADE_TEST_CYCLES=12`. Ustawiono ADE_APP i zarezerwowano osobny katalog TMPDIR oraz port dla testów. Dodatkowo wykonano test Rust `files::tests::windows_share_one_folder_watch_and_release_it_after_the_last_subscription`.
Wynik: Obie serie zakończyły się wynikiem 2/2. Test Rust przeszedł 1/1. Dzienniki Studio w `/tmp/ade-622-47a0/lane622/` to `stability2.log`, `stability3.log` i `watchers.log`.

Każda seria obejmuje dwa dodatkowe cykle rozgrzewki. W każdym cyklu test otwiera plik i podgląd obrazu, odłącza Files i czeka na pojawienie się i zniknięcie pliku. Dodano zapis drugiego pliku tuż przed zamknięciem okna i usunięcie go tuż po zamknięciu. Następnie test odłącza terminal, sprawdza PID po zwrocie i odmowę ponownego użycia zamkniętego PTY. Po wymuszonym zakończeniu aplikacji z odłączonym terminalem powłoka i zadanie nie zostały przy życiu, a ponowne otwarcie pokazało zapisany szkic.

W dłuższej serii po rozgrzewce i po 12 cyklach odczytano te same liczby procesów potomnych (5), otwartych deskryptorów głównego procesu (124), wywołań zwrotnych IPC (26), nasłuchów resize (3), nasłuchów JavaScript (519), dokumentów (48) i węzłów (1536). Test Rust usuwa subskrypcje po identyfikatorze i po zamknięciu okna. Po usunięciu ostatniej subskrypcji sprawdza zwolnienie zbioru słuchaczy. Kod obserwatora w testowanym fragmencie `ade/tauri/src/files.rs` był taki sam w obu kopiach źródeł.

Granice pomiaru. Wcześniejsza próba na Combined622.app w `stability.log` nie zobaczyła usunięcia pliku w ciągu 5 s, choć osobne zapytanie do indeksu i odczyt dysku potwierdziły jego brak. Nie ustalono przyczyny. W obu pełnych przebiegach na Next622.app problem nie wrócił. Przyrost sterty JavaScript z 22 268 do 26 102 KiB w dłuższej serii wymaga osobnego pomiaru pamięci. Wyniki dotyczą cyklu życia okien, procesów i subskrypcji.

Po dodaniu potwierdzenia zapisu układu opisanego w `lane-actions622.md` powtórzono też pełen zestaw 12 prób linii, tytułu i migracji. Zakończył się wynikiem 12/12 w `next2.log`.
