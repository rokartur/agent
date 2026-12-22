# Odczyt polityki zarządzanej

Wiersze: CFG-22

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64, strictPolicy559.

Test: cargo test -p ade-core --locked --lib -- policy:: store:: oraz cargo test -p ade-tauri --locked --bin ade-tauri -- policy_cli:: settings::. Dzienniki szerszej serii w /tmp/ade-622-47a0/strictPolicy559-core.log i strictPolicy559.log.

Wynik: 359 testów rdzenia (6 pominiętych) i 1208 testów aplikacji przeszło. Odczyt rzeczywistego pliku binarnego plist w katalogu testowym potwierdził przyjęcie dokumentu w polu Policy, odrzucenie błędnego typu i odmowę przy jednoczesnym źródle plikowym. Testy ścieżki plikowej objęły katalog zamiast pliku, zerwane dowiązanie, niepełny JSON, błędny tryb, nieznane klucze i wartości oraz powtórzenia na różnych głębokościach, również zakodowane sekwencją Unicode. Sprawdzono pominięcie generowania szablonów dla błędnego dokumentu.

Pola w zakresie projektu i urządzenia zwróciły blokadę z organizacją Orchard i adresem pomocy HTTPS. Próba zapisu przez obu autorów zmian zakończyła się błędem bez utworzenia pliku ustawień. Store::open propaguje błąd polityki przed inicjalizacją klientów. Odczyt nośnika GPO pozostaje do sprawdzenia na Windows. Nie instalowano polityki na współdzielonym komputerze.

Na Studio w odizolowanym kontenerze Ubuntu 24.04 ARM64 sprawdzono także systemową ścieżkę /etc/agent/policy.json, montując wyłącznie katalog testowy. Siedem prób przeszło dwukrotnie (linuxCore559/coreC.log i coreF.log). Sprawdzono brak pliku, pierwszeństwo blokady enter_sends przed ustawieniem użytkownika wraz z organizacją i adresem pomocy oraz odmowę przy powtórzonym kluczu, nieznanym polu, uciętym JSON, zerwanym dowiązaniu i katalogu zamiast pliku. Wynik dotyczy policy::installed i Store::open.
