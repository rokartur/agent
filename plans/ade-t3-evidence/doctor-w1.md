# Naprawa magazynu po migracji i przy małej ilości miejsca

Kontrakt i odpowiedniki T3 Code opisuje [doctor.md](doctor.md). Tu są przebiegi na spakowanej aplikacji.

## OPS-06

Wiersz: OPS-06

Data: 2026-12-23

Rewizja: `9f773847` (doctor i testy), aplikacja z kodu `1b16620f`. Studio, macOS 27, ARM64, Agent.app 0.1.138, build debug z podpisem ad hoc, plik `ade-tauri` SHA-256 `d00b39f350dc30965d81d6b75279a1947887d2d14cc20d88b03806f67406147d`. Przebieg z indeksem 1 GiB zrobiono na wcześniejszym buildzie `79d4546c…` z `e00707d9`; kod doctora jest w obu ten sam.

Test: `ADE_E2E_PORT=46600 ADE_TEST_FULL_DISK=hfs bunx playwright test environments.e2e.ts provider-maintenance.e2e.ts doctor.e2e.ts migration.e2e.ts`; `report::tests::reclaim_is_recommended_from_a_gibibyte_or_past_four_records_for_each_listed_one`; jednorazowy skrypt z indeksem 1 GiB.

Wynik: potwierdzone. doctor.e2e.ts 5/5, migration.e2e.ts 17/17, ade-tauri 1630/1630, oba przebiegi z indeksem około 1 GiB zgodne z oczekiwaniem.

Migracja i `--fix`, test `a GPUI store migrated by the app…`:

1. Magazyn wydania GPUI 0.1.123 z zapisanym układem. Aplikacja go otwiera, a pierwsza zmiana układu tworzy `index.log.pre-migration` z niezmienionymi bajtami starego indeksu.
2. Aplikacja zamknięta. Do indeksu dochodzi 12 zapisów tytułu.
3. `ade-tauri doctor --dry-run` zaleca „Reclaim index space” i kończy „Dry run: nothing changed.”. Wszystkie pliki mają te same bajty.
4. `ade-tauri doctor --fix` odzyskuje miejsce i zostawia `index.log.pre-repair` równy staremu indeksowi. Kopia `.pre-migration` ma te same bajty.
5. Aplikacja otwiera się z tytułem „Renamed 12” i całą historią. Kopia dalej jest nienaruszona.

Próg 1 GiB na prawdziwych plikach. Indeks ma 4 rekordy jednej sesji, więc drugi próg, ponad 4 rekordy na żywy, nie działa:

| Do odzyskania | `--dry-run` | `--fix` |
|---|---|---|
| 3 × 340 MiB = 1020 MiB | bez zalecenia | „No recommended repairs; nothing changed.”, suma indeksu ta sama |
| 3 × 342 MiB = 1026 MiB | „(recommended)” | 1 075 840 080 B → 276 B; `.pre-repair` równy staremu indeksowi, `.pre-migration` bez zmian |

Miejsce, test na prywatnym obrazie dysku 16 MiB: indeks 6 MiB potrzebuje 13,2 MiB (kopia i nowy plik z zapasem 10%), a wolnego jest mniej. `--fix` kończy się kodem 1 z „Repairing needs 13.… MiB of free disk space”, a wszystkie pliki zostają bez zmian. Indeks o połowę mniejszy naprawia się na tym samym obrazie.

Różnica wobec T3 Code: okno nie ma „Restart and reclaim”. Podaje dokładne polecenie do skopiowania, bo naprawa indeksu wymaga zamkniętego Agenta.

Symulowane: treść magazynów, w tym układ dopisany do danych wydania 0.1.123 i duże rekordy. Aplikacja, `doctor`, pliki i obraz dysku były prawdziwe.
