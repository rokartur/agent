# Tryby instalacji zależności

Wiersze: DOC-01 (częściowo)

Data: 2026-12-22

Rewizja: CLI 0.1.142, baza 31d2733e ze zmianami roboczymi, macOS ARM64 i kontener Ubuntu ARM64 bez dostępu do sieci na Studio.

Test: w cli uruchomiono cargo test --locked --test install. Test tworzy oddzielny HOME oraz PATH i wykonuje site/install.sh ze zbudowanym programem. Odpowiedzi curl i menedżera pakietów są kontrolowane lokalnie. Instalacja nie zmienia narzędzi na maszynie. Dzienniki /tmp/ade-622-47a0/serviceSuite559/install.log oraz /tmp/ade-622-47a0/cliLinux559/linuxInstallRust559.log.

Wynik: na obu platformach tryb none pominął pakiety, core ostrzegł o braku narzędzi podstawowych i pominął multimedia, a all i brak ustawionej zmiennej sprawdziły też narzędzia PDF, wideo i połączeń zdalnych. Przy błędach pakietów instalacja w katalogu ze spacjami zakończyła się uruchomieniem programu. Nieprawidłowa suma kontrolna zatrzymała proces przed zmianą istniejącego programu i zależności. Na obu platformach przeszło też Clippy dla wszystkich celów. Próba nie obejmuje pobierania wydania z internetu ani instalacji w natywnym Windows.

Na Studio sprawdzono również wyszukiwanie narzędzi Windows w katalogach ze spacjami. Na macOS i Linuksie przeszło po 10 testów modułu process, po jednym teście instalatora i Clippy. Dzienniki to serviceSuite559/search.log i cliLinux559/linuxSearch559.log w tym samym katalogu roboczym.

Dla x86_64-pc-windows-gnu przeszły cargo check i cargo clippy z --locked --all-targets oraz cargo test --locked --target x86_64-pc-windows-gnu --no-run z linkerem MinGW. Dzienniki windowsInstall559/{checkB,clippyB,build}.log. SHA-256 debug/agent.exe wynosi 8be057b427e7d07539e2599bf17281aca04b28e9b396ad66488e7de823544975. Kompilacja krzyżowa nie potwierdza działania programu ani instalatora w Windows.
