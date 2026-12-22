# Rejestr agentów ACP

Wiersze: AGT-25

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA256 podpisanego ChildrenB559.app/Contents/MacOS/ade-tauri to deded452aa1264c26b00375aceb84d29879f03d4485e04b8532621f14168f6e3. Testy Rust objęły także późniejszą poprawkę sprawdzania duplikatów i wyodrębniania tylko wskazanego pliku.

Test: W ade/web wykonano na Studio `bun run e2e e2e/acp-registry.e2e.ts --workers=1 --timeout=42000`. W ade/tauri przeszły `providers::registry::tests::invalid_hash_never_creates_a_live_binary`, `only_the_requested_executable_leaves_the_archive` oraz `verified_install_resolve_override_and_uninstall_preserve_unmanaged_files`.

Wynik: 2/2 E2E i 3/3 testy Rust. W osobnym katalogu domowym ADE uruchomił lokalną atrapę z katalogu wersji albo wskazany plik zewnętrzny. Zachował dosłowne argumenty. Odinstalowanie wymagało potwierdzenia, pozostawiło własny plik użytkownika i zewnętrzny program. Testy Rust objęły interpretację manifestu, odrzucenie niewłaściwego SHA-256 przed publikacją, wybór pliku z tar.gz, porównanie numerów wersji i zmianę ścieżki.

Zakres: Wyszukiwanie opiera się na publicznym indeksie ACP. Instalacja zarządzana wymaga binarki platformy z SHA-256 pobiera całe archiwum i wyodrębnia z niego tylko wskazany plik wykonywalny. Dla pakietów wymagających dodatkowych plików, npx, uvx lub zmiennych dystrybucji dostępny jest lokalny program. Automatyczna aktualizacja działa po włączeniu opcji przy odświeżaniu statusu i porównuje stabilne numery trójczłonowe. Próby nie pobierały ani nie wykonywały kodu stron trzecich. Pełnej aktualizacji z CDN nie sprawdzano.
