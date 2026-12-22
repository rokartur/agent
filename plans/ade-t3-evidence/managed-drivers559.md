# Ograniczenia dostawców i źródła aktualizacji

Wiersze: CFG-23 (częściowo)

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio, macOS ARM64, updatePolicy559 i driversLimitWeb559.

Test: managed_drivers_constrain_catalog_commands_and_launch_edits, managed_channel_limits_apply_before_reading_any_feed_or_writing_user_settings oraz managed_feed_uses_the_mirror_even_when_the_index_names_github. Dzienniki w /tmp/ade-622-47a0/updatePolicy559.log, updatePolicy559-core.log i driversLimitWeb559.log.

Wynik: przeszło 1211 wybranych testów Tauri, 360 testów rdzenia (6 pominiętych) i 2749 testów interfejsu. Sprawdzono filtrowanie katalogu, kontrolę poleceń startowych i ograniczenia edycji profilu. Ograniczenia kanału obowiązują przed pobraniem indeksu i zapisem ustawień. Adres pakietu pozostaje na wskazanym serwerze lustrzanym także przy odnośniku GitHub w indeksie.

Wiersz pozostaje otwarty. Sam odczyt pola browserCookieImport nie dowodzi egzekwowania reguły. Pozostaje też pełna próba aktualizacji w interfejsie i na zdalnym hoście.
