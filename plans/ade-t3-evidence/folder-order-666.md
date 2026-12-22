# Kolejność projektów i przenoszenie rozmów

Wiersze: BAR-12, BAR-57

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `5ac1ddb40f24f860402ce1762a68b973a646fae4f6ab7a57c9840807b42623dd`, programu `b7f7bb9f96b907974bdcc142056cb11a0c41778d858a191c34ec122b3c3db9d0`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Studio `/tmp/ade-663-ui/bar666r-check.log`, Playwright `e2e/sidebar-sections.e2e.ts` z filtrem `BAR-12|BAR-35|BAR-36|BAR-53|BAR-55`. Vitest `src/sidebar-model.test.ts` dodatkowo sprawdza oba kierunki przeciągania i granicę przypiętych folderów.

Wynik: Przeszło 6 testów w 26,3 s. Dwa foldery i trzy rozmowy zmieniły kolejność po przełączeniu z czasu aktualizacji na czas utworzenia. Ręczne przeniesienie folderu przetrwało restart. Upuszczenie rozmowy na własny folder nie wyświetliło okna ani nie zmieniło katalogu. Inny folder był wstępnie wybrany w Move to project, a zatwierdzenie zmieniło katalog rozmowy.
