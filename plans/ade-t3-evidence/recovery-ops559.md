# Trwałość zapisu, odmowa telemetrii i start z niezgodnym indeksem

Wiersze: OPS-07, OPS-13, OPS-16

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64. SHA-256 ade-tauri dla QuotaB559.app `413f3a7b4a6f7800b4f41fb658ad64c20ffc1552c044db88a0782e0a6e9b897e`, dla Recover559.app `3e3b6f742fecfc02ad8663ab98bf33e5dd7274e7cef202ecfb5031401f9b6205`.

Test: Na Studio w `/tmp/ade-622-47a0/` logi `opscheck559-core.log`, `opscheck559.log` oraz `chat559/{indexB559,indexBytes559,telemetry559,startupB559}/log`. Filtry Rust obejmowały store i diagnostics. W Playwright użyto migration.e2e.ts i diagnostics.e2e.ts z osobnymi katalogami domowymi.

Wynik: 300 testów ade-core zaliczonych, 5 pominiętych. Wybrany zestaw Tauri 798/798. Poszczególne scenariusze w oknie i terminalu poniżej.

- OPS-07. QuotaB559, 3/3 oraz 1/1 po dodaniu porównania bajtów. Kompaktowanie po zmianach i dwóch startach zachowało surowe bajty nieznanej sesji i projektu oraz cały plik historii. Nieznana historia nie pozwoliła wysłać wiadomości. Ustawienia tylko do odczytu odrzuciły zapis. Próby Rust objęły CRC32, blokadę, podmianę otwartego pliku, przerwany zapis w kolejce z zachowaniem zatwierdzonego prefiksu, kopię .corrupt i nieudaną kopię zostawiającą oryginał. Dwóch piszących zachowało swoje zmiany ustawień, a nieudana podmiana usuwała własny plik tymczasowy.
- OPS-13. Recover559, 2/2. Testy obejmują pierwszeństwo DO_NOT_TRACK, wyłączenie przez CI i ustawienia zarządzane, odmowę przez T3CODE_TELEMETRY_ENABLED=false nawet przy AGENT_TELEMETRY_ENABLED=1 oraz brak skutku włączenia telemetrii przez zmienną innego programu. Wyłączenie blokuje także listę raportów.
- OPS-16. Recover559, 1/1 po poprawieniu selektora startowego w sterowniku testu. Okno uruchomiło się bez poleceń sesji i bez utworzenia ustawień. Porównano bajty niezgodnego index.log po wyjściu, brak kopii .corrupt i treść przekazaną do testowej implementacji schowka. Wyjaśnienie nie zawierało pełnej ścieżki ani fragmentów dziennika. Schowek użytkownika pozostał nietknięty.
