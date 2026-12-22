# Dziedziczenie ustawień projektu

Wiersze: CFG-05

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi. Studio, macOS ARM64, LayerWidth559.app. SHA-256 programu `55ab857dff6c579b02a85491308996d3d796cf470e2328491acb1cd994ca3bf6`.

Test: `bun run e2e e2e/settings.e2e.ts` w podpisanej aplikacji, następnie oba scenariusze CFG-05 ze zrzutami panelu. Dzienniki na Studio w `/tmp/ade-622-47a0/chat559/resetScopeD559/log` i `/tmp/ade-622-47a0/chat559/scopeShotsB559/log`.

Wynik: 11/11 oraz 2/2 w powtórce. Ustawienie tunelu można zmieniać tylko na urządzeniu. Z listy dwóch projektów otwarto drugi. Próba resetu z nieaktualną listą została odrzucona. Po „Reset all” oba projekty odziedziczyły 120 minut. Nieznane klucze w settings.json przetrwały zapis. Dla trybu wątku sprawdzono kolejno pierwszeństwo projektu, urządzenia, t3.json i wartości domyślnej. Plik repozytorium po resecie był identyczny bajt po bajcie.

Porównanie z T3 Code 0.1.18-nightly.20261220.6517 obejmowało `SettingInheritance.tsx` i rozmiar md z `ui/popover.tsx`. Po zmianie z 18 na 20 rem pomiar Playwright potwierdził 320 px CSS. W katalogu scopeShotsB559 obraz overrides.png pokazuje oddzieloną listę projektów z wartościami 5 i 15 oraz „Reset all”. Na chain.png spośród czterech warstw tylko t3.json ma wyróżnienie i znacznik wyboru. W lokalnym oknie warstwa środowiska ma nazwę „This device”. Obsługa wielu środowisk pozostaje w CFG-04.

Na Studio przeszły TypeScript, oxlint i 2755 testów Vitest (layerFinalWeb559.log). Test `resetting_overrides_checks_the_list_and_preserves_unrelated_project_keys` przeszedł na macOS w zestawie 362 testów rdzenia (6 pominiętych, 114 poza filtrem) i w kontenerze Ubuntu ARM64 w zestawie 464 testów (5 pominiętych). Dzienniki layerFinal559-core.log i linuxCore559/coreG.log zawierają wyniki tych prób.
