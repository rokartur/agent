# Agent 0.1.138 i CLI 0.1.142 na Mac Studio

Stan z 20 grudnia 2026 r. Wydanie pozostaje wstrzymane na macOS, Windows i Linuksie. [Tabela odbioru](../ade-t3-parity.md) obejmuje 929 pozycji. Kontrola `parity.py --full` znalazła wszystkie 1887 kluczy i zakończyła się bez błędów. W trybie `--release` kontrola odrzuciła 803 pozycje, w tym 799 oczekujących na dowód i 4 zablokowane. Zweryfikowano 113 pozycji, a 13 wyłączono ze względu na zależność od T3 Connect. Kolumna czynności zawiera oczekiwane zachowanie i przypadek brzegowy. Kolumna miejsca wskazuje, gdzie powtórzyć próbę. Otwarty wiersz nie przesądza, czy funkcja działa.

## Źródła i odtworzenie

- Wzorzec T3 Code 0.1.18-nightly.20261220.6517, rewizja `3f4e5a218213c8885d9fe10f2c4478829385e5fc`. [Próby referencyjne](reference-6517.md) używają odrębnych profili.
- Drzewo robocze z lokalnymi zmianami przy HEAD `0f671972cccd99a23e75447e19194781da4b5e05`. Numery wersji wynikają z manifestów tego drzewa. Studio przechowuje listę 1570 sum plików ADE i CLI w `/tmp/ade-t3-6517.S7fUck/nav22/sources`. SHA-256 listy wynosi `6a6b5eb336de6380cbe0c876bef46d5ab6274e66faaef9622248ea8272743a70`. Lista pomija katalogi wynikowe i prywatną zawartość submodułu.
- `@rokartur/ui` 6.0.1, TanStack Virtual, Hotkeys, Query i Router. Prywatny submoduł `ade/assets/iconly` wskazuje `e6bd1bc567e0e42f2a71641daa9bb56f90afb799`. Kod publiczny ma wariant Lucide.
- Wszystkie podane niżej logi macOS są na Studio pod `/tmp/ade-t3-6517.S7fUck`. Pliki w katalogu tymczasowym mogą zniknąć po restarcie. Pakowanie odbywa się w odrębnym katalogu, z podpisem ad hoc. Nie wykonano publikacji ani notaryzacji.

## Kontrole

| Zakres | Wynik | Log |
|---|---|---|
| CLI, Rust 1.100.1 | 990 jednostkowych, 124 integracyjne i 6 usługi przeszło. 4 pominięte. Format i Clippy z ostrzeżeniami jako błędami przeszły. | `nav21-cli-green.log` |
| ADE i rdzeń | 270 i 408 przeszło, 6 pominiętych w rdzeniu | `nav21-rust.log` |
| Tauri w trybie debug | 1381/1381, format i Clippy przeszły | `nav22-rust.log` |
| Frontend | 2600/2600, format, lint i TypeScript przeszły | `nav22-web.log` |
| Mobilny Chromium z symulowanym hostem | 24/24 na froncie nav21. Brak dowodu z fizycznego telefonu. | `nav21-mob-e.log` |
| Duży diff, operacja Git na wirtualizowanej liście, duży plik, ZIP, duplikowanie karty | 5/5 w paczce nav21 | `studio-nav21-diff.log` |
| Pokrycie i bramka wydania | 0 błędów struktury, 803 otwarte warunki wydania | `parity22.log` i `nav22-gate.log` |

Test CLI odtworzył odmowę kolejnego transferu, gdy inny proces odziedziczył deskryptor rezerwacji. W próbie `nav21-lock-red.log` druga rezerwacja została odrzucona już po zakończeniu pierwszej. Po jawnym zwolnieniu blokady ten sam test przeszedł. Nowy właściciel nadal blokuje trzeci transfer. SHA-256 binarki `agent-cli/agent-nav22` wynosi `16a3bff07e8cb419d190740b2ea5d9a98379cfb2703562d7556581d6658dd554`.

## Próby paczki nav22 na macOS

Archiwum ADE-macos-arm64.zip ma SHA-256 `dfd58d08d3c4e9f9aba35b2dcc546eb9e5d98f88d42a278996a9198a24b97251`, a plik wykonywalny `97047a4e2a8750ce8bfc19db872c759ffa7071e3ae96db832e1dee961ce631bf`. Kontrole podpisu ad hoc i integralności archiwum przeszły. W trybie release przeszło 1381/1381 testów Rust (`nav22-release.log`). Playwright przeszedł 9/9 prób dostępu i MCP oraz 6/6 prób z CLI i testowym dostawcą. W przeglądarce przeszło 14/16. Po awarii strony panel ponowienia pojawił się przed trzema automatycznymi próbami. Czyszczenie domyślnego profilu po zamknięciu jego kart kończyło proces aplikacji. Powtórzenie z zapisem przed zamknięciem programu potwierdziło, że proces znikał podczas operacji (`studio-nav22-profile-diag.log`). Paczki nav22 nie należy używać do pracy.

## Pomiary na Studio, 120 Hz

Próbka diagnostyczna z `nav22-bench-diagnostic.log`. Średnie obciążenie z minuty wynosiło na początku 3,58 przy wymaganym wyniku poniżej 2,5. Dla każdej paczki wykonano trzy uruchomienia z `--bench-start` oraz po jednej próbie `web/bench/run.ts` dla ośmiu sesji i terminali. Źródłem wartości dla bazy jest paczka z SHA-256 `0cad8ff7f52bf540a9161a1303a5053641146c52a8589765a0cf872d5aaaae53`.

| Pomiar | Baza | nav22 | Limit |
|---|---:|---:|---:|
| Pierwszy obraz, ms | 823, 754, 765 | 947, 765, 678 | 510 (mediana) |
| CPU przez minutę bezczynności, s | 2,94 | 3,59 | 2,4 |
| Odstęp klatek p95 dla sesji, ms | 10,1 | 10,1 | 10,2 |
| Szczyt RSS dla sesji, MB | 955,6 | 905,5 | 1000 |
| Odstęp klatek p95 terminala, ms | 9,7 | 9,9 | 10,2 |
| Szczyt RSS terminali, MB | 1099,5 | 1039,5 | 1150 |
| Echo klawisza p95, ms | 6,0 | 6,7 | 11,1 |

Obie paczki przekroczyły budżety startu i bezczynności w tej próbie. Użytkownik może dłużej czekać na okno i szybciej zużywać baterię. Na spokojnej maszynie powtórzyć `ADE_BENCH_APP=tauri bash scripts/bench.sh --packages "$base" "$candidate"` z katalogu ade, podając bezwzględne ścieżki do dwóch pakietów Agent.app.

## Przeszkody wydania

| Obszar | Wpływ i odtworzenie | Następna kontrola |
|---|---|---|
| CEF na wszystkich systemach | `ade/scripts/check-cef.py` w `nav22-cef.log` wykazał Chromium 156.0.8078.96 przy stabilnym 159.0.8154.112 na Linuksie i 159.0.8154.113 na macOS i Windows. Nie ma potwierdzenia aktualności poprawek dla treści otwieranych w aplikacji. | Najnowszy sprawdzony `tauri-runtime-cef` 3.0.0-alpha.8 wymaga dokładnie cef 156.6.1. Samo wydanie cef-rs 158.1.1 nie spełnia tego wymagania. Sprawdzić zgodne wydanie środowiska i powtórzyć testy izolacji, klawiatury, obciążenia i instalacji zgodnie z CONTRIBUTING.md oraz ADR 0008. |
| Windows | Wcześniejsza paczka x86_64 ma SHA-256 `2a18274589c6b181dcde23f88d218314e67683f48162eae596c45508a9bceb75`. Studio nie ma dostępnej sesji Windows, a sterowanie UTM przez Apple Events zwróciło -1743. Nie ma dowodu izolacji procesów ani działania po instalacji. | Na Windows powtórzyć instalację, wybór powłoki po restarcie (SET-30), uruchomienie WSL i ograniczenie polityką (HOST-08), zamknięcie drzewa procesów i komunikację AF_UNIX (OPS-17). |
| SnapShot na macOS | Próba przechwycenia okna TextEdit zatrzymuje się przed otwarciem dokumentu, ponieważ Studio nie udziela procesowi dostępu do nagrywania ekranu. Nie potwierdzono poprawnego obrazu załącznika. | Powtórzyć VOX-12 w sesji z dostępem do obrazu i dostępności na dwóch testowych dokumentach o podobnych tytułach. |
| Linux | Poprzedni test S13 wykazał, że po otwarciu drugiego okna klawiatura może trafiać do niewłaściwego okna w IceWM i Fluxbox. | [Powtórka S13 i pomiar bezczynności](linux-window.md) na paczce z ocenianych źródeł. |


## Kolejne próby na Mac Studio

Na nav23 ponowienie awarii karty i czyszczenie profilu nadal zawodziły. Ślad z `studio-nav23-debug.log` wykazał, że proces kończył się w czasie czyszczenia danych. W nav24 aplikacja używa osobnej pustej strony w wybranym profilu i czeka na odpowiedzi Chromium na oba żądania usunięcia. Strona nie ma dostępu do uprawnień użytkownika. Próba izolacji ciasteczek, czyszczenia domyślnego profilu, usunięcia drugiego i ponownego otwarcia programu przeszła w `studio-nav24-browser.log`. Pierwsze uruchomienie całej grupy przeszło 14/16. W dwóch przypadkach zgłoszenie błędu pojawiało się za wcześnie po awarii lub po wybraniu Stop. Trzy powtórzenia obu prób z dodatkowym logowaniem przeszły, co nie rozstrzyga przyczyny.

Paczka macOS nav24 ma SHA-256 `13cebf8b4155baa9c32de2ffaeeeabc7c4a2dc31b00d938aadfb7a213e3bb697`. Przeszło 1381/1381 prób debug, 2600/2600 prób frontendu, 9/9 prób dostępu i MCP oraz 6/6 prób z CLI. Po dwóch cyklach rozgrzewki i pięciu cyklach otwierania plików, podglądów i terminali liczba procesów potomnych pozostała na poziomie 5, subskrypcji 26, dokumentów 49 i nasłuchów JS 517. Deskryptory całego drzewa zmieniły się z 222 na 223, RSS z 886496 na 751168 KiB. Próba wymuszonego zakończenia i przywrócenia szkicu przeszła. To krótka próbka, dalsza obserwacja jest potrzebna do oceny długiej sesji. Log `studio-nav24-stability.log` zawiera również dwie uwagi axe do separatora i nazwy przycisku wyboru przestrzeni roboczej.

W testach Rust przy równoległych kompilacjach wystąpiły pojedyncze niepowodzenia testowych procesów nagrywania, logowania i zmiany rozmiaru terminala. Dla ostatniego próba nav23 odczytała po zmianie rozmiar 24 × 80 zamiast 30 × 100. W kolejnej próbie jeden skrypt odczytuje rozmiar po obu stronach zmiany. Proces powłoki nie wraca między odczytami do wyświetlania znaku zachęty. Pozostałe limity i wymagania testów zachowano. Powodzenie przy dwóch wątkach nie wyjaśnia wszystkich wcześniejszych niepowodzeń.

## macOS ARM64, nav25

Paczka `nav25/dist/tauri/ADE-macos-arm64.zip` (155 MB) ma SHA-256 `765f0c745ee04d61a8caf5988e9f6534e726aa4528dcf743a3e840e3cee0ded2`, a plik wykonywalny `bce731c59f00ed5bff280424d774e8d8c7e9fc804e1c83dfdbcbd23b767d1768`. SHA-256 manifestu 1570 plików `nav25/sources` wynosi `54bd310770136a001ba84bc76ecc12a432b5b121f69b4cd6966cc0939b36ad1b`. Rewizja bazowa i submoduł są te same co w nav22. Zmiany po sporządzeniu manifestu w obsłudze widoczności okna i usuwania katalogów przed startem CEF dotyczą wyłącznie Linuksa.

- `nav25-package-verify.log` potwierdza podpis ad hoc, zawartość ZIP i zgodność sum programu i archiwum. Uruchomienie na Studio po rozpakowaniu w katalogu paczki to `open /tmp/ade-t3-6517.S7fUck/nav25/dist/tauri/Agent.app`. Do testów użyto odrębnych katalogów domowych.
- `nav25-web.log` obejmuje format, lint, TypeScript i 2600/2600 testów. W `nav25-rust.log` są format, Clippy i 1382/1382 próby debug z dwoma wątkami. Nowy test sprawdza zatrzymanie przed zdarzeniem rozpoczęcia nawigacji i późne błędy poprzedniej strony.
- `studio-nav25-browser.log` obejmuje 16/16 prób z paczki. Po awarii strona proponuje ręczne wznowienie dopiero po decyzji, że wyczerpała próby. Test czeka na potwierdzenie awarii przez Chromium. `studio-nav25-repeat.log` obejmuje 9/9 powtórek odzyskiwania karty, zatrzymywania ładowania i czyszczenia profili z restartem.
- `studio-nav25-ax.log` obejmuje 5/5 prób. Axe sprawdził obszar sesji w jasnym i ciemnym motywie. W obu nie wykazał poważnych ani krytycznych naruszeń. Osobno sprawdzono zmianę obszaru roboczego przy 720 i 1100 px, wybór repozytoriów i zgodę na uruchomienie polecenia. Do oceny pozostała m.in. praca z czytnikiem ekranu.

### Obraz

W `nav25-home-visual-counts.log` są wyniki ImageMagick AE dla strony startowej i pustej rozmowy bez projektu, obu motywów i obszarów roboczych 720 × 620, 1100 × 780 i 1440 × 900. Nazwy plików na Studio mają postać `nav25-{home,scratch}-{compact,default,wide}-{light,dark}-{pair,overlay,difference}.png`. Znormalizowana różnica wynosi 0,000387–0,000805 dla startu i 0,001323–0,002359 dla rozmowy. Nie maskowano pikseli. Widać markę Agent i inne symbole z zestawu Iconly. W rozmowie pojawia się też etykieta Permissions zamiast Full access. Kontrolka powinna opisywać rzeczywisty poziom zgody, dlatego wymaga porównania na profilach z tym samym ustawieniem. Dalszej kontroli wymagają rasteryzacja tekstu, przycisk wysyłania, długie historie, strumień, formularze, komunikaty błędów, menu, diff i terminal. Wyniki nie potwierdzają zgodności 1:1 całego interfejsu.

### Wyniki końcowe macOS nav25

Przeszły formatowanie, Clippy, 1382/1382 testów Rust w trybie debug i 1382/1382 w release (`nav25-rust.log` i `nav25-release.log`) oraz 2600/2600 testów frontendu. Playwright zakończył 48 uruchomień powodzeniem. Obejmują one 16 testów przeglądarki i kart, 9 powtórek, jedno porównanie wizualne z 12 parami obrazów, 5 prób dostępności i przestrzeni roboczej, 2 stabilności, 9 dostępu i MCP oraz 6 z prawdziwym CLI i kontrolowanym dostawcą. Po dwóch cyklach rozgrzewki i pięciu cyklach pracy nadal było 5 procesów potomnych, 26 subskrypcji, 49 dokumentów, 1541 węzłów i 517 nasłuchów. Liczba deskryptorów w drzewie procesów zmieniła się z 222 na 223, w procesie głównym ze 122 na 124. RSS drzewa spadł z 889312 do 754400 KiB. Krótka obserwacja nie wyklucza wycieku podczas długiej pracy.

W `nav25-bench-diagnostic.log` obciążenie przed próbą przekraczało limit spokojnej maszyny. Mediana startu dla bazy wyniosła 907 ms, dla nav25 767 ms (1011, 767, 751). CPU na minutę bezczynności wyniosło odpowiednio 2,34 i 3,29 s. Przy progach 510 ms i 2,4 s wynik nav25 wymaga dalszej diagnostyki. Odstępy klatek p95 dla sesji i terminala wyniosły 9,3 i 9,9 ms, echo klawisza p95 6,4 ms. Należy powtórzyć pomiar obu paczek bez innych obciążeń.

## Linux ARM64 nav26 i powtórzenie odbioru

W paczce nav25 po ponownym uruchomieniu Chromium odtwarzało usunięty katalog profilu (WEB-06). W odizolowanym środowisku testowym zmiana samego `profile.last_used` na `Default` przed ponownym otwarciem aplikacji wystarczyła do przejścia testu (`nav25-linux-fix.log`). W nav26 aplikacja na Linuksie sprawdza ten wpis przed startem CEF, po przekazaniu żądania istniejącej instancji i otwarciu magazynu. Zmienia go wyłącznie dla usuniętego nazwanego profilu z pasującym katalogiem w bieżącym katalogu danych CEF. Do odtworzenia służy test `profiles keep their cookies apart` w `ade/web/e2e/browser-web.e2e.ts`.

Studio zbudowało archiwum `ADE-linux-aarch64.tar.gz` w Kiri przy użyciu skryptu pakowania dostosowanego do nazw ARM64. SHA-256 paczki wynosi `88ec88247131c982978b3643de602c4fda14d6fe1d912d415349a727b58daf72`, identyfikator wejścia `2245f74c8028667962b93e417aab14d9b35dcd3b2246a1f772bd7e54f7ad99af`. Kontrola sumy przeszła na Studio. Po utworzeniu migawki źródeł rozszerzono konfigurację kompilacji testu profilu na inne platformy. Na macOS `nav26-mac-rust.log` zawiera 1382/1382 prób debug, a `nav26-profiles.log` potwierdza formatowanie, Clippy i 8/8 prób profilu z nowym przypadkiem zachowania innych ustawień. Wspólny kod inicjalizacji przekazuje teraz wcześniej utworzony kontekst Tauri. Archiwum macOS nav25 poprzedza tę zmianę.

Ponowna kontrola `parity26.log` potwierdziła 1887/1887 kluczy. Kontrola wydania `nav26-gate.log` zakończyła się kodem 1. Spośród 803 otwartych pozycji 70 dotyczy paska bocznego i projektów, 68 okna, menu i uruchamiania, 53 ustawień CLI, 48 transkryptu i wiadomości, 46 agentów i dostawców, a 43 kompozytora. Te liczby opisują stan dowodów, a nie czas implementacji. Na Windows brakuje środowiska do prób SET-30, HOST-08 i OPS-17. Na macOS brak zgody na przechwytywanie ekranu blokuje VOX-12.
