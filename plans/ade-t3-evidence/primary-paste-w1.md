# Wklejanie środkowym przyciskiem

## WIN-08

Wiersz: WIN-08
Data: 2026-12-24
Rewizja: kod aplikacji 4fd453a97e46631edc2414ea7fb38465e461bd20, testy 9c63f4497bc84dfa1154b872d9c23de0580ca7a3. ADE 0.1.138. Przebiegi w CI: 0e5d347d i 1bd2e805.

- Ubuntu 24.04 ARM64 w kontenerze bez sieci, pakiet release `ADE-linux-aarch64.tar.gz`. SHA-256: `d6846af6519f442e0db3aed0c43341015657cf26a290caf3818a044db19a3c36`.
- macOS 27.3 ARM64 na Studio, pakiet debug `Agent.app`. SHA-256 programu `ade-tauri`: `a3d5fe39de031cb9468a74d96acffd4b41df306184dd0c890398d389b06e0937`.

Wynik: przeszło na Linuksie, macOS i Windows, razem z przypadkiem brzegowym.

Test: `e2e/primary-paste.e2e.ts` na Linuksie, `e2e/desktop.e2e.ts -g WIN-08` na macOS i Windows.

### Linux

Osobny Xvfb i `xclip` jako właściciel zaznaczenia PRIMARY. Każdy test przeszedł 3/3.

1. Bez ustawienia pulpitu aplikacja sama uznała wklejanie za włączone. Środkowy przycisk wstawił do kompozytora „Primary text ąę”. W terminalu wkleił polecenie, a po Enter powłoka zapisała plik kontrolny.
2. Z `gtk-enable-primary-paste=false` w ustawieniach GNOME kompozytor przyjął tylko wpisany tekst, a powłoka wykonała tylko wpisane polecenie. Wartość czytał prawdziwy `gsettings` z pliku w katalogu testu. Wcześniejszy test wymuszał odpowiedź zmienną.

### macOS

Test przeszedł 1/1 w 2,8 s.

1. W kompozytorze zaznaczono „selected words”, w schowku był tekst. Środkowy przycisk niczego nie wkleił i nie zmienił treści.
2. W terminalu po środkowym przycisku wpisano `echo typed > typed-proof`. Plik zawiera samo `typed`, więc przed poleceniem nie stanął żaden wklejony tekst.

Test nie zastępuje tekstu, który użytkownik ma w schowku.

### Powtórka na końcu gałęzi

Na kodzie 3859c61cb59fc5080a9b9d83f4185513bee2cff6 przeszły oba testy `primary-paste` na Linuksie (pakiet o SHA-256 `37c390a821e8f26b3f115465f50361dacbc8d0cc4dbbaa89f5389d0c4189ab09`) i oba testy WIN-08 z `desktop.e2e.ts` na macOS (program `ade-tauri` o SHA-256 `a4173e872c2511ad37a72743c76bd140425dfeed6453c7a0c96b6abe3201b85b`).

### Co było symulowane

Kliknięcia i klawisze wysyła protokół CDP, nie fizyczna mysz. Na Linuksie zaznaczenie pochodzi z X11, a pulpit GNOME nie działał: użyto tylko jego schematu ustawień.

### Przebiegi w CI, 2026-12-24

Paczki release zbudowane w tych przebiegach.

| System | Przebieg | Test | Wynik |
|---|---|---|---|
| Ubuntu 24.04 x86-64 | 51427270660, rewizja 0e5d347d | „WIN-08: middle click pastes X11 PRIMARY into the composer and terminal” | przeszedł, 1,9 s |
| Ubuntu 24.04 x86-64 | 51427270660 | „WIN-08: with primary paste off in GNOME's settings a middle click leaves both editors alone” | przeszedł, 2,0 s |
| macOS 26 arm64 | 51427270660 | „WIN-08: on macOS and Windows a middle click pastes neither the selection nor the clipboard, in the composer or the terminal” | przeszedł, 4,6 s |
| Windows Server 2025 x86-64 | 51427270660 | ten sam | przeszedł, 4,4 s |
| Windows Server 2025 x86-64 | 51465713445, kod 1bd2e805 | ten sam | przeszedł, 7,2 s |

Na Windows w kompozytorze zaznaczono „selected words”, a schowek zawierał tekst. Po środkowym przycisku treść się nie zmieniła. W terminalu po środkowym przycisku wpisane polecenie zapisało samo `typed`.

„WIN-08: where the desktop turns the middle-click paste off, a middle click pastes nothing” też przeszedł na trzech systemach. Odpowiedź pulpitu podstawia w nim zmienna.
