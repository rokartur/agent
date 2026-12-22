# Zapis pliku i cykl życia worktree

Wiersze: TOOL-03, TOOL-22, TOOL-23
Data: 2026-12-22
Rewizja: Studio macOS ARM64, drzewo robocze 31d2733e, SHA-256 ade-tauri ForgeLogin559 5c74011e6dab109dcb8ec22d9ff16b1345a19a7ebf9db6b69619ab3fb43b77ca i DisplayApp559 09be827ebcf5b1f058762c6d4205c77dc5cb232c62177f3bea4767111e364a2d.
Test: cargo test --locked --bin agent oraz bun run e2e w ade/web z filtrami „/changes separates”, „TOOL-03”, „chosen ref” i „TOOL-23”. Dzienniki na Studio w /tmp/ade-622-47a0/displaycli559/window.log i /tmp/ade-622-47a0/chat559/{outside559,outsideB559,job559,discardB559}/log.
Wynik: 1023 testy CLI zaliczone, 4 pominięte. Pięć scenariuszy okna zaliczonych po poprawieniu dwóch asercji.

- TOOL-03. serve-worktrees.e2e.ts sprawdza realny zapis z dwóch tur, panel i diff bez ręcznej zmiany użytkownika. W accept edits odmowa poza projektem anuluje turę i zachowuje treść. Po zgodzie plik zostaje nadpisany. Pierwsza wersja testu czekała po odmowie na odpowiedź modelu. Po zmianie oczekiwania na anulowanie powtórzono ten przypadek. Uruchomienie serwera językowego opisuje [SET-50](settings-device559.md). Testy agent::edit_hooks sprawdzają wybór najbliższej konfiguracji, pojedyncze wykonanie i pomijanie plików poza zaufanym repozytorium.
- TOOL-22. Test bash_moves_only_after_approval_and_worktree_exit_protects_local_changes sprawdza ścieżkę .agents/worktrees, nazwę gałęzi, HEAD, origin/HEAD, wejście po ścieżce i odmowy poza Git oraz w drugim worktree. W workspaces.e2e.ts test przy szerokości 1100 px obserwuje aktywną kartę podczas wykonywania skryptu. Obie szerokości (1100 i 720 px) potwierdzają bazę stable, anulowanie, zachowanie szkicu i wynik skryptu.
- TOOL-23. Ten sam test CLI sprawdza keep, remove, lokalne pliki i commity, jawne discard_changes oraz brak aktywnego worktree. W review-actions.e2e.ts proces testowego agenta ACP działa jeszcze po podglądzie usunięcia. Po zatwierdzeniu znika katalog, a system zwraca ESRCH dla PID agenta. W pierwszej próbie test błędnie odczytywał zagnieżdżony snapshot. W powtórce użyto płaskiej odpowiedzi IPC zgodnie z interfejsem.
