# Linki agent:// otwierane przez system

## WIN-20

Wiersz: WIN-20
Data: 2026-12-24
Rewizja: 0e5d347d w CI na macOS i Ubuntu 24.04, 1bd2e805 w CI na Windows Server 2025. Wcześniej na Studio kod aplikacji 4fd453a97e46631edc2414ea7fb38465e461bd20, testy 9c6c0f3a6d58793955f04711080e194280900ef8 na macOS i 9c63f4497bc84dfa1154b872d9c23de0580ca7a3 na Linuksie (różni je formatowanie i sprzątanie po teście na macOS). ADE 0.1.138.

- macOS 27.3 ARM64 na Studio, pakiet debug `Agent.app` podpisany ad hoc. SHA-256 programu `ade-tauri`: `a3d5fe39de031cb9468a74d96acffd4b41df306184dd0c890398d389b06e0937`.
- Ubuntu 24.04 ARM64 w kontenerze bez sieci, pakiet release `ADE-linux-aarch64.tar.gz`. SHA-256: `d6846af6519f442e0db3aed0c43341015657cf26a290caf3818a044db19a3c36`.

Wynik: przeszło na macOS, Linuksie i Windows.

Test: `e2e/os-links.e2e.ts` oraz `e2e/desktop-links.e2e.ts` w `ade/web`, `desktop::scheme::tests` i `desktop::tests::a_users_launch_registers_links_and_a_test_or_a_developers_build_does_not` w ade-tauri, `windows_starts_the_app_with_the_link_and_follows_it_when_it_moves` w ade-core.

### Luka

W kodzie sprzed zmiany aplikacja Tauri zgłaszała schemat tylko przez Info.plist na macOS. Na Windows i Linuksie nic nie wskazywało systemowi programu dla `agent://`. Link parowania z kodem jednorazowym pomijał kod i proponował dodanie komputera po nazwie Tailscale.

### Link otwarty przez system

Test uruchamia aplikację, a potem oddaje linki systemowi. Aplikacja działająca przejęła wszystkie i nie powstało drugie okno.

1. `agent://threads/b` i `agent://threads/a` przełączyły rozmowę.
2. `agent://new?prompt=…` utworzył sesję z tekstem w szkicu. Nic nie zostało wysłane.
3. `agent://pair` z kodem pokazał pytanie „Link the computer at http://127.0.0.1:9?”. Test wybrał Cancel.
4. Po zamknięciu aplikacji `agent://threads/b` uruchomił ją i otworzył sesję B, choć ostatnio na wierzchu była A.

Na macOS linki dostarczał `open -a`, 5/5 przebiegów (od 11,0 s do 17,9 s). Na Linuksie `xdg-open` 1.1.3, 4/4 przebiegi (od 5,9 s do 8,3 s).

macOS oddaje schemat aplikacji, która go deklaruje i była otwarta ostatnio, bez względu na `LSHandlerRank`. Sprawdziła to osobna próba na trzech pustych aplikacjach z własnym schematem. Kopia testowa ma więc własny identyfikator `com.rokartur.agent.e2e-links` i nie deklaruje schematu, a link trafia do niej po ścieżce. Deklarację `agent` test odczytuje z Info.plist właściwego pakietu. Domyślny program dla `agent://` po teście był ten sam co przed nim.

### Rejestracja na Linuksie

Zwykłe uruchomienie pakietu, bez portu testowego i z pustym HOME, zapisało `com.rokartur.agent.links.desktop` i ustawiło go jako domyślny dla `x-scheme-handler/agent`. Wcześniej `xdg-mime query default` nie zwracał nic. Program leżał w katalogu `My Apps`, więc ścieżka ze spacją jest w `Exec` w cudzysłowie. Druga próba z tą samą ścieżką otworzyła `agent://new?prompt=from+gio` przez `gio open`: w indeksie przybyła sesja i nadal działał jeden proces aplikacji.

### Link parowania z kodem

Obie strony to ta sama aplikacja na osobnych katalogach domowych i adresie 127.0.0.1. Test przeszedł na macOS w 11,7 s i na Linuksie w 12,4 s.

1. Drugi komputer utworzył kod w Settings → Environments → Linked environments → Invite… i skopiował link przyciskiem Copy pairing link.
2. Cancel nie zużył kodu i nie włączył połączonych środowisk na tym komputerze.
3. Link computer włączył je, wymienił kod i zapisał połączenie z dostępem Ask. Druga strona pokazała jedno połączenie przychodzące i komunikat, że kod już nie działa.
4. Ponowny ten sam link nic nie zrobił. Po przeładowaniu strony aplikacja zapytała jeszcze raz, a zużyty kod został odrzucony. Liczba połączeń się nie zmieniła.
5. Nieczytelny kod i adres `http://192.168.1.20` odrzucono bez pytania.

Połączenie powstaje wprost z adresem z linku. Agent nie ma usługi Connect i żaden krok do niej nie prowadził.

### Pozostałe testy

Pliki `desktop-links`, `desktop` i `linked-hosts` przeszły na macOS 27/27. Na Linuksie razem z `os-links` i `primary-paste` 29 testów przeszło, a jeden przeznaczony dla macOS i Windows został pominięty.

### Powtórka na końcu gałęzi

Późniejsze zmiany przeniosły podnoszenie okna z kolejki linków do miejsc, które ją zasilają, dlatego testy powtórzono na kodzie 3859c61cb59fc5080a9b9d83f4185513bee2cff6.

- macOS, program `ade-tauri` o SHA-256 `a4173e872c2511ad37a72743c76bd140425dfeed6453c7a0c96b6abe3201b85b`: `os-links` 1/1 (10,4 s), a `desktop-links`, `desktop` i `linked-hosts` 27/27.
- Linux, pakiet o SHA-256 `37c390a821e8f26b3f115465f50361dacbc8d0cc4dbbaa89f5389d0c4189ab09`: `os-links` 4/4, `desktop-links` 13/13. W `linked-hosts` jeden test nie przeszedł, bo aplikacja przy dużym obciążeniu maszyny nie odpowiedziała na połączenie CDP w 15 s. Powtórzony plik przeszedł 12/12.

### Co było symulowane

- Sesje obsługuje wbudowany agent testowy, a schowek przy kopiowaniu linku jest w pamięci strony.
- Rejestrację w testach e2e włącza `ADE_DESKTOP_REGISTER_LINKS=on`. Bez tej zmiennej aplikacja z portem testowym nie rusza ustawień systemu.
- Drugi komputer to drugi proces na tej samej maszynie, nie osobny sprzęt.

### Windows i powtórka w CI

Na Windows aplikacja wpisała klasę `agent` do `HKCU\Software\Classes`, a linki otwierało `start` z powłoki systemu. Kroki 1–4 były te same: działające okno przejęło linki do sesji, promptu i parowania, a po zamknięciu link uruchomił aplikację z właściwą sesją. Test sprawdza wpis w rejestrze i usuwa go po sobie.

| Test | macOS i Ubuntu, 51427270660 | Windows, 51465713445 |
|---|---|---|
| „WIN-20: the system opens links in the running app and starts a closed one with its link” | przeszedł (9,9 s i 4,3 s) | przeszedł (7,3 s) |
| „WIN-20: a pairing link with a code links this computer to that one directly, once and only after a yes” | przeszedł | przeszedł |
| „WIN-20: a pairing link asks before it adds a computer, and an address is refused” | przeszedł | przeszedł |
| „WIN-19, WIN-21: a later launch hands its links to the running app; they wait until a page takes them, in order” | przeszedł | przeszedł |
| „WIN-20, WIN-21: links a launch is started with wait for the window and open in the order they came” | przeszedł | pominięty: test uruchamia aplikację skryptem powłoki |

Start zamkniętej aplikacji z linkiem sprawdza na Windows pierwszy test z tabeli. `windows_starts_the_app_with_the_link_and_follows_it_when_it_moves` przeszedł na Windows w `ade.yml` 51427270668, a `desktop::scheme::tests` i `a_users_launch_registers_links_and_a_test_or_a_developers_build_does_not` na trzech systemach w `tauri.yml` 51427270660.

### Pozostaje

Zwykły Windows 11: sprawdzono tylko obraz serwerowy z CI. Test zapisuje klasę `agent` w rejestrze użytkownika, więc na Windows działa tylko tam.
