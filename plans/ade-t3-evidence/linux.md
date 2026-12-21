# Linux: izolowane środowisko testów paczki

Wzorzec obejmuje `.github/workflows/tauri.yml` (zadanie Linux), ADR 0008, `ade/scripts/package-tauri.sh` i `plans/ade-t3-code-prompt.md`. Skrypt `ade-t3-6517-linux.sh` buduje paczkę `ADE-linux-*.tar.gz` w nieuprzywilejowanym kontenerze Docker na Mac Studio, a potem sprawdza w kontenerze pierwsze malowanie, piaskownicę CEF, klawiaturę, bezczynność, `bun run e2e`, bench i kontrole cargo. Nic nie jest publikowane, podpisywane ani wysyłane. W repozytorium powstał tylko ten plik.

Próby wykonano 20 grudnia 2026 r. na drzewie `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z lokalnymi zmianami (591 plików, odcisk drzewa `18348addd9672c91260214c01688963280ed38f5ce30d1ed83b8951490beaece`, dystrybucja web `1dd07c9bbd8935b9e31a9a07f687e157f4f87e880129727017b77a91d8550322`). Kopia robocza leżała w katalogu zadania na Studio, więc kolejna wersja wymaga nowego identyfikatora przebiegu (sekcja „Jak powtórzyć”).

## Wynik w skrócie

| Obszar | x86_64 (Rosetta) | arm64 (natywnie) | Ocena |
|---|---|---|---|
| `tauri build --no-bundle -- --locked` | OK, 4 min 55 s po wcześniejszym przebiegu, który zatrzymał się na Zig (zob. L-09) | OK, 10 min 52 s od zera, szczyt pamięci rustc 3,0 GB | zielone |
| `package-tauri.sh` | OK, 24 s, `ADE-linux-x86_64.tar.gz` 162,3 MB (170 191 652 B), 397,5 MB po rozpakowaniu, sha256 `ec0e650af9bd2799c6a7978788e4cccab364aef1f1ac897325638a5ff96cb28c` | OK po podmianie nazw x86_64 na aarch64, `ADE-linux-aarch64.tar.gz` 177,3 MB (185 934 296 B), 481,4 MB po rozpakowaniu, sha256 `7d16875f78a73efb4d5a936c98bb88a78c1b78fd1108d43480e9f8db5953c081` | zielone |
| `cargo fmt --check`, `clippy --all-targets --locked -D warnings`, `cargo test -p ade-tauri --release --locked` | OK, 26 testów, w tym `ipc::tests::bindings_match_the_rust_types` | nie uruchamiano | zielone |
| Piaskownica Chromium, bez wyłączania | warstwa 1 (przestrzenie nazw user, pid, net) działa, **warstwa 2 (seccomp-BPF) nie działa pod Rosetta** | obie warstwy działają, `chrome://sandbox`: „You are adequately sandboxed” | patrz L-07 |
| Pierwsze malowanie (budżet 510 ms) | 6364, 9548, 10372, 12508, 13483 ms | 1447, 1500, 1650, 1686, 2351 ms | czerwone, bez GPU i w kontenerze |
| Klawiatura bez menedżera okien (jak `xvfb-run` w CI) | 5 z 5 scenariuszy, paleta przyjmuje tekst | 5 z 5 | zielone |
| Klawiatura pod menedżerem okien (openbox) | **0 z 5** | **0 z 5** | **czerwone, L-01** |
| Bezczynność (budżet 2,4 s na 60 s) | 60,2 s, wątek główny przeglądarki w 100 % | 59,95 s, to samo | **czerwone, L-02, sygnatura #16189** |
| `bun run e2e` (108 testów) | 103 z 108 uruchomione w limicie 55 min: 72 zielone, 31 czerwonych. Reszta przebiegu `worktrees.e2e.ts` osobno: 10 z 10 | 103 zielone, 5 czerwonych w 8,9 min | patrz L-05 i L-06 |
| Bench `streams` (budżety: klatka p95 10,2 ms, RSS 1000 MB) | p95 1183 ms, RSS 1825 MB, CPU bezczynne 71,0 s | p95 66,6 ms, RSS 1475 MB, CPU bezczynne 59,9 s | czerwone |
| Bench `terminal` | nie startuje: „WebGL2 not supported” | to samo | L-03 |
| Lista apt z `tauri.yml` | brakuje `libatk1.0-0t64`, `libatk-bridge2.0-0t64`, `libatspi2.0-0t64` | | L-04 |

Liczby czasu i pamięci na x86_64 dotyczą emulacji Rosetta na procesorze Apple, bez GPU. Dla budżetów z `plans/ade.md` nie są miarodajne. Arm64 jest natywny, ale też bez GPU, w kontenerze z trzema rdzeniami. Obie kolumny służą do porównania wersji i do wskazania błędów logicznych, nie do rozstrzygania budżetów.

## Jak powtórzyć

Skrypt i pliki pomocnicze są w dodatku na końcu tego dokumentu oraz, dopóki nikt ich nie usunie, w `/tmp/ade-t3-6517-linux-S7fUck` na Studio. Powłoką logowania na Studio jest fish, więc polecenia przechodzą przez `ssh studio bash -s`.

```sh
# 1. Jednorazowo, z korzenia repozytorium, jeśli katalogu na Studio nie ma: odtworzenie plików z dodatku (sekcja „Pliki skryptu”).
tmp=$(mktemp -d)
python3 -I - plans/ade-t3-evidence/linux.md "$tmp" <<'PY'
import pathlib, re, sys
text, dest = open(sys.argv[1]).read(), pathlib.Path(sys.argv[2])
for m in re.finditer(r"<!-- file: (\S+) -->\n````[a-z]*\n(.*?)\n````\n", text, re.S):
    path = dest / m.group(1)
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(m.group(2) + "\n")
    path.chmod(0o755 if path.suffix == ".sh" else 0o644)
PY
rsync -a "$tmp"/ studio:/tmp/ade-t3-6517-linux-S7fUck/
# 2. Przebieg na kolejnej wersji. Kolejna wersja = nowy katalog źródeł i nowy identyfikator.
ssh studio bash -s <<'EOF'
cd /tmp/ade-t3-6517-linux-S7fUck
env ADE_LINUX_SRC=/ścieżka/do/checkoutu ADE_LINUX_RUN_ID=v2 \
  nohup bash ./ade-t3-6517-linux.sh >runs.v2.out 2>&1 </dev/null &
EOF
# 3. Postęp (wiersze „== stage … exit N”) i wynik (summary.md powstaje w fazie report).
ssh studio 'grep -E "== stage .* exit" /tmp/ade-t3-6517-linux-S7fUck/runs.v2.out | tail -5; tail -2 /tmp/ade-t3-6517-linux-S7fUck/runs.v2.out'
ssh studio 'cat /tmp/ade-t3-6517-linux-S7fUck/runs/v2/out/summary.md'
```

`ADE_LINUX_SRC` może być checkoutem Git (bierze się drzewo robocze, także niezatwierdzone zmiany) albo zwykłą kopią bez `.git`. W drugim przypadku rewizję czyta z pliku `source-head` obok kopii. Kopia nie może zmieniać się w trakcie migawki: skrypt liczy skróty plików przed i po `tar` i przerywa, jeśli drzewo się zmieniło.

Fazy domyślne: `snapshot web image probe build test checks deps report`. Wynik każdej fazy: `runs/<id>/out/<faza>/` (logi etapów, `stages.tsv`, wyniki JSON w `results/`), tabela zbiorcza w `runs/<id>/out/summary.md`. Czasy z pierwszego przebiegu na Studio:

| Faza | x86_64 pod Rosetta | arm64 natywnie |
|---|---|---|
| `image` (jednorazowo) | kilka minut | kilka minut |
| `build` | 5 min przy częściowo zbudowanych zależnościach, około 15 min od zera (10,5 min do błędu Zig i 5 min po poprawce) | 12 min od zera |
| `test` | około 65 min, z czego e2e około 60 | 15 min, z czego e2e 9 |
| `checks` | 6 min | nie uruchamiano |

Przydatne pokrętła (pełna lista w nagłówku skryptu):

| Zmienna | Skutek |
|---|---|
| `ADE_LINUX_TEST_ONLY="keyboard idle"` | w fazie `test` tylko te etapy (`firstpaint cef keyboard webgl viewport idle e2e bench`) |
| `ADE_LINUX_E2E_ARGS="thread.e2e.ts"` | tylko wskazane specyfikacje Playwright |
| `ADE_LINUX_E2E_TIMEOUT=7200` | limit etapu e2e w sekundach (domyślnie 7200) |
| `ADE_LINUX_PLATFORM=linux/arm64 ADE_LINUX_WORK=$PWD/arm64` | przebieg natywny na arm64, w osobnym katalogu roboczym |
| `ADE_LINUX_PATCH=plik.diff` | łatka stosowana tylko w kontenerze, do doświadczeń; podsumowanie ją oznacza |
| `ADE_LINUX_TEST_NETWORK=bridge` | tylko do ponowienia etapów testu na świeżym katalogu domowym (instaluje narzędzia raz) |
| `--phases "test checks"` z tym samym `ADE_LINUX_RUN_ID` | pomija migawkę, budowę webu i obraz; używa istniejącej paczki |

Sprzątanie własnych obiektów po przebiegu: `bash ./ade-t3-6517-linux.sh --phases clean` usuwa tylko kontenery i obrazy o nazwie zaczynającej się od `ade-t3-6517-linux-`. Z `ADE_LINUX_CLEAN_VOL=1` usuwa też `vol/` i pamięć podręczną Buna. Przy arm64 trzeba podać `ADE_LINUX_WORK` tak samo jak przy przebiegu.

Budżet dysku (15 GiB) liczy się dla jednej architektury naraz. Przebieg amd64 zajmuje 13 do 14 GiB w fazie `checks`. Przed przebiegiem arm64 trzeba usunąć `vol/` amd64 i odwrotnie.

## Zakres i limity

| Zasób | Granica |
|---|---|
| Maszyna | Mac Studio, 10 rdzeni, 32 GB, silnik Docker Kiri 0.3.2 (27.5.1, VM 4 CPU i 12 GiB). Kontekst `kiri` jest podawany przy każdym wywołaniu, globalny nie jest przełączany. |
| Kontener | 3 CPU, 8 GB bez swapu, 4096 procesów, `/dev/shm` 1 GB, `--init`, `--cap-drop ALL`, `no-new-privileges`, uid 1000, brak `--privileged`. |
| Seccomp | Domyślny profil moby 27.5.1 plus `clone`, `unshare`, `setns` i `chroot` bez wymogu uprawnień. Bez tego domyślny profil blokuje przestrzenie nazw, których potrzebuje piaskownica Chromium. `clone3` pozostaje wyłączony (`ENOSYS`) i Chromium wraca do `clone`. Profil jest pobierany z tagu moby równego wersji silnika. |
| Dysk | 15 GiB w `vol/` na dysku macOS. Silnik ma tylko około 8 GB wolnego, bo resztę zajmują cudze woluminy, więc cargo, CEF i toolchainy są w bind mountach. Strażnik na hoście mierzy `du` co 90 s i zabija kontener po przekroczeniu. Szczyt: 14,1 GB w `checks`. |
| Montowania | Wyłącznie `/in` (tylko do odczytu: migawka, dystrybucja web, skrypty) i pięć katalogów `vol/`. Katalog domowy Maca, `~/.npmrc`, `~/.ssh`, pęki kluczy i drzewo źródeł nie są montowane. |
| Sekrety | Migawka pomija pliki o nazwach przypominających sekrety (np. `ade/web/.npmrc`), a skaner przeszukuje resztę z pominięciem zmyślonych wartości z testów redakcji. Trafień: 0. Zmienne środowiska kontenera są logowane tylko z nazwami. |
| Sieć | `build` i `checks` mają sieć, jak CI (crates.io, github.com, ziglang.org, CDN CEF). `test` działa z `--network none`. |
| Cudze obiekty | Nie wykonano `prune`, zmian ustawień ani usunięć cudzych obiektów. Wszystkie moje kontenery, obrazy i katalogi mają prefiks `ade-t3-6517-linux`. W trakcie pracy pojawiały się i znikały cudze kontenery z obrazu `rscode-linux` (inna sesja), których nie dotykałem. Cudze obrazy i woluminy (`rscode-*`, `usagefleet-loadtest-*`, `buildx_*`, `ubuntu:22.04`, `postgres`, `oven/bun`, `moby/buildkit`) są bez zmian. |

## Odchylenia od CI i ich skutek

| Odchylenie | Powód | Skutek |
|---|---|---|
| x86_64 przez Rosetta na silniku arm64 | Studio ma procesor Apple, brak sprzętu x86_64 | czasy i CPU niemiarodajne, piaskownica warstwy 2 niesprawdzalna (L-07), e2e wolniejsze około 6 razy |
| Zig natywny aarch64 i opakowanie `ZIG` z `-Dtarget=x86_64-linux-gnu` | Zig x86_64 pod Rosetta kończy się `rosetta error: bss_size overflow`, a bez przypięcia celu `libghostty-vt-sys` buduje cel aarch64 z nagłówkami x86_64 (`gnu/stubs-32.h not found`) | zmienia tylko narzędzie hosta budowy, cel pozostaje x86_64, ale to nie jest dokładnie zestaw z CI (L-09) |
| Dystrybucja web zbudowana przez Buna na Studio, `beforeBuildCommand` wyłączony tylko dla tego wywołania | `@rokartur/ui` jest prywatny i nie może trafić do kontenera | w kontenerze nie ma `bun run lint`, `typecheck` ani `test` aplikacji, bo wymagają tego pakietu. Te kroki zostają na Macu. |
| Ikony Lucide zamiast Iconly | submoduł `rokartur/icons` jest prywatny | wygląd inny niż w wydaniu, funkcje te same |
| `app.e2e.ts:44` nie może przejść | test czyta `node_modules/@rokartur/ui/demos`, a pakietu w kontenerze nie ma | jeden z 108 testów zawsze czerwony w tym środowisku |
| `chrome-sandbox` bez setuid | zadanie CI robi `chown root` i `chmod 4755`, co wymaga roota w kontenerze | ścieżka setuid nie jest sprawdzana, sprawdzona jest ścieżka przez przestrzenie nazw użytkownika |
| Bind mounty z APFS | dysk silnika prawie pełny | system plików nie rozróżnia wielkości liter: opakowanie o nazwie `xvfb` zasłoniło `Xvfb` i wywołało nieskończoną rekurencję. Opakowanie nazywa się teraz `ade-xvfb`. Źródła zawierające ścieżki różniące się tylko wielkością liter zbudują się tu źle. |
| Brak D-Bus i GPU w kontenerze | typowe dla kontenera | w logach CEF błędy `dbus/bus.cc` i `DRI3`, bez skutku na wyniki poza WebGL (L-03) |

## Wyniki szczegółowe

### Środowisko

Linux 6.18.58, Ubuntu 24.04.5, cgroup `cpu.max 300000 100000`, `memory.max 8589934592`, `pids.max 4096`. `CapInh`, `CapPrm`, `CapEff`, `CapBnd` równe 0, `NoNewPrivs 1`, `Seccomp 2`, `max_user_namespaces 48189`, `unshare -Urn` działa. `docker inspect`: `privileged=false`, `capadd=[]`, `capdrop=[ALL]`, `oom-killed=false`, `nanocpus=3000000000`. Sonda sandboxu stockowego Chromium (Playwright, wersja 160) przeszła przed budową: renderery w osobnej przestrzeni nazw user i pid.

### Piaskownica CEF

Etap `cef` uruchamia pakiet z `--remote-debugging-port`, bez żadnych przełączników wyłączających piaskownicę, i czyta `/proc` całego drzewa procesów. Aplikacja nie przekazuje CEF przełączników piaskownicy (`SandboxPolicy::Auto`), a w logach nie ma komunikatu o utracie piaskownicy.

| | x86_64 pod Rosetta | arm64 natywnie |
|---|---|---|
| Potomne w osobnej przestrzeni user, pid i net | 5 z 8 | 5 z 8 (3 z dodatkowym filtrem, 2 pomocnicze) |
| Filtry seccomp: przeglądarka / potomne | 2 / 2 (żadnego dodatkowego) | 2 / 3 dla trzech potomnych |
| `chrome://sandbox` | `Seccomp-BPF sandbox: No`, `TSYNC: No`, „You are NOT adequately sandboxed” | `Seccomp-BPF: Yes`, `TSYNC: Yes`, „You are adequately sandboxed” |
| Chromium, V8 | 156.0.8078.96, 15.6.75.50 | te same |

Dwa procesy pomocnicze w przestrzeniach potomnych (jeden z `CAP_SYS_CHROOT`) nie mają dodatkowego filtru z założenia. Przeglądarka, proces sieciowy (`--service-sandbox-type=none`) i procesy `zygote` w przestrzeni przeglądarki nie są w piaskownicy tak, jak w Chromium na Linuxie. Licznik filtrów (`Seccomp_filters` w `/proc/<pid>/status`) odróżnia filtr Chromium od filtru kontenera, który sam ma `Seccomp: 2`.

### Pierwsze malowanie

Pięć uruchomień `ade-tauri --bench-start` pod `xvfb-run -s "-screen 0 1280x800x24"`, jak w `tauri.yml`. Wyniki w tabeli podsumowania. Na arm64 natywnie 1,4 do 2,4 s przy budżecie 0,51 s. Różnica między architekturami (około 4 do 8 razy) pokazuje, że większość wyniku x86_64 to emulacja. Pozostałe około 3 razy względem budżetu to brak GPU i trzy rdzenie kontenera, więc wynik dla Linuxa trzeba oceniać na sprzęcie CI, nie tutaj.

### Klawiatura (`kbd.mjs`)

Skrypt używa prawdziwej ścieżki X11: klawisze z XTEST (`xdotool key`), a o dotarciu do strony decyduje nasłuch `keydown` w stronie. Scenariusze zgodne z tauri-apps/tauri#16251 i #16351: S0 start bez aktywacji i bez kliknięcia, S1 aktywacja okna bez kliknięcia, S2 po kliknięciu w stronę, S3 fokus przechodzi do innego klienta i wraca przez aktywację bez kliknięcia, S4 po ponownym kliknięciu, a potem Ctrl+K i wpisanie słowa w palecie.

| Tryb | S0 | S1 | S2 | S3 | S4 | paleta |
|---|---|---|---|---|---|---|
| bez menedżera okien (jak `xvfb-run` w CI) | ✓ | ✓ | ✓ | ✓ | ✓ | ✓ |
| openbox (ICCCM i EWMH) | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |

Kontrole, które wykluczają błąd narzędzia, wszystkie w trybie openbox: `xev` w tym samym środowisku odbiera ten sam klawisz z XTEST, syntetyczny klawisz CDP dociera do strony, kliknięcie z XTEST daje w stronie trzy zdarzenia wskaźnika (`pointerdown`, `mousedown`, `click`), `_NET_ACTIVE_WINDOW` wskazuje okno aplikacji, a `xdotool getwindowfocus` zwraca okno najwyższego poziomu. Okno ma `WM_HINTS input=True` i protokół `WM_TAKE_FOCUS`. Wynik jest identyczny na x86_64 i arm64, więc to nie artefakt emulacji.

Doświadczenia z fokusem w trybie openbox: bezpośrednie `XSetInputFocus` (`xdotool windowfocus`) na oknie najwyższego poziomu **i** na każdym z dwóch dużych okien Chromium poniżej przepuszcza klawisz (4 z 4). Klawisze gubi więc tylko fokus nadany przez menedżer okien (aktywacja EWMH i `WM_TAKE_FOCUS`), nie strona, CDP ani sprzęt wejścia.

### Bezczynność

`idle.mjs` czeka 20 s, potem przez 60 s sumuje czas CPU każdego wątku całego drzewa procesów z `/proc`. Wątek główny przeglądarki (`ade-tauri`, tid równy pid) zużywa 59,93 do 60,07 s, czyli 100 % rdzenia, z 33 do 39 dobrowolnymi przełączeniami kontekstu w 60 s. Reszta drzewa razem poniżej 0,4 s. To sygnatura tauri-apps/tauri#16189 (`MessagePumpGlib` zwraca limit 0 przy `external_message_pump`). Na arm64 natywnie 59,95 s na 60 s, RSS 1178 MB (x86_64: 1538 MB). Budżet to 2,4 s.

### e2e

Playwright przez CDP, `bun run e2e` z `CI=1` i `ade-xvfb` (jak `xvfb-run` w CI), CLI zbudowany z `cli/` (`serve.e2e.ts` go wymaga). Zestaw ma 108 testów (liczba `test(` w plikach jest większa, bo część to pomocniki).

Na arm64 natywnie: 103 zielone, 5 czerwonych, 8,9 min. Na x86_64 pod Rosetta limit etapu (55 min w tym przebiegu) minął przy teście 103: 72 zielone, 31 czerwonych. Pięć niewykonanych testów to końcówka `worktrees.e2e.ts`. Ten plik uruchomiony osobno przeszedł 10 z 10 w 1,7 min, więc 4 jego czerwone wyniki z pełnego przebiegu były skutkiem zatrutego stanu po wcześniejszych przekroczeniach czasu. 26 z 31 czerwonych na x86_64 nie powtórzyło się natywnie. Mają jedną z dwóch postaci: limit testu 60 s (każdy test uruchamia aplikację, a malowanie trwa tu 6 do 13 s) albo niedeterministyczne asercje po wcześniejszym zawieszeniu (np. kontrast axe w `activity.e2e.ts:42`, w którym jasny tekst na ciemnym tle ma współczynnik 1,17, co wygląda na pomiar w trakcie przejścia CSS).

Pięć czerwonych na obu architekturach (z `results/e2e-errors.md`):

| Test | Błąd | Wskazówka |
|---|---|---|
| `app.e2e.ts:44` component page | `ENOENT scandir node_modules/@rokartur/ui/demos` | oczekiwane w tym środowisku, test przechodzi na Macu |
| `navigation.e2e.ts:41` back and forward | `strict mode violation: getByRole('button', { name: 'New thread', exact: true }) resolved to 2 elements`: przycisk „New session” z `aria-label="New thread"` w pasku bocznym i przycisk tytułu (`title="Rename"`) o nazwie „New thread” w nagłówku | selektor `create` nie jest zawężony do paska bocznego. Poprawka: `const sidebar = page.getByRole("complementary", { name: "Sessions" }); const create = sidebar.getByRole("button", { name: "New thread", exact: true });` (tak jak w teście z linii 3). |
| `navigation.e2e.ts:3` workspace overlay | po `Emulation.setDeviceMetricsOverride` na 720 px pasek boczny nadal widoczny | emulacja sama działa: `viewport.mjs` na świeżym oknie pokazuje `innerWidth 720`, `matchMedia('(max-width: 767px)')` prawdziwe i ukryty pasek. Przyczyną jest stan po przeciągnięciu uchwytu i `rail.dblclick()` na początku testu. Odtworzenie: `ADE_LINUX_E2E_ARGS=navigation.e2e.ts`. |
| `activity.e2e.ts:189` narrow window | po `setViewportSize(460)` i kliknięciu „Toggle main sidebar” brak przycisku `Notifications,` do końca limitu | ten sam mechanizm nakładki paska bocznego przy wąskim oknie co wyżej. Najpierw rozstrzygnąć `navigation.e2e.ts:3`. |
| `thread.e2e.ts:497` read aloud | `data-spoken` ma wartość pustą zamiast `reply 0`: atrapa `speak()` dostała pusty tekst | `read-aloud.ts:290` tworzy `SpeechSynthesisUtterance(text)`. Do sprawdzenia, skąd ten tekst jest brany na Linuxie (atrybut ustawiono, więc przycisk i atrapa działają, a pusty jest tekst odpowiedzi). |

### Bench

`bench/run.ts` jak w `scripts/bench.sh`: `ADE_FAKE_CHUNKS=2000`, 8 sesji ze strumieniem, potem terminal. `streams` (CPU bezczynne w 60 s, p95 klatki, RSS, CPU strumienia): x86_64 71,0 s, 1183 ms, 1825 MB, 40 s. arm64 59,9 s, 66,6 ms, 1475 MB, 25 s. Budżety: 2,4 s, 10,2 ms, 1000 MB. Pierwsza wartość to ta sama pętla co w sekcji o bezczynności. `terminal` nie startuje na żadnej architekturze: `the bench page failed: Error: WebGL2 not supported`.

### Zależności systemowe (`deps`)

Symulacja `apt-get -s install` listy z `tauri.yml` na czystym Ubuntu 24.04 porównana z pakietami, które dostarczają biblioteki linkowane przez `ade-tauri` i `libcef.so` (`ldd`, `dpkg -S`). Lista z CI nie przynosi: `libatk-bridge2.0-0t64`, `libatk1.0-0t64`, `libatspi2.0-0t64`. Obraz runnera GitHub ma je zainstalowane, więc CI tego nie zauważa. Pełna lista pakietów wymaganych w czasie działania: `out/test/results/runtime-packages.txt` (około 110 pakietów).

## Błędy i gotowe wskazówki

Priorytet: L-01 i L-02 blokują wydanie na Linuxie zgodnie z ADR 0008, L-03 do L-08 to poprawki w CI, testach i dokumentacji, L-09 do L-11 dotyczą samego środowiska.

### L-01. Klawisze nie docierają do strony, gdy fokus nadaje menedżer okien

Dowód: sekcja „Klawiatura” (0 z 5 pod openbox, 5 z 5 bez menedżera okien, identycznie na obu architekturach, kontrole wykluczają narzędzia). CI tego nie widzi, bo `xvfb-run` nie uruchamia menedżera okien.

Przyczyna (pewna co do miejsca, hipoteza co do mechanizmu): `tauri-runtime-cef` 3.0.0-alpha.8 na Linuxie ma toplevel GTK i obcego potomka X11 (`CefX11Host`, `src/platform/linux/window.rs`). Klawisz do strony trafia tylko wtedy, gdy fokus wejścia X ma okno Chromium (lub gdy zostanie wywołane `CefBrowserHost::SetFocus(true)`). Aktywacja przez menedżer okien ustawia fokus na toplevelu GTK, a nic w runtime nie przekazuje go dalej: jedyne wywołanie `host.set_focus(1)` jest w `webview.rs:1661` w ścieżce `Webview::set_focus`, a `WinitWindowEvent::Focused` w `runtime.rs:2316` tylko emituje zdarzenie.

Doświadczenie (łatka tylko w kontenerze, `patches/linux-webgl-and-focus.diff`, arm64): wywołanie `Webview::set_focus()` z obsługi `WindowEvent::Focused(true)` w `main.rs` sprawia, że **S0 przechodzi** (klawisze po starcie dochodzą), ale S1 do S4 nadal nie. Po kolejnej aktywacji przez menedżer okien (`windowactivate`) X przenosi fokus z powrotem na toplevel bez przejścia `Focused(false)` → `Focused(true)`, więc żadne zdarzenie nie przekazuje go Chromium.

Poprawka, która ma szansę zadziałać (nie sprawdzona): obsłużyć fokus na poziomie zdarzeń X lub GTK, nie `Focused` z winit: w `tauri-runtime-cef` połączyć się z kontrolerem fokusu toplevelu GTK (lub z `FocusIn` i `WM_TAKE_FOCUS` na jego oknie X11) i przy każdym wejściu fokusu wołać `host.set_focus(1)` aktywnego webview. Alternatywa: model „globally active” (WM_HINTS `input=False` plus `WM_TAKE_FOCUS`), w którym aplikacja sama ustawia fokus na potomku. Odnośniki zewnętrzne: tauri-apps/tauri#16251 i #16351. Do CI dodać zadanie z menedżerem okien: `apt install openbox xdotool x11-utils`, a `lib/kbd.mjs openbox` (w dodatku) jest gotowym testem: kończy się kodem 0 dopiero, gdy klawisze działają we wszystkich scenariuszach.

### L-02. Bezczynny wątek główny przeglądarki zużywa 100 % rdzenia

Dowód: sekcja „Bezczynność”, identyczny wynik natywny na arm64, więc to nie emulacja. Przyczyna po stronie zewnętrznej: tauri-apps/tauri#16189 (otwarte), poprawka w Chromium w recenzji (crrev.com/c/8829952) i cef#3002. `tauri-runtime-cef` ustawia `external_message_pump: 1` na stałe (`runtime.rs:3436`), więc aplikacja nie ma przełącznika. Wskazówka: nie zmieniać nic w aplikacji, a po aktualizacji CEF lub `tauri-runtime-cef` uruchomić `ADE_LINUX_TEST_ONLY=idle`. `lib/idle.mjs` kończy się kodem 0, gdy CPU nie przekracza 2,4 s na 60 s, i podaje `spinsLikeIssue16189` (wątek główny powyżej 50 % i poniżej jednego wybudzenia na sekundę).

### L-03. WebGL niedostępny bez GPU, `bench terminal` nie startuje

Dowód: `webgl.mjs` (etap `webgl`) i `cef.mjs`: `webgl2: false`, `webgl: false`. `SystemInfo.getInfo` podaje `webgl: disabled_off`, `gpu_compositing: disabled_software`, a urządzenie to `ANGLE (Mesa, llvmpipe ...)`. Dziennik: `ContextResult::kFatalFailure: WebGL2 blocklisted`. Przełączniki z wiersza poleceń nie działają: zwykła aplikacja ignoruje `argv` (`allow_chromium_command_line_args` jest domyślnie wyłączone), więc przełączniki trzeba nadać w `main.rs`.

Doświadczenia w łatce (arm64, wszystkie bez skutku): `enable-unsafe-swiftshader`, potem `ignore-gpu-blocklist` z `use-angle=swiftshader` (proces GPU kończy się `exit_code=139` trzy razy), potem `ignore-gpu-blocklist` z `use-gl=angle` i `use-angle=gl` (nadal „WebGL2 blocklisted”). Aplikacja nie przekazuje żadnego `--disable-gpu`, a drzewo procesów nie zawiera procesu GPU. Nierozwiązane.

Skutek ograniczony: testy terminala w e2e (`window.e2e.ts`, `serve.e2e.ts`) przechodzą natywnie bez WebGL, a `tauri.yml` nie uruchamia `bench terminal` na Linuxie. Gdy ten bench ma działać na Linuxie, trzeba sprawdzić na maszynie z Mesa i GLX, czy `ade-tauri` uzyskuje WebGL (np. `libgl1-mesa-dri` na runnerze) i dopiero potem decydować o przełącznikach.

### L-04. Lista apt w `tauri.yml` nie wystarcza poza obrazem runnera

Do wiersza `apt-get install` w zadaniu Linux dodać `libatk1.0-0t64 libatk-bridge2.0-0t64 libatspi2.0-0t64`. Te same trzy pakiety powinny trafić do opisu wymagań uruchomieniowych paczki. Pozostałe biblioteki, które paczka linkuje, są zależnościami przechodnimi listy z CI.

### L-05. `navigation.e2e.ts:41`: selektor nie jest zawężony

Poprawka w teście, dosłownie: zawęzić `create` do paska bocznego (tabela e2e wyżej, wiersz drugi).

### L-06. Pozostałe czerwone e2e na obu architekturach

Wiersze `navigation.e2e.ts:3`, `activity.e2e.ts:189`, `thread.e2e.ts:497` z tabeli e2e. Kolejność: najpierw `navigation.e2e.ts:3` (ten sam mechanizm co `activity.e2e.ts:189`), a przy `thread.e2e.ts:497` sprawdzić tekst przekazywany do `speak`. Każdy da się uruchomić pojedynczo na natywnym arm64 w kilkadziesiąt sekund: `ADE_LINUX_PLATFORM=linux/arm64 ADE_LINUX_WORK=$PWD/arm64 ADE_LINUX_RUN_ID=arm64 ADE_LINUX_TEST_ONLY=e2e ADE_LINUX_E2E_ARGS=navigation.e2e.ts bash ./ade-t3-6517-linux.sh --phases test`.

### L-07. Warstwa 2 piaskownicy (seccomp-BPF) niesprawdzalna pod Rosetta

Pod Rosetta procesy potomne nie dostają filtru Chromium (2 filtry jak w przeglądarce, `chrome://sandbox` mówi „No” i „TSYNC: No”), a natywnie na arm64 dostają (3 filtry, „Yes”, „TSYNC: Yes”). Kod aplikacji i CEF jest ten sam, bez przełączników wyłączających piaskownicę, więc wygląda to na ograniczenie emulacji, nie aplikacji. Ostateczną odpowiedź da przebieg etapu `cef` na prawdziwym x86_64 (np. na runnerze CI). Przy tym warto pamiętać, że Ubuntu 24.04 domyślnie ogranicza nieuprzywilejowane przestrzenie nazw użytkownika przez AppArmor (`kernel.apparmor_restrict_unprivileged_userns`). To rozróżnienie wynika z wiedzy ogólnej i nie było tu sprawdzane, bo jądro kontenera nie ma tego ograniczenia. Zadanie CI nadaje `chrome-sandbox` setuid, a tarball go nie ma. Użytkownik, który rozpakuje tarball na Ubuntu 24.04, może więc mieć inną ścieżkę niż ta sprawdzona tutaj.

### L-08. `package-tauri.sh` ma na stałe nazwy x86_64

`cef_linux_x86_64` i `ADE-linux-x86_64.tar.gz` są wpisane w skrypt. Dla arm64 skrypt robi kopię z podmienionymi nazwami (`sed` w `inner.sh`, `stage_package`), a pakiet działa. Jeśli arm64 ma być wspierany, wyprowadzić architekturę z `uname -m` w `package-tauri.sh`.

### L-09. Zig pod Rosetta

Wskazówka dla każdego, kto buduje x86_64 na silniku arm64: nie instalować x86_64 Zig (błąd `bss_size overflow`). Skrypt instaluje natywny aarch64 Zig (suma kontrolna z `ziglang.org/download/index.json`) i ustawia `ZIG` na opakowanie `~/.local/zig-x86_64-target`, które dopisuje `-Dtarget=x86_64-linux-gnu` do `zig build`. Bez tego `libghostty-vt-sys/build.rs` (przy `TARGET == HOST` nie podaje `-Dtarget`) buduje simdutf dla aarch64 z nagłówkami x86_64. `Cargo.toml` i `tauri.yml` zgadzają się co do Zig 0.17.1, skrypt to sprawdza.

### L-10. Etap `checks` potrzebuje sieci i ikon

`libghostty-vt-sys` klonuje `ghostty` osobno dla profilu dev, a `generate_context!` czyta `tauri/icons/icon.png`, który powstaje z `bun run icons`. Skrypt generuje ikony przed `cargo fmt` i `clippy` oraz daje fazie `checks` sieć i `CEF_PATH` z pamięci podręcznej `build`.

### L-11. Limit czasu e2e pod Rosetta

Pełne e2e na x86_64 pod Rosetta trwa około 60 minut (103 z 108 testów w 55 minut), a pierwszy przebieg miał limit 55. Domyślny limit w skrypcie to teraz 7200 s. Do szybkiej pętli używać arm64 natywnie (9 min), a x86_64 do sprawdzenia samej paczki.

## Łatka doświadczalna

`patches/linux-webgl-and-focus.diff` (w dodatku) zmienia tylko `ade/tauri/src/main.rs` i jest stosowana wyłącznie w kontenerze przez `ADE_LINUX_PATCH`. Zawiera przełączniki WebGL (trzeci wariant, bez skutku) i przekazanie fokusu do webview przy `Focused(true)` (naprawia tylko S0, L-01). Nie jest propozycją poprawki, tylko zapisem doświadczenia. Podsumowanie przebiegu z łatką zaczyna się od `PATCHED BUILD`, a paczka z łatką nie jest paczką z checkoutu.

## Ograniczenia tego dowodu

- Skrypt uruchamiano etapami w kolejnych wersjach, nie jednym przebiegiem od zera w wersji końcowej. Zmiany po pierwszym pełnym przebiegu: opakowanie `ade-xvfb`, `Zig` wrapper, ikony w `checks`, sieć w `checks`, etapy `webgl` i `viewport`, zbieranie błędów e2e, `ADE_LINUX_PATCH`, `ADE_LINUX_TEST_NETWORK`, poprawka `disk_report`. Każda z tych zmian wykonała się przynajmniej raz w końcowym kształcie (`bash -n` i `node --check` dla całości). Pełny przebieg od zera w wersji końcowej zrobi ten, kto go powtarza.
- Nie sprawdzono ścieżki setuid `chrome-sandbox`, prawdziwego x86_64, GPU ani zachowania Ubuntu 24.04 z AppArmor ograniczającym przestrzenie nazw.
- Lint, `typecheck` i testy jednostkowe aplikacji web (`bun run lint`, `typecheck`, `test`) nie były uruchamiane w kontenerze, bo wymagają prywatnego `@rokartur/ui`.
- Wyniki czasowe pochodzą z maszyny, na której działały inne sesje (obciążenie około 2,6).

## Sprzątanie

Po przebiegach usunięto ze Studio, każdy obiekt po pełnej nazwie lub ścieżce: obrazy `ade-t3-6517-linux-tools:arm64-e3080690ad2e-bun1.5.0` i `ade-t3-6517-linux-base:arm64`, `arm64/vol` (około 12 GB), katalogi `in/` przebiegów arm64 (2 × 49 MB) i osiem zdublowanych paczek `ADE-linux-*.tar.gz` z `archive/` oraz `arm64/runs/` (około 1,4 GB). Sumy paczek zostały w `sha256.txt` przy przebiegach i w tym dokumencie. Żaden mój kontener nie działa.

Zostawiono: obrazy `ade-t3-6517-linux-tools:amd64-e3080690ad2e-bun1.5.0` (1,54 GB) i `ade-t3-6517-linux-base:amd64`, żeby kolejny przebieg nie powtarzał instalacji, skrypty i łatkę, `archive/` z logami i wynikami (7,5 MB), paczkę x86_64 `runs/run1/out/build/package/ADE-linux-x86_64.tar.gz`, `vol/` amd64 (0,5 GB) i `bun-cache/` (0,5 GB). Katalog `/tmp/ade-t3-6517-linux-S7fUck` ma teraz około 1,2 GB. Obraz `ubuntu:<none>` (29 MB, ten sam identyfikator co `ade-t3-6517-linux-base:arm64`) to artefakt pobrania po skrócie i zostawiłem go, bo nie ma pewności, że nikt inny go nie używa: `--phases clean` zdejmuje go razem z resztą moich obrazów. Nie ruszano cudzych kontenerów, obrazów, woluminów ani katalogu `/tmp/ade-t3-6517.S7fUck`.

## Pliki skryptu

Sumy sha256 plików w wersji końcowej (każdy plik jest poniżej w całości, w osobnym bloku z markerem `<!-- file: ... -->`, który czyta fragment odtwarzający z sekcji „Jak powtórzyć”):

| Plik | Bajty | sha256 |
|---|---|---|
| `ade-t3-6517-linux.sh` | 26101 | `8da11ae37a3481ed713631f3b5d988857189c9227b2ef8965cd0dc5232eb5614` |
| `lib/provision.sh` | 4075 | `e3080690ad2e5a556200c46883fa9882b041dc405d3ab302c90bedba51508ce2` |
| `lib/inner.sh` | 17436 | `bccc9e53ffb5f29ce53230daf116cdc8f69910124c3101288c77c277b81b0409` |
| `lib/cef.mjs` | 6478 | `3447d6906bc3a47e2093f7298e391a42326e38e3df9ce135fa05479c1f31eaa7` |
| `lib/idle.mjs` | 3653 | `44655579a50eec824e177e071ef3b4936aa888a980257dbb3a8bf894999f8a73` |
| `lib/kbd.mjs` | 8346 | `61c2fba1f4a2fe083b528330ae93256532cb59c5589e7730f4e0bec930f06187` |
| `lib/sandbox-probe.mjs` | 2448 | `cd3696f49aef55009fc0e180a083a61dfd2b7a97240ed83de61aafd1f2662dbe` |
| `lib/viewport.mjs` | 2988 | `2560898295b6c79fcd7459d8792285253b4954562e428c3bb2de14bd919fa4b1` |
| `lib/webgl.mjs` | 3587 | `63090cf9afb70723b2bcb8c27fbfee454516d5446c3cb0feb3d2f29f1314ebe6` |
| `patches/linux-webgl-and-focus.diff` | 2216 | `354964cf98fd1a3db4d401108ef834179ea16c6e6e25dd3e6ddc7d3d1a8c13ad` |

### `ade-t3-6517-linux.sh`

<!-- file: ade-t3-6517-linux.sh -->
````sh
#!/usr/bin/env bash
# Linux package check for ADE in an isolated, unprivileged container on the Docker engine (context kiri) of the machine it
# runs on: the Mac Studio. Everything heavy (cargo target, CEF, toolchains) lives in bind-mounted directories under $WORK/vol on
# the Mac's disk, because the engine VM's own disk is nearly full; the VM holds only the tools image (about 1.5 GB).
#
# What it does, for the source tree it is pointed at (a git checkout's working tree, or a plain copy such as the one the package
# job uses; committed or not):
#   1. snapshot   the tree minus .git, node_modules, build output, the private Iconly submodule and secret-looking files
#   2. web        Bun on this Mac builds the web distribution (@rokartur/ui is installed on the Mac only, never in a container)
#   3. image      one tools image (tauri.yml's apt packages, Node, Bun, rustup-init), built once
#   4. probe      a stock Chromium starts with its sandbox ON in this container configuration, or the run stops early
#   5. build      container, network on: tauri icon, `tauri build --no-bundle -- --locked`, cli build, scripts/package-tauri.sh
#   6. test       container, NETWORK NONE: first paint, CEF and sandbox, keyboard (XTEST, with and without a window manager),
#                 WebGL, viewport, idle CPU, `bun run e2e`, bench
#   7. checks     container, network on (build scripts clone ghostty): icons, cargo fmt, clippy and test of ade-tauri, as the Linux job
#   8. deps       a bare Ubuntu: which libraries the package needs that tauri.yml's apt list does not bring
#   9. report     out/summary.md with every stage's result, the package's sha256 and the tree's fingerprint
# Nothing is published, signed or uploaded. No secret is read, mounted, passed or written to a log.
#
# Usage: ade-t3-6517-linux.sh [--src DIR] [--phases "snapshot web image probe build test checks deps report"]
#        ade-t3-6517-linux.sh --phases clean     removes this script's containers and images (and $WORK/vol with ADE_LINUX_CLEAN_VOL=1)
# Environment (defaults): ADE_LINUX_SRC (git root of $PWD) ADE_LINUX_WORK (this script's dir) ADE_LINUX_PLATFORM (linux/amd64)
#   ADE_LINUX_CPUS (3) ADE_LINUX_MEM (8g; the engine VM has 12 GiB on the Studio) ADE_LINUX_DISK_GB (15, counted on $WORK/vol)
#   ADE_LINUX_RUN_ID (timestamp; reuse one to run later phases on an earlier run's snapshot and package)
#   ADE_LINUX_PLATFORM=linux/arm64 needs an ADE_LINUX_WORK of its own: one architecture's volumes at a time within the disk budget
#   ADE_LINUX_TEST_ONLY ("keyboard idle": only those test stages; firstpaint cef keyboard webgl viewport idle e2e bench)
#   ADE_LINUX_E2E_ARGS ("serve.e2e.ts thread.e2e.ts": only these specs) ADE_LINUX_E2E_TIMEOUT (seconds for the e2e stage, 7200)
#   ADE_LINUX_TEST_NETWORK (none; "bridge" only to re-run test stages on a fresh home, which installs the Playwright tools once)
#   ADE_LINUX_PATCH (a unified diff applied in the container only, for an experiment; give it a run id of its own)
#   ADE_LINUX_WEB_DIST (a ready web distribution instead of building one) ADE_LINUX_SKIP_CLI=1 (no cli build; serve.e2e.ts then fails)
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
WORK=${ADE_LINUX_WORK:-$HERE}
SRC_DIR=${ADE_LINUX_SRC:-$(git rev-parse --show-toplevel 2>/dev/null || true)}
PLATFORM=${ADE_LINUX_PLATFORM:-linux/amd64}
CPUS=${ADE_LINUX_CPUS:-3}
MEM=${ADE_LINUX_MEM:-8g}
DISK_GB=${ADE_LINUX_DISK_GB:-15}
RUN_ID=${ADE_LINUX_RUN_ID:-$(date +%Y%m%d-%H%M%S)}
PHASES="snapshot web image probe build test checks deps report"
while [ $# -gt 0 ]; do
  case $1 in
    --src) SRC_DIR=$2; shift 2 ;;
    --phases) PHASES=$2; shift 2 ;;
    -h | --help) sed -n '2,24p' "$0"; exit 0 ;;
    *) echo "unknown argument $1" >&2; exit 2 ;;
  esac
done
export PATH="$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"   # a non-interactive ssh shell has neither
ARCH=${PLATFORM#linux/}
PFX=ade-t3-6517-linux                       # every container and image this script makes starts with this
CTX=kiri                                    # named on every call; the global docker context is never switched
RUN=$WORK/runs/$RUN_ID
IN=$RUN/in OUT=$RUN/out LOGS=$RUN/logs
SECCOMP=$WORK/seccomp-userns-v2.json
BASE=$PFX-base:$ARCH
UBUNTU_DIGEST=sha256:b70dd3c4c01054b2d52f59986b17a9b070612a0a8eee1bc8a8dde885bd120e18   # ubuntu:24.04, the index digest
VOL=$WORK/vol                               # bind-mounted into the containers: home, both cargo target dirs, src, pkg
export BUN_INSTALL_CACHE_DIR=$WORK/bun-cache   # Bun's package cache stays in this script's own directory, not ~/.bun

d() { docker --context "$CTX" "$@"; }
say() { printf '\n\033[1m== %s\033[0m\n' "$*" | tee -a "$LOGS/run.log"; }
die() { echo "FAIL: $*" | tee -a "$LOGS/run.log" >&2; exit 1; }

mkdir -p "$IN/lib" "$OUT" "$LOGS" "$VOL"/{home,target-ade,target-cli,src,pkg}
: >>"$LOGS/run.log"
cp -R "$HERE/lib/." "$IN/lib/"
# ADE_LINUX_PATCH=file.diff (unified, -p1 from the repository root) is applied to the unpacked copy in the container only, for an
# experiment; the summary says so. Use a run id of its own: its package is not the checkout's.
if [ -n "${ADE_LINUX_PATCH:-}" ]; then cp "$ADE_LINUX_PATCH" "$IN/patch.diff"; else rm -f "$IN/patch.diff"; fi

phase_clean() {
  say "clean: containers and images whose name starts with $PFX- (nothing else is touched)"
  for c in $(d ps -aq --filter "name=$PFX-"); do d rm -f "$c" >/dev/null && echo "removed container $c"; done
  for i in $(d images --format '{{.Repository}}:{{.Tag}}' | grep "^$PFX-" || true); do d rmi "$i" | head -1; done
  d rmi "ubuntu@$UBUNTU_DIGEST" >/dev/null 2>&1 || true
  if [ -n "${ADE_LINUX_CLEAN_VOL:-}" ]; then rm -rf "$VOL" "$WORK/bun-cache" && echo "removed $VOL and the Bun cache"; else echo "kept $VOL (ADE_LINUX_CLEAN_VOL=1 removes it)"; fi
  echo "the engine VM's disk is only reclaimed by kiri's own tooling (kiri storage reclaim); this script does not run it"
}
if [ "$PHASES" = clean ]; then phase_clean; exit 0; fi

# One run at a time: the bind-mounted directories are shared between runs.
mkdir "$WORK/lock" 2>/dev/null || die "another run holds $WORK/lock (remove it if that run is gone)"
cleanup() {
  for c in $(d ps -aq --filter "name=$PFX-.*-$RUN_ID" 2>/dev/null); do d rm -f "$c" >/dev/null 2>&1 || true; done
  [ -z "${STATS_PID:-}" ] || kill "$STATS_PID" 2>/dev/null || true
  [ -z "${GUARD_PID:-}" ] || kill "$GUARD_PID" 2>/dev/null || true
  rmdir "$WORK/lock" 2>/dev/null || true
}
trap cleanup EXIT

# ---------------------------------------------------------------------------------------------------------------
preflight() {
  say "preflight"
  for tool in docker jq curl tar shasum bun python3; do command -v "$tool" >/dev/null || die "$tool is not on PATH"; done
  d info >/dev/null 2>&1 || die "the Docker engine of context $CTX does not answer. Is Kiri stopped? Run: kiri start"
  echo "host: $(hostname) $(uname -m); engine $(d version --format '{{.Server.Version}}') on $(d info --format '{{.Architecture}}'), $(d info --format '{{.NCPU}} CPUs')" | tee -a "$LOGS/run.log"
  free_gb=$(df -k "$WORK" | awk 'NR == 2 { printf "%d", $4 / 1048576 }')
  [ "$free_gb" -ge $((DISK_GB + 10)) ] || die "only $free_gb GiB free on the volume of $WORK; need $((DISK_GB + 10))"
  echo "free on the volume of $WORK: $free_gb GiB; this script's budget on it: $DISK_GB GiB" | tee -a "$LOGS/run.log"
  # Is the platform usable? Pull the base under a tag of our own; the engine keeps one platform per tag.
  if ! d image inspect "$BASE" >/dev/null 2>&1 || [ "$(d image inspect "$BASE" --format '{{.Architecture}}')" != "$ARCH" ]; then
    d pull -q --platform "$PLATFORM" "ubuntu@$UBUNTU_DIGEST" >/dev/null
    d tag "ubuntu@$UBUNTU_DIGEST" "$BASE"
    [ "$(d image inspect "$BASE" --format '{{.Architecture}}')" = "$ARCH" ] || die "$BASE is not $ARCH after the pull"
  fi
  got=$(d run --rm --platform "$PLATFORM" --name "$PFX-arch-$RUN_ID" "$BASE" uname -m)
  echo "$PLATFORM runs here as: $got" | tee -a "$LOGS/run.log"
  case $got in x86_64 | aarch64) ;; *) die "platform $PLATFORM is not usable: $got" ;; esac
  # Seccomp: Docker's default profile for this engine version, with clone, unshare and setns allowed without CAP_SYS_ADMIN
  # and chroot without CAP_SYS_CHROOT (a default Docker capability, dropped here), so Chromium's own user-namespace sandbox
  # can start. No capability is added and the container is not privileged.
  if [ ! -s "$SECCOMP" ]; then
    ver=$(d version --format '{{.Server.Version}}')
    curl -fsSL "https://raw.githubusercontent.com/moby/moby/v$ver/profiles/seccomp/default.json" |
      jq '.syscalls |= map(.names -= ["clone","unshare","setns","chroot"] | select(.names|length>0))
          | .syscalls += [{"names":["clone","unshare","setns","chroot"],"action":"SCMP_ACT_ALLOW"}]' >"$SECCOMP"
  fi
}

# ---------------------------------------------------------------------------------------------------------------
list_source_files() { # run in $SRC_DIR
  if [ -e .git ]; then
    git ls-files -z --cached --others --exclude-standard | tr '\0' '\n' | sort -u
  else
    find . \( -path ./ade/target -o -path ./cli/target -o -path ./ade/web/dist -o -path ./ade/web/test-results -o -path ./ade/tauri/gen \
              -o -path ./ade/tauri/icons -o -name node_modules -o -name .git \) -prune -o -type f -print |
      sed 's|^\./||' | LC_ALL=C sort -u
  fi
}
phase_snapshot() {
  say "snapshot of $SRC_DIR"
  [ -f "$SRC_DIR/ade/Cargo.toml" ] || die "$SRC_DIR is not the agent repository (no ade/Cargo.toml); pass --src"
  cd "$SRC_DIR"
  if [ -e .git ]; then
    git rev-parse --verify HEAD >"$RUN/head.txt"
    git status --porcelain=v1 -z | shasum -a 256 | cut -d' ' -f1 >"$RUN/status.before"
  else
    # A plain copy: its source-head file, if it has one beside it, names the revision it was copied from.
    { cat "$SRC_DIR/../source-head" 2>/dev/null || echo "unknown (no .git, no ../source-head)"; } >"$RUN/head.txt"
  fi
  list_source_files >"$RUN/files.all"
  # Files in the index but deleted in the working tree, the private Iconly submodule, build output, secret-looking names.
  : >"$RUN/files.excluded-by-name"
  while IFS= read -r f; do
    [ -f "$f" ] || continue
    case $f in
      ade/assets/iconly/* | */node_modules/* | node_modules/* | ade/target/* | cli/target/* | */dist/* | .git/* | *.DS_Store) continue ;;
      *.pem | *.p12 | *.p8 | *.pfx | *.key | *.keychain* | .env | .env.* | */.env | */.env.* | .npmrc | */.npmrc | .netrc | */.netrc | *credentials* | *id_rsa* | *id_ed25519*) echo "$f" >>"$RUN/files.excluded-by-name"; continue ;;
    esac
    case $f in *[[:cntrl:]]*) die "a path with a control character: $f" ;; esac
    printf '%s\n' "$f"
  done <"$RUN/files.all" >"$RUN/files.list"
  echo "$(wc -l <"$RUN/files.list" | tr -d ' ') files; excluded by name: $(wc -l <"$RUN/files.excluded-by-name" | tr -d ' ')" | tee -a "$LOGS/run.log"
  # Secret scan: high-confidence token shapes and private-key bodies. A match that says it is made up (fake, example,
  # dummy, abcdefgh, 01234567) is a test fixture and is skipped. Any other hit stops the run; the file name is printed, never the match.
  python3 -I - "$RUN/files.list" >"$RUN/secret-hits" <<'PY' || true
import re, sys
token = re.compile(r"ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{50,}|npm_[A-Za-z0-9]{36}|_authToken=[A-Za-z0-9_-]{20,}|AKIA[0-9A-Z]{16}|sk-ant-[A-Za-z0-9_-]{20,}|glpat-[A-Za-z0-9_-]{20}|xox[bp]-[A-Za-z0-9-]{20,}")
key = re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----(.*?)-----END [A-Z ]*PRIVATE KEY-----", re.S)
made_up = re.compile(r"fake|example|dummy|abcdefgh|01234567|xxxxxxxx|\$\{?\w+", re.I)
for name in open(sys.argv[1]).read().splitlines():
    try:
        text = open(name, encoding="utf-8", errors="strict").read()
    except (UnicodeDecodeError, OSError):
        continue
    hit = any(not made_up.search(m.group(0)) for m in token.finditer(text))
    for m in key.finditer(text):
        body = re.sub(r"(\\n|\s)", "", m.group(1))
        if len(body) >= 100 and not made_up.search(body):
            hit = True
    if hit:
        print(name)
PY
  if [ -s "$RUN/secret-hits" ]; then
    echo "files that look like they hold a secret:"; cat "$RUN/secret-hits"
    die "snapshot stopped; add the file to the exclusions or remove the secret"
  fi
  # The fingerprint is the hash of every file's hash: two runs with the same fingerprint built the same tree.
  tr '\n' '\0' <"$RUN/files.list" | xargs -0 shasum -a 256 >"$RUN/manifest.sha256"
  shasum -a 256 "$RUN/manifest.sha256" | cut -d' ' -f1 >"$RUN/fingerprint"
  COPYFILE_DISABLE=1 tar --no-xattrs --no-acls -cf "$IN/src.tar" -T "$RUN/files.list"
  # The tree must not have moved while it was read (a copy being synced, an editor writing): list and hash it again.
  list_source_files | cmp -s - "$RUN/files.all" || die "the file list of $SRC_DIR changed during the snapshot; run again when the tree is quiet"
  tr '\n' '\0' <"$RUN/files.list" | xargs -0 shasum -a 256 | cmp -s - "$RUN/manifest.sha256" || die "a file of $SRC_DIR changed during the snapshot; run again when the tree is quiet"
  shasum -a 256 "$IN/src.tar" | cut -d' ' -f1 >"$RUN/src.tar.sha256"
  echo "fingerprint $(cat "$RUN/fingerprint") head $(cat "$RUN/head.txt") src.tar $(du -h "$IN/src.tar" | cut -f1)" | tee -a "$LOGS/run.log"
}

phase_web() {
  say "web distribution built by Bun on this Mac"
  if [ -n "${ADE_LINUX_WEB_DIST:-}" ]; then
    rm -rf "$IN/web-dist" && cp -R "$ADE_LINUX_WEB_DIST" "$IN/web-dist"
    echo "using $ADE_LINUX_WEB_DIST" | tee -a "$LOGS/run.log"
  fi
  # Built from the snapshot's files, in a directory of its own: the source tree is untouched and the private Iconly submodule
  # is absent, so the build draws Lucide icons, as CI's does. bun install reads the Mac's own ~/.npmrc for @rokartur/ui,
  # as CI's does; no token is passed on a command line, and the container never sees the package or the token.
  rm -rf "$RUN/mac-src" && mkdir -p "$RUN/mac-src"
  tar -xf "$IN/src.tar" -C "$RUN/mac-src"
  if [ -f "$SRC_DIR/ade/web/.npmrc" ]; then # it maps the @rokartur scope to GitHub Packages; the container's copy leaves it out
    ! grep -q authToken "$SRC_DIR/ade/web/.npmrc" || die "ade/web/.npmrc holds a token"
    cp "$SRC_DIR/ade/web/.npmrc" "$RUN/mac-src/ade/web/.npmrc"
  fi
  (cd "$RUN/mac-src/ade/web" && bun install --frozen-lockfile 2>&1 | grep -v -i 'authtoken' | tail -6) || die "bun install failed: this Mac needs read access to @rokartur/ui (see CONTRIBUTING.md), or pass ADE_LINUX_WEB_DIST"
  if [ -z "${ADE_LINUX_WEB_DIST:-}" ]; then
    rm -rf "$IN/web-dist"
    (cd "$RUN/mac-src/ade/web" && bun run build --outDir "$IN/web-dist" --emptyOutDir) 2>&1 | tee "$LOGS/web-build.log" | tail -4
  fi
  [ -f "$IN/web-dist/index.html" ] || die "no web distribution"
  (cd "$IN/web-dist" && find . -type f | sort | xargs shasum -a 256 | shasum -a 256 | cut -d' ' -f1) >"$RUN/web-dist.sha256"
  nm=$RUN/mac-src/ade/web/node_modules
  { echo "bun $(bun --version)"; echo "@rokartur/ui $(jq -r .version "$nm/@rokartur/ui/package.json") installed, lock: $(grep -o '@rokartur/ui@[0-9.]*' "$RUN/mac-src/ade/web/bun.lock" | head -1)"; } | tee "$RUN/web-build.txt"
  du -sh "$IN/web-dist" | tee -a "$LOGS/run.log"
  # Versions of the public packages the container needs, as bun.lock installed them here.
  jq -n --arg tauri "$(jq -r .version "$nm/@tauri-apps/cli/package.json")" \
        --arg pw "$(jq -r .version "$nm/@playwright/test/package.json")" \
        --arg axe "$(jq -r .version "$nm/@axe-core/playwright/package.json")" \
    '{name: "ade-tools", private: true, devDependencies: {"@tauri-apps/cli": $tauri, "@playwright/test": $pw, "@axe-core/playwright": $axe}}' >"$IN/tools-package.json"
  cat "$IN/tools-package.json"
  rm -rf "$RUN/mac-src"   # about 0.5 GB of node_modules; Bun's cache keeps the packages
}

# ---------------------------------------------------------------------------------------------------------------
image_tag() { echo "$PFX-tools:$ARCH-$(shasum -a 256 <"$HERE/lib/provision.sh" | cut -c1-12)-bun$(bun --version)"; }
phase_image() {
  say "tools image"
  IMAGE=$(image_tag)
  if d image inspect "$IMAGE" >/dev/null 2>&1; then echo "$IMAGE exists" | tee -a "$LOGS/run.log"; return; fi
  name=$PFX-provision-$RUN_ID
  d run --name "$name" --platform "$PLATFORM" --network bridge --user root --cpus "$CPUS" --memory "$MEM" \
    -e ADE_ARCH="$ARCH" -e BUN_VERSION="$(bun --version)" -v "$IN/lib:/in/lib:ro" "$BASE" bash /in/lib/provision.sh 2>&1 | tee "$LOGS/provision.log"
  [ "${PIPESTATUS[0]}" -eq 0 ] || die "provisioning failed, see $LOGS/provision.log"
  d commit --change 'USER ubuntu' --change 'WORKDIR /work' --change 'CMD ["bash"]' "$name" "$IMAGE" >/dev/null
  d rm "$name" >/dev/null
  d image inspect "$IMAGE" --format 'image {{.RepoTags}} {{.Size}} bytes' | tee -a "$LOGS/run.log"
}

# One container: unprivileged (uid 1000, no capabilities, no-new-privileges, no --privileged, no --cap-add, no
# --security-opt apparmor/seccomp=unconfined), CPU, memory and pids capped. Mounts: this run's `in` (read only) and the
# five directories of $VOL. The Mac's home, ~/.npmrc, ~/.ssh, keychains and the source tree are never mounted.
run_phase() { # phase network
  local phase=$1 net=$2 name=$PFX-$1-$RUN_ID
  rm -rf "${OUT:?}/$phase" && mkdir -p "$OUT/$phase" # a re-run replaces the phase's results; no file of an earlier attempt stays behind
  local extra=()
  [ "$phase" = test ] && extra+=(-v "$OUT/build/package:/pkg:ro")
  [ "$phase" = test ] && [ -n "${ADE_LINUX_TEST_ONLY:-}" ] && extra+=(-e "ADE_TEST_ONLY=$ADE_LINUX_TEST_ONLY")
  [ "$phase" = test ] && [ -n "${ADE_LINUX_E2E_ARGS:-}" ] && extra+=(-e "ADE_E2E_ARGS=$ADE_LINUX_E2E_ARGS")
  [ "$phase" = test ] && [ -n "${ADE_LINUX_E2E_TIMEOUT:-}" ] && extra+=(-e "ADE_E2E_TIMEOUT=$ADE_LINUX_E2E_TIMEOUT")
  d rm -f "$name" >/dev/null 2>&1 || true
  (while sleep 60; do echo "$(date -u +%T) $(d stats --no-stream --format '{{.CPUPerc}} cpu {{.MemUsage}} mem {{.PIDs}} pids' "$name" 2>/dev/null)"; done) >"$LOGS/stats-$phase.log" 2>&1 &
  STATS_PID=$!
  # The engine cannot cap a bind mount, so the budget is checked here, on the Mac's side, and the container is killed past it.
  (while sleep 90; do
     kb=$(du -sk "$VOL" 2>/dev/null | cut -f1)
     echo "$(date -u +%T) vol_kb=$kb limit_kb=$((DISK_GB * 1024 * 1024))" >>"$LOGS/disk-$phase.log"
     if [ "${kb:-0}" -gt $((DISK_GB * 1024 * 1024)) ]; then echo "DISK BUDGET EXCEEDED ($kb KiB in $VOL): killing $name" | tee -a "$LOGS/run.log"; d kill "$name" >/dev/null 2>&1; break; fi
   done) >/dev/null 2>&1 &
  GUARD_PID=$!
  d run --init --name "$name" --platform "$PLATFORM" --network "$net" --user ubuntu \
    --cpus "$CPUS" --memory "$MEM" --memory-swap "$MEM" --pids-limit 4096 --shm-size 1g \
    --cap-drop ALL --security-opt no-new-privileges --security-opt "seccomp=$SECCOMP" \
    -e HOME=/home/ubuntu -e ADE_CPUS="$CPUS" ${ADE_LINUX_SKIP_CLI:+-e ADE_SKIP_CLI=1} \
    -v "$IN:/in:ro" -v "$VOL/home:/home/ubuntu" -v "$VOL/target-ade:/work/target-ade" -v "$VOL/target-cli:/work/target-cli" \
    -v "$VOL/src:/work/src" -v "$VOL/pkg:/work/pkg" \
    ${extra[@]+"${extra[@]}"} "$IMAGE" bash /in/lib/inner.sh "$phase" 2>&1 | tee "$LOGS/$phase.log"
  rc=${PIPESTATUS[0]}
  kill "$STATS_PID" "$GUARD_PID" 2>/dev/null || true; STATS_PID= GUARD_PID=
  d inspect "$name" --format 'exit {{.State.ExitCode}} oom-killed={{.State.OOMKilled}} privileged={{.HostConfig.Privileged}} capadd={{.HostConfig.CapAdd}} capdrop={{.HostConfig.CapDrop}} securityopt={{range .HostConfig.SecurityOpt}}[{{printf "%.38s" .}}...] {{end}} network={{.HostConfig.NetworkMode}} nanocpus={{.HostConfig.NanoCpus}} memory={{.HostConfig.Memory}}' | tee "$OUT/$phase/container.txt"
  d cp "$name:/work/out/." "$OUT/$phase/" >/dev/null 2>&1 || echo "nothing to copy out of $name"
  d rm "$name" >/dev/null
  return "$rc"
}

phase_probe() {
  say "sandbox probe: stock Chromium, sandbox on, same container configuration"
  IMAGE=${IMAGE:-$(image_tag)}
  d image inspect "$IMAGE" >/dev/null 2>&1 || die "no tools image: run the image phase"
  name=$PFX-probe-$RUN_ID
  d run --init --name "$name" --platform "$PLATFORM" --network bridge --user ubuntu --cpus "$CPUS" --memory "$MEM" --memory-swap "$MEM" --shm-size 1g \
    --cap-drop ALL --security-opt no-new-privileges --security-opt "seccomp=$SECCOMP" -e HOME=/home/ubuntu \
    -v "$IN:/in:ro" -v "$VOL/home:/home/ubuntu" "$IMAGE" bash -c '
      export PATH=/opt/node/bin:/opt/bun:$PATH; mkdir -p ~/ade-tools && cd ~/ade-tools
      cp /in/tools-package.json package.json && bun install 2>&1 | tail -3
      cp /in/lib/*.mjs . && rm -rf ~/.cache/ms-playwright/chromium-[0-9]* && ./node_modules/.bin/playwright install chromium-headless-shell 2>&1 | tail -3
      timeout 300 xvfb-run -a node sandbox-probe.mjs; exit $?' 2>&1 | tee "$LOGS/probe.log"
  rc=${PIPESTATUS[0]}
  d rm "$name" >/dev/null
  echo "$rc" >"$OUT/probe.exit"
  [ "$rc" -eq 0 ] && echo "probe: Chromium started with its sandbox on" | tee -a "$LOGS/run.log" ||
    echo "probe FAILED ($rc): see $LOGS/probe.log. A build would only prove the sandbox cannot start; stopping." | tee -a "$LOGS/run.log"
  return "$rc"
}

disk_report() {
  say "disk used (budget $DISK_GB GiB on the Mac's disk)"
  { du -sh "$VOL"/* "$WORK/bun-cache" 2>/dev/null || true; } | tee -a "$LOGS/run.log"   # no bun-cache when the web phase did not run
  d images --format '{{.Repository}}:{{.Tag}} {{.Size}}' | grep "^$PFX-" | tee -a "$LOGS/run.log" || true
  kiri storage status 2>&1 | head -6 | tee -a "$LOGS/run.log" || true
}

# What a user's machine needs beyond tauri.yml's own apt list. The package's shared libraries come from the test phase
# (ldd, then dpkg -S); a bare ubuntu:24.04 simulates (apt-get -s) installing that list and says what is still missing.
phase_deps() {
  say "package dependencies against tauri.yml's apt list, on a bare Ubuntu"
  need=$OUT/test/results/runtime-packages.txt
  [ -s "$need" ] || { echo "no $need: run the test phase first" | tee -a "$LOGS/run.log"; return 0; }
  list=$(tar -xOf "$IN/src.tar" .github/workflows/tauri.yml | sed -n 's/.*apt-get install -y --no-install-recommends \(.*\)$/\1/p' | head -1)
  name=$PFX-deps-$RUN_ID
  d run --init --name "$name" --platform "$PLATFORM" --network bridge --user root \
    --memory 1g --cpus 1 -e LIST="$list" -v "$need:/in/need.txt:ro" "$BASE" bash -c '
      apt-get update -qq >/dev/null 2>&1
      dpkg-query -W -f "\${Package}\n" | sort -u >have.txt
      apt-get -s install --no-install-recommends $LIST | sed -n "s/^Inst \([^ ]*\) .*/\1/p" | sort -u >yml.txt
      sort -u /in/need.txt >need.txt
      echo "tauri.yml installs: $LIST"
      echo "packages that provide a library the package links, not brought in by that list:"
      comm -23 need.txt <(sort -u have.txt yml.txt) | tr "\n" " "; echo' 2>&1 | tee "$LOGS/deps.log" | tee "$OUT/deps.txt"
  d rm -f "$name" >/dev/null 2>&1 || true
}

phase_report() {
  say "report"
  s=$OUT/summary.md
  {
    echo "# Linux package check, run $RUN_ID"
    echo
    echo "- source: \`$SRC_DIR\` revision \`$(cat "$RUN/head.txt")\`, fingerprint \`$(cat "$RUN/fingerprint" 2>/dev/null)\`, $(wc -l <"$RUN/files.list" | tr -d ' ') files"
    echo "- web distribution sha256-of-hashes \`$(cat "$RUN/web-dist.sha256" 2>/dev/null)\`; $(tr '\n' ';' <"$RUN/web-build.txt" 2>/dev/null)"
    [ -f "$IN/patch.diff" ] && echo "- **PATCHED BUILD, an experiment**: the unpacked copy had \`patch.diff\` applied (sha256 $(shasum -a 256 <"$IN/patch.diff" | cut -c1-16)...); this package is not the checkout's"
    echo "- platform $PLATFORM on engine $(d version --format '{{.Server.Version}}' 2>/dev/null) ($(d info --format '{{.Architecture}}' 2>/dev/null) host), limits $CPUS CPUs / $MEM"
    [ -s "$OUT/build/package/sha256.txt" ] && echo "- package: $(cat "$OUT/build/package/sha256.txt")"
    echo
    echo "| phase | stage | exit | seconds |"
    echo "|---|---|---|---|"
    for ph in build test checks; do
      [ -f "$OUT/$ph/stages.tsv" ] && awk -F'\t' -v p="$ph" '{ printf "| %s | %s | %s | %s |\n", p, $1, $2, $3 }' "$OUT/$ph/stages.tsv"
    done
    echo
    echo "Logs: \`$LOGS\` and \`$OUT/<phase>/logs\`. Results (JSON): \`$OUT/test/results\`."
  } >"$s"
  tee -a "$LOGS/run.log" <"$s"
  # Informational: someone else may edit a shared checkout while this runs. This script itself writes nothing there.
  if [ -f "$RUN/status.before" ]; then
    after=$(cd "$SRC_DIR" && git status --porcelain=v1 -z | shasum -a 256 | cut -d' ' -f1)
    [ "$after" = "$(cat "$RUN/status.before")" ] && echo "git status of $SRC_DIR is the same as at the snapshot" | tee -a "$LOGS/run.log" ||
      echo "note: git status of $SRC_DIR differs from the snapshot's moment (edits by someone else during the run; this script writes nothing there)" | tee -a "$LOGS/run.log"
  fi
}

# ---------------------------------------------------------------------------------------------------------------
rc_all=0
preflight
for ph in $PHASES; do
  case $ph in
    snapshot) phase_snapshot ;;
    web) phase_web ;;
    image) phase_image ;;
    probe) phase_probe || { rc_all=1; break; } ;;
    build)
      IMAGE=${IMAGE:-$(image_tag)}; say "build container (network on)"; run_phase build bridge || rc_all=1; disk_report
      ls "$OUT"/build/package/ADE-linux-*.tar.gz >/dev/null 2>&1 || { echo "no package was produced; the test phase cannot run" | tee -a "$LOGS/run.log"; SKIP_TEST=1; rc_all=1; }
      ;;
    test)
      [ -z "${SKIP_TEST:-}" ] || continue
      ls "$OUT"/build/package/ADE-linux-*.tar.gz >/dev/null 2>&1 || die "no package in $OUT/build/package: run the build phase first, or reuse its run with ADE_LINUX_RUN_ID"
      IMAGE=${IMAGE:-$(image_tag)}; say "test container (network ${ADE_LINUX_TEST_NETWORK:-none})"; run_phase test "${ADE_LINUX_TEST_NETWORK:-none}" || rc_all=1 ;;
    checks) IMAGE=${IMAGE:-$(image_tag)}; say "checks container (network on, as CI)"; run_phase checks bridge || rc_all=1 ;;
    deps) phase_deps ;;
    report) phase_report ;;
    clean) phase_clean ;;
    *) die "unknown phase $ph" ;;
  esac
done
exit "$rc_all"
````

### `lib/provision.sh`

<!-- file: lib/provision.sh -->
````sh
#!/usr/bin/env bash
# Runs once as root inside the base container (network on) and is committed as the tools image.
# Installs the packages tauri.yml installs on ubuntu-24.04 plus what the runner image already has, and pins Node and Bun.
# Parameters: ADE_ARCH (amd64|arm64), BUN_VERSION. Nothing here reads a secret or the repository.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
arch=${ADE_ARCH:?}
case $arch in
  amd64) node_arch=x64; bun_arch=x64; rust_triple=x86_64-unknown-linux-gnu ;;
  arm64) node_arch=arm64; bun_arch=aarch64; rust_triple=aarch64-unknown-linux-gnu ;;
  *) echo "unknown arch $arch" >&2; exit 2 ;;
esac

apt-get update
# First line: tauri.yml's own list. The rest is what a runner image has and a bare ubuntu:24.04 does not.
apt-get install -y --no-install-recommends \
  libgtk-4-dev libxdo-dev ninja-build xvfb libnss3 libgbm1 libasound2t64 libxss1 \
  ca-certificates curl git jq xz-utils unzip bzip2 p7zip-full file procps psmisc lsof time \
  build-essential cmake pkg-config python3 libssl-dev \
  xauth x11-utils x11-xserver-utils x11-apps xdotool openbox \
  libegl1 libgl1 libgles2 libgl1-mesa-dri libglx-mesa0 fonts-dejavu-core fonts-liberation \
  ripgrep fd-find
# What a Chromium needs at run time and the runner image already carries (playwright's install-deps list for 24.04, plus
# GTK 3 and the X extensions Chromium links). Which of these the package really needs is measured later, by ldd.
apt-get install -y --no-install-recommends \
  libatk1.0-0t64 libatk-bridge2.0-0t64 libatspi2.0-0t64 libcairo2 libcups2t64 libdbus-1-3 libdrm2 libglib2.0-0t64 libnspr4 \
  libpango-1.0-0 libx11-6 libxcb1 libxcomposite1 libxdamage1 libxext6 libxfixes3 libxkbcommon0 libxrandr2 libgtk-3-0t64 \
  libxtst6 libxi6 libxcursor1 libxrender1 libxshmfence1 libpulse0 libvulkan1
ln -sf "$(command -v fdfind)" /usr/local/bin/fd
apt-get clean
rm -rf /var/lib/apt/lists/*

# Node: the newest LTS, checked against the release's SHASUMS256.txt.
cd /tmp
curl -fsSL https://nodejs.org/dist/index.json -o node-index.json
node_version=$(jq -r --arg f "linux-$node_arch" '[.[] | select(.lts != false and (.files | index($f)))][0].version' node-index.json)
tarball=node-$node_version-linux-$node_arch.tar.xz
curl -fsSLO "https://nodejs.org/dist/$node_version/$tarball"
curl -fsSL "https://nodejs.org/dist/$node_version/SHASUMS256.txt" | grep " $tarball\$" | sha256sum -c -
mkdir -p /opt/node && tar -xJf "$tarball" -C /opt/node --strip-components=1
rm -f "$tarball" node-index.json

# Bun: the version the Mac builds the web distribution with, checked against its SHASUMS256.txt.
bun_zip=bun-linux-$bun_arch.zip
curl -fsSL "https://github.com/oven-sh/bun/releases/download/bun-v${BUN_VERSION:?}/$bun_zip" -o "$bun_zip"
curl -fsSL "https://github.com/oven-sh/bun/releases/download/bun-v$BUN_VERSION/SHASUMS256.txt" | grep " $bun_zip\$" | sha256sum -c -
unzip -q "$bun_zip" -d /opt/bun-unzip
mkdir -p /opt/bun && mv /opt/bun-unzip/*/bun /opt/bun/bun && ln -sf bun /opt/bun/bunx
rm -rf "$bun_zip" /opt/bun-unzip

# rustup-init, checked against the sha256 file next to it. The toolchain itself comes later, into the home volume,
# at the version the checkout's rust-toolchain.toml names.
curl -fsSL "https://static.rust-lang.org/rustup/dist/$rust_triple/rustup-init" -o /usr/local/bin/rustup-init
want=$(curl -fsSL "https://static.rust-lang.org/rustup/dist/$rust_triple/rustup-init.sha256" | cut -d' ' -f1)
echo "$want  /usr/local/bin/rustup-init" | sha256sum -c -
chmod 0755 /usr/local/bin/rustup-init

# Directories the volumes mount on: a fresh named volume copies their owner from here.
mkdir -p /work/src /work/out /work/pkg /work/target-ade /work/target-cli
chown -R ubuntu:ubuntu /work /home/ubuntu
{
  echo "node $(/opt/node/bin/node --version)"
  echo "bun $(/opt/bun/bun --version)"
  echo "$(cmake --version | head -1) / ninja $(ninja --version) / $(gcc --version | head -1)"
  dpkg-query -W -f='${Package} ${Version}\n' libgtk-4-dev libxdo-dev libnss3 libgbm1 libasound2t64 libxss1 xvfb xdotool openbox
} > /work/tools.txt
cat /work/tools.txt
````

### `lib/inner.sh`

<!-- file: lib/inner.sh -->
````sh
#!/usr/bin/env bash
# Runs inside the container as the unprivileged user `ubuntu`. Usage: inner.sh <phase>
#   build   (network on)   unpack the snapshot, toolchains, tauri icon + tauri build --no-bundle, cli build, package-tauri.sh
#   test    (network none) first paint, CEF and sandbox, keyboard, idle, end to end suite, bench
#   checks  (network on)   cargo fmt, clippy and test of ade-tauri, the Linux job's own steps in tauri.yml
# Every stage writes /work/out/logs/<stage>.log and a line to /work/out/stages.tsv: name, exit code, seconds.
set -uo pipefail
phase=${1:?phase}
OUT=/work/out SRC=/work/src
export HOME=/home/ubuntu
export PATH=$HOME/.local/bin:$HOME/.cargo/bin:$HOME/.local/zig:/opt/node/bin:/opt/bun:$PATH
# CI's env block, and no incremental dirs: they only cost disk here.
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_TERM_COLOR=never CARGO_BUILD_JOBS=${ADE_CPUS:-3}
export TAURI_APP_PATH=../tauri
# stage_zig writes this wrapper on a Rosetta engine; libghostty-vt-sys's build.rs reads $ZIG (see stage_zig).
[ -x "$HOME/.local/zig-x86_64-target" ] && export ZIG="$HOME/.local/zig-x86_64-target"
mkdir -p "$OUT/logs" "$OUT/results"
log() { printf '[%s] %s\n' "$(date -u +%H:%M:%S)" "$*"; }
screen='-screen 0 1280x800x24'
# tauri.yml's wrapper, as an executable: `timeout N ade-xvfb cmd` cannot call a shell function (exit 127). Not named xvfb:
# the bind-mounted home is case-insensitive on macOS, so xvfb-run's own `Xvfb` would find the wrapper and recurse.
mkdir -p "$HOME/.local/bin"
rm -f "$HOME/.local/bin/xvfb"   # left by an earlier version of this script; it would shadow Xvfb
printf '#!/bin/sh\nexec xvfb-run -a -s "%s" "$@"\n' "$screen" >"$HOME/.local/bin/ade-xvfb"
chmod +x "$HOME/.local/bin/ade-xvfb"

run_stage() { # name command...
  local name=$1 t0 rc
  shift
  log "== stage $name"
  t0=$(date +%s)
  "$@" 2>&1 | tee "$OUT/logs/$name.log"
  rc=${PIPESTATUS[0]}
  printf '%s\t%s\t%s\n' "$name" "$rc" "$(($(date +%s) - t0))" >>"$OUT/stages.tsv"
  log "== stage $name exit $rc"
  return 0
}
failed() { awk -F'\t' -v n="$1" '$1 == n && $2 != 0 { f = 1 } END { exit !f }' "$OUT/stages.tsv" 2>/dev/null; }
passed() { awk -F'\t' -v n="$1" '$1 == n && $2 == 0 { f = 1 } END { exit !f }' "$OUT/stages.tsv" 2>/dev/null; }

stage_env() {
  echo "== kernel and cpu"; uname -a; grep -m1 'model name' /proc/cpuinfo; nproc
  echo "== os"; grep -E '^(PRETTY_NAME|VERSION_ID)=' /etc/os-release
  echo "== cgroup limits"; cat /sys/fs/cgroup/cpu.max /sys/fs/cgroup/memory.max /sys/fs/cgroup/pids.max 2>&1
  echo "== identity and confinement"; id; grep -E '^(CapInh|CapPrm|CapEff|CapBnd|NoNewPrivs|Seccomp):' /proc/self/status
  echo "== user namespaces"; cat /proc/sys/user/max_user_namespaces
  unshare -Urn sh -c 'echo "unshare -Urn ok, uid in ns: $(id -u)"' 2>&1 || echo "unshare -Urn DENIED"
  echo "== tools"; cat /work/tools.txt 2>/dev/null; echo "node $(node --version) bun $(bun --version)"; command -v xvfb-run Xvfb xdotool openbox
  echo "== mounts (only these may exist)"; grep -E ' /(in|home/ubuntu|work/[a-z-]+) ' /proc/mounts | cut -d' ' -f1-4
  echo "== env names (values withheld)"; env | cut -d= -f1 | sort | tr '\n' ' '; echo
}

stage_unpack() {
  mkdir -p "$SRC" && find "$SRC" -mindepth 1 -maxdepth 1 -exec rm -rf {} + # $SRC is a bind mount: its contents go, not the mount point
  tar -xf /in/src.tar -C "$SRC" || return 1
  if [ -f /in/patch.diff ]; then
    echo "PATCH: applying /in/patch.diff (sha256 $(sha256sum /in/patch.diff | cut -c1-16)); this is an experiment, not the checkout"
    patch -p1 -d "$SRC" --no-backup-if-mismatch </in/patch.diff || return 1
  fi
  rm -rf "$SRC/ade/web/dist"
  cp -a /in/web-dist "$SRC/ade/web/dist" || return 1
  ln -sfn /work/target-ade "$SRC/ade/target"
  ln -sfn /work/target-cli "$SRC/cli/target"
  ln -sfn "$HOME/ade-tools/node_modules" "$SRC/ade/web/node_modules"
  echo "unpacked $(find "$SRC" -type f -not -path '*/dist/*' | wc -l) files, web dist $(find "$SRC/ade/web/dist" -type f | wc -l) files"
  test -f "$SRC/ade/web/dist/index.html"
}

stage_tools() { # Public npm packages only: the Tauri CLI and Playwright, at the versions the Mac installed from bun.lock.
  mkdir -p "$HOME/ade-tools" && cd "$HOME/ade-tools" || return 1
  cp /in/tools-package.json package.json.new
  if ! cmp -s package.json.new package.json; then
    mv package.json.new package.json
    bun install --no-save 2>&1 || bun install 2>&1 || return 1
  else
    rm package.json.new
    echo "tools already installed"
  fi
  cp /in/lib/*.mjs . 2>/dev/null
  ls node_modules/.bin | tr '\n' ' '; echo
  test -x node_modules/.bin/tauri
}

stage_rust() {
  [ -x "$HOME/.cargo/bin/rustup" ] || rustup-init -y --default-toolchain none --profile minimal --no-modify-path || return 1
  cd "$SRC/ade" || return 1
  chan=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
  rustup toolchain install "$chan" --profile minimal -c clippy -c rustfmt || return 1
  rustup default "$chan"
  rustc -Vv; cargo -V
}

stage_zig() {
  local want ci zarch dir
  want=$(sed -n 's/.*builds with Zig \([0-9.]*[0-9]\).*/\1/p' "$SRC/ade/Cargo.toml" | head -1)
  ci=$(sed -n '/setup-zig/,/version:/ s/.*version: *\([0-9.]*\).*/\1/p' "$SRC/.github/workflows/tauri.yml" | head -1)
  echo "Cargo.toml wants Zig $want, tauri.yml installs Zig $ci"
  [ "$want" = "$ci" ] || echo "WARNING: the two disagree"
  case $(uname -m) in x86_64) zarch=x86_64 ;; aarch64) zarch=aarch64 ;; esac
  # Rosetta (an amd64 container on an Apple silicon engine) refuses Zig's x86_64 binary: "rosetta error: bss_size overflow".
  # The engine's kernel is arm64 and Zig is one static binary, so the aarch64 Zig runs natively beside the amd64 tools and
  # cross-compiles libghostty-vt for the x86_64 target the build script names. Only this host tool changes; the target does not.
  if [ "$zarch" = x86_64 ] && grep -q VirtualApple /proc/cpuinfo; then
    zarch=aarch64
    echo "NOTE: Rosetta engine: using the native aarch64 Zig as the build host tool; the target stays x86_64"
  fi
  dir=$HOME/.local/zig-$want-$zarch
  if [ ! -x "$dir/zig" ]; then
    mkdir -p "$HOME/.local" && cd "$HOME/.local" || return 1
    curl -fsSL https://ziglang.org/download/index.json -o zig-index.json
    read -r url sum < <(jq -r --arg v "$want" --arg t "$zarch-linux" '.[$v][$t] | "\(.tarball) \(.shasum)"' zig-index.json)
    [ -n "${url:-}" ] && [ "$url" != null ] || { echo "Zig $want is not in ziglang.org's index"; return 1; }
    curl -fsSL "$url" -o zig.tar.xz && echo "$sum  zig.tar.xz" | sha256sum -c - || return 1
    mkdir -p "$dir" && tar -xJf zig.tar.xz -C "$dir" --strip-components=1 && rm -f zig.tar.xz zig-index.json
  fi
  ln -sfn "$dir" "$HOME/.local/zig"
  rm -f "$HOME/.local/zig-x86_64-target"
  if [ "$(uname -m)" = x86_64 ] && [ "$zarch" = aarch64 ]; then
    # libghostty-vt-sys/build.rs runs `zig build -Dcpu=baseline ...` and adds -Dtarget only when TARGET != HOST. The native
    # aarch64 Zig would therefore build the aarch64 target against this container's x86_64 headers ("gnu/stubs-32.h not
    # found"). ZIG names a command, so a wrapper pins the x86_64 target for `zig build` and passes everything else through.
    cat >"$HOME/.local/zig-x86_64-target" <<WRAP
#!/bin/sh
if [ "\$1" = build ]; then
  shift
  exec "$HOME/.local/zig/zig" build -Dtarget=x86_64-linux-gnu "\$@"
fi
exec "$HOME/.local/zig/zig" "\$@"
WRAP
    chmod +x "$HOME/.local/zig-x86_64-target"
    export ZIG="$HOME/.local/zig-x86_64-target"
    echo "NOTE: ZIG=$ZIG pins -Dtarget=x86_64-linux-gnu"; cat "$ZIG"
  fi
  rm -rf "$HOME/.local/zig-$want"   # an x86_64 Zig a first attempt may have left; it cannot run here
  zig version && file -L "$HOME/.local/zig/zig" | cut -c1-120
}

stage_icons() { cd "$SRC/ade/web" && bun run icons && ls ../tauri/icons | head -3; }

stage_fetch() {
  cd "$SRC/ade" && cargo fetch --locked || return 1
  cd "$SRC/cli" && cargo fetch --locked
}

# tauri.yml: `bun run tauri build --no-bundle -- --locked`. The web distribution is the one Bun built on the Mac, so
# beforeBuildCommand (bun run build, which needs the private @rokartur/ui) is removed for this call only; the file stays.
stage_tauri_build() {
  cd "$SRC/ade/web" || return 1
  /usr/bin/time -v bun run tauri build --no-bundle --config '{"build":{"beforeBuildCommand":null}}' -- --locked
  local rc=$?
  ls -l "$SRC/ade/target/release/ade-tauri" 2>&1
  return $rc
}

stage_cli_build() { cd "$SRC/cli" && /usr/bin/time -v cargo build --locked && ls -l target/debug/agent; }

stage_package() {
  cd "$SRC/ade" || return 1
  script=scripts/package-tauri.sh
  if [ "$(uname -m)" != x86_64 ]; then # the script names x86_64 CEF directories and archives; this copy follows the CPU.
    cef=$(ls "$HOME/.cache/tauri-cef"/*/ | grep -E '^cef_linux_(aarch64|arm64)$' | head -1)
    sed -e "s/cef_linux_x86_64/$cef/" -e 's/linux-x86_64/linux-aarch64/' scripts/package-tauri.sh >scripts/.package-tauri-arch.sh
    chmod +x scripts/.package-tauri-arch.sh
    script=scripts/.package-tauri-arch.sh
    echo "NOTE: $script is package-tauri.sh with x86_64 names replaced ($cef)"
  fi
  /usr/bin/time -v "$script" || return 1
  mkdir -p "$OUT/package"
  cp -v dist/tauri/ADE-linux-*.tar.gz "$OUT/package/" || return 1
  ( cd "$OUT/package" && sha256sum ADE-linux-*.tar.gz | tee sha256.txt )
  tar -tzvf "$OUT/package/"ADE-linux-*.tar.gz | sort -k3 -n -r | head -25 >"$OUT/package/largest.txt"
  tar -tzvf "$OUT/package/"ADE-linux-*.tar.gz | awk '{ print $1, $6 }' | grep -E 'chrome-sandbox|ade-tauri$|libcef.so$' | tee "$OUT/package/modes.txt"
}

phase_build() {
  run_stage env stage_env
  run_stage unpack stage_unpack
  run_stage tools stage_tools
  run_stage rust stage_rust
  run_stage zig stage_zig
  # run_stage pipes through tee, a subshell: the export inside stage_zig does not reach the stages after it.
  [ -x "$HOME/.local/zig-x86_64-target" ] && export ZIG="$HOME/.local/zig-x86_64-target"
  if passed unpack && passed tools && passed rust && passed zig; then
    run_stage icons stage_icons
    run_stage fetch stage_fetch
    passed icons && passed fetch && run_stage tauri-build stage_tauri_build
    if passed tauri-build; then run_stage package stage_package; fi
    if [ -z "${ADE_SKIP_CLI:-}" ] && passed fetch; then run_stage cli-build stage_cli_build; fi
  fi
}

# ---- test phase -----------------------------------------------------------------------------------------------
EXE=/work/pkg/ADE/ade-tauri
stage_pkg_extract() {
  mkdir -p /work/pkg && find /work/pkg -mindepth 1 -maxdepth 1 -exec rm -rf {} +
  tar -xzf /pkg/ADE-linux-*.tar.gz -C /work/pkg || return 1
  ls -l /work/pkg/ADE | head -40
  ls -l /work/pkg/ADE/chrome-sandbox
  echo "== missing shared libraries (ldd) here, where the whole dev stack is installed:"
  ldd "$EXE" "/work/pkg/ADE/libcef.so" 2>&1 | grep 'not found' || echo "none"
  echo "== packages that provide the libraries the package links (ldd, dpkg -S):"
  mkdir -p "$OUT/results"
  { ldd "$EXE"; ldd /work/pkg/ADE/libcef.so; } 2>/dev/null | awk '/=> \//{print $3}' | sort -u | grep -v '^/work/' |
    xargs -r readlink -f | sort -u | xargs -r dpkg -S 2>/dev/null | cut -d: -f1 | sort -u >"$OUT/results/runtime-packages.txt"
  tr '\n' ' ' <"$OUT/results/runtime-packages.txt"; echo
  test -x "$EXE"
}

stage_firstpaint() {
  mkdir -p "$OUT/results/firstpaint"
  local ok=0
  for i in 1 2 3 4 5; do
    home=$(mktemp -d /tmp/ade-t3-6517-fp.XXXXXX)
    # tauri.yml: xvfb-run -a -s "-screen 0 1280x800x24" "$exe" --bench-start; Mesa's warnings share stdout, so only JSON counts.
    HOME=$home timeout 180 ade-xvfb "$EXE" --bench-start >"$OUT/results/firstpaint/run$i.out" 2>"$OUT/results/firstpaint/run$i.err"
    echo "run $i exit $?"
    line=$(jq -cR 'fromjson? | select(.first_paint_ms)' "$OUT/results/firstpaint/run$i.out" | head -1)
    echo "run $i: ${line:-NO JSON LINE}"
    [ -n "$line" ] && ok=$((ok + 1))
    rm -rf "$home"
  done
  jq -rRs '[split("\n")[] | fromjson? | select(.first_paint_ms)] | "paint ms: " + ([.[].first_paint_ms] | tostring) + "\nchromium: " + (.[0].user_agent | capture("Chrome/(?<v>[0-9.]+)").v)' "$OUT"/results/firstpaint/run*.out
  [ "$ok" -eq 5 ]
}

stage_cef() {
  mkdir -p "$OUT/results/cef"
  echo "== sandbox and message pump switches in the sources that start CEF"
  { grep -rnE 'no[-_]sandbox|disable[-_]setuid|disable[-_]gpu|SandboxPolicy|external_message_pump|ozone' \
      "$SRC/ade/tauri/src" "$HOME"/.cargo/registry/src/*/tauri-runtime-cef-*/src 2>/dev/null || true; } | tee "$OUT/results/cef/source-switches.txt" | head -40
  ADE_APP=$EXE ade-xvfb node "$HOME/ade-tools/cef.mjs" | tee "$OUT/results/cef/cef.json"
}

stage_keyboard() {
  mkdir -p "$OUT/results/keyboard"
  local rc=0
  for mode in nowm openbox; do
    ADE_APP=$EXE ade-xvfb node "$HOME/ade-tools/kbd.mjs" "$mode" | tee "$OUT/results/keyboard/$mode.json" || rc=1
  done
  return $rc
}

stage_webgl() {
  mkdir -p "$OUT/results/webgl"
  ADE_APP=$EXE ade-xvfb node "$HOME/ade-tools/webgl.mjs" | tee "$OUT/results/webgl/webgl.json"
}

stage_viewport() {
  mkdir -p "$OUT/results/viewport"
  ADE_APP=$EXE ade-xvfb node "$HOME/ade-tools/viewport.mjs" | tee "$OUT/results/viewport/viewport.json"
}

stage_idle() {
  mkdir -p "$OUT/results/idle"
  ADE_APP=$EXE ade-xvfb node "$HOME/ade-tools/idle.mjs" | tee "$OUT/results/idle/idle.json"
}

stage_e2e() {
  cd "$SRC/ade/web" || return 1
  export ADE_APP=$EXE ADE_AGENT_CLI=$SRC/cli/target/debug/agent CI=1 PLAYWRIGHT_JSON_OUTPUT_NAME=$OUT/results/e2e.json
  export HOME=$(mktemp -d /tmp/ade-t3-6517-e2e-home.XXXXXX)
  mkdir -p "$OUT/results"
  # tauri.yml: xvfb-run ... bun run e2e. Playwright, rustc and git come from the tools volume; rustup reads its home.
  export RUSTUP_HOME=/home/ubuntu/.rustup CARGO_HOME=/home/ubuntu/.cargo
  # ADE_E2E_ARGS: spec files or options for Playwright (e.g. "serve.e2e.ts thread.e2e.ts"); ADE_E2E_TIMEOUT: seconds (default 2 h;
  # on 3 CPUs under Rosetta the 164 tests of this checkout need about 80 minutes).
  # shellcheck disable=SC2086
  timeout "${ADE_E2E_TIMEOUT:-7200}" ade-xvfb bun run e2e --reporter=list,json ${ADE_E2E_ARGS:-}
  local rc=$?
  # The list reporter prints failure details only when Playwright ends by itself; these files survive a timeout.
  { for f in test-results/*/error-context.md; do
      [ -f "$f" ] || continue
      echo "### $(sed -n 's/^- Name: //p' "$f" | head -1)  ($(sed -n 's/^- Location: //p' "$f" | head -1))"
      awk '/^# Error details/{p=1;next} /^# Page snapshot/{p=0} p' "$f" | grep -v '^```' | grep -v '^$' | head -${ADE_E2E_ERROR_LINES:-14} | cut -c1-240
      echo
    done; } >"$OUT/results/e2e-errors.md"
  echo "e2e exit $rc; failure details: $(grep -c '^### ' "$OUT/results/e2e-errors.md") tests in results/e2e-errors.md"
  return $rc
}

stage_bench() {
  cd "$SRC/ade/web" || return 1
  mkdir -p "$OUT/results/bench"
  export RUSTUP_HOME=/home/ubuntu/.rustup CARGO_HOME=/home/ubuntu/.cargo
  # scripts/bench.sh: ADE_FAKE_CHUNKS=2000 for the 8 streaming sessions, then the terminal.
  ADE_FAKE_CHUNKS=2000 timeout 900 ade-xvfb bun bench/run.ts "$EXE" streams | tee "$OUT/results/bench/streams.json"
  timeout 900 ade-xvfb bun bench/run.ts "$EXE" terminal | tee "$OUT/results/bench/terminal.json"
}

# ADE_TEST_ONLY="keyboard idle" runs only those stages (env, unpack, tools and pkg-extract always run).
want() { [ -z "${ADE_TEST_ONLY:-}" ] || case " $ADE_TEST_ONLY " in *" $1 "*) return 0 ;; *) return 1 ;; esac; }
phase_test() {
  run_stage env stage_env
  run_stage unpack stage_unpack
  run_stage tools stage_tools
  run_stage pkg-extract stage_pkg_extract
  if passed pkg-extract; then
    want firstpaint && run_stage firstpaint stage_firstpaint
    want cef && run_stage cef stage_cef
    want keyboard && run_stage keyboard stage_keyboard
    want webgl && run_stage webgl stage_webgl
    want viewport && run_stage viewport stage_viewport
    want idle && run_stage idle stage_idle
    want e2e && run_stage e2e stage_e2e
    want bench && run_stage bench stage_bench
  fi
}

# ---- checks phase ---------------------------------------------------------------------------------------------
stage_checks() {
  cd "$SRC/ade" || return 1
  # The network is on for this phase (as in CI): libghostty-vt-sys's build script clones ghostty again for the dev profile.
  # cef-dll-sys downloads CEF unless CEF_PATH names one; the build phase already put the same version in the cache
  # that package-tauri.sh copies from.
  cef=$(ls -d "$HOME"/.cache/tauri-cef/*/cef_linux_x86_64 2>/dev/null | head -1)
  [ -n "$cef" ] && export CEF_PATH="$cef" && echo "CEF_PATH=$CEF_PATH"
  echo "== cargo fmt --check -p ade-tauri"; cargo fmt --check -p ade-tauri || return 1
  echo "== cargo clippy -p ade-tauri --all-targets --locked -- -D warnings"; cargo clippy -p ade-tauri --all-targets --locked -- -D warnings || return 1
  echo "== cargo test -p ade-tauri --release --locked (also fails when bindings.ts drifts from the Rust types)"
  cargo test -p ade-tauri --release --locked
}

phase_checks() {
  run_stage unpack stage_unpack
  # tauri.yml generates the icons (git-ignored) before cargo fmt and clippy: generate_context! reads tauri/icons/icon.png.
  passed unpack && run_stage icons stage_icons
  passed icons && run_stage checks stage_checks
}

case $phase in
  build) phase_build ;;
  test) phase_test ;;
  checks) phase_checks ;;
  *) echo "unknown phase $phase" >&2; exit 2 ;;
esac
log "phase $phase done"
cat "$OUT/stages.tsv"
````

### `lib/cef.mjs`

<!-- file: lib/cef.mjs -->
````js
// CEF facts from the packaged app, with its sandbox on: versions over CDP, and for every process of the tree its
// --type, flags that would disable the sandbox, user and pid namespaces, seccomp mode and capabilities from /proc.
import { chromium } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync, readlinkSync } from "node:fs";

const exe = process.env.ADE_APP;
const port = 9420;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const home = mkdtempSync("/tmp/ade-t3-6517-cef-");
const app = spawn(exe, [`--remote-debugging-port=${port}`], { env: { ...process.env, HOME: home }, stdio: "ignore" });
const result = { exe, pid: app.pid, ok: true, problems: [] };
const problem = (text) => (result.ok = false, result.problems.push(text));

let targets = [];
for (let i = 0; i < 90 && !targets.length; i++) {
  targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
  if (!targets.length) await sleep(1000);
}
if (!targets.length) problem("no DevTools page within 90 s");
else {
  result.version = await fetch(`http://127.0.0.1:${port}/json/version`).then((r) => r.json());
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
  const page = browser.contexts()[0].pages()[0];
  await page.locator("#root > *").first().waitFor({ timeout: 60000 });
  result.userAgent = await page.evaluate(() => navigator.userAgent);
  result.gpu = await page.evaluate(() => {
    const out = { webgl2: false, webgl: false, renderer: null };
    for (const t of ["webgl2", "webgl"]) {
      const gl = document.createElement("canvas").getContext(t);
      out[t] = !!gl;
      if (gl && !out.renderer) {
        const i = gl.getExtension("WEBGL_debug_renderer_info");
        out.renderer = i ? gl.getParameter(i.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
      }
    }
    return out;
  });
  await sleep(3000); // let the renderer, GPU and utility helpers all start

  const status = (pid, key) => (readFileSync(`/proc/${pid}/status`, "utf8").match(new RegExp(`^${key}:\\s*(.*)$`, "m")) ?? [])[1];
  const all = readdirSync("/proc").filter((n) => /^\d+$/.test(n)).map(Number);
  const info = (pid) => {
    try {
      const args = readFileSync(`/proc/${pid}/cmdline`, "utf8").split("\0").filter(Boolean);
      return { pid, ppid: Number(status(pid, "PPid")), args };
    } catch { return null; }
  };
  const procs = all.map(info).filter(Boolean);
  const tree = new Set([app.pid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const p of procs) if (tree.has(p.ppid) && !tree.has(p.pid)) (tree.add(p.pid), (grew = true));
  }
  const ns = (pid, kind) => { try { return readlinkSync(`/proc/${pid}/ns/${kind}`); } catch { return "?"; } };
  result.processes = [...tree].map((pid) => {
    const p = procs.find((q) => q.pid === pid);
    if (!p) return null;
    return {
      pid,
      type: p.args.find((a) => a.startsWith("--type="))?.slice(7) ?? "browser",
      sandboxOffFlags: p.args.filter((a) => /no-sandbox|disable-setuid-sandbox|disable-seccomp|disable-namespace-sandbox|in-process-gpu|single-process/.test(a)),
      userns: ns(pid, "user"), pidns: ns(pid, "pid"), netns: ns(pid, "net"),
      // Seccomp_filters counts the filters stacked on the process: the container's own is one, so a child the Chromium sandbox
      // filtered has more than the browser process has.
      seccomp: status(pid, "Seccomp"), seccompFilters: status(pid, "Seccomp_filters"), noNewPrivs: status(pid, "NoNewPrivs"), capEff: status(pid, "CapEff"),
    };
  }).filter(Boolean);
  // The switches each kind of process runs with (values cut): whether the GPU is on or off shows here.
  result.switches = {};
  for (const pr of procs.filter((q) => tree.has(q.pid))) {
    const type = pr.args.find((a) => a.startsWith("--type="))?.slice(7) ?? "browser";
    result.switches[type] ??= [...new Set(pr.args.filter((a) => a.startsWith("--")).map((a) => a.slice(0, 90)))].filter((a) => !/^--(user-data-dir|log-file|field-trial-handle|mojo-platform-channel-handle|crashpad|metrics-shmem|shared-files|enable-crash-reporter)/.test(a));
  }
  const browserProc = result.processes.find((p) => p.type === "browser");
  const flagged = result.processes.filter((p) => p.sandboxOffFlags.length);
  if (flagged.length) problem(`sandbox-off switches on: ${flagged.map((p) => `${p.type} ${p.sandboxOffFlags}`).join("; ")}`);
  // Children forked from the zygote keep its --type, so a sandboxed child is told by its namespaces, not its name.
  const sandboxed = result.processes.filter((p) => p.pid !== browserProc.pid && p.userns !== browserProc.userns && p.pidns !== browserProc.pidns);
  result.sandboxedChildren = sandboxed.map((p) => p.pid);
  result.unsandboxedChildren = result.processes.filter((p) => p.pid !== browserProc.pid && !sandboxed.includes(p)).map((p) => `${p.type}:${p.pid}`);
  if (!sandboxed.length) problem("no child process runs in its own user and pid namespace: the Chromium sandbox is not in effect");
  // Layer 2 is Chromium's own seccomp-BPF filter, stacked on the container's: the children it filtered have more filters than
  // the browser process. The namespace init and zygote helpers (one keeps CAP_SYS_CHROOT) are not filtered, by design.
  const base = Number(browserProc.seccompFilters ?? 0);
  const filtered = sandboxed.filter((r) => Number(r.seccompFilters) > base);
  result.layer2 = { browserFilters: base, childrenWithMoreFilters: filtered.map((r) => r.pid), sandboxedWithoutExtraFilter: sandboxed.filter((r) => !filtered.includes(r)).map((r) => r.pid) };
  if (!sandboxed.length) { /* reported above */ } else if (base && !filtered.length) problem("no sandboxed child has a seccomp-BPF filter beyond the browser process's: Chromium's layer 2 (seccomp-BPF) sandbox is not in effect");
  if (!result.processes.some((p) => p.type === "renderer") && !result.processes.some((p) => p.type === "zygote")) problem("no renderer or zygote process seen");
  // chrome://sandbox, when CEF serves it.
  try {
    await page.goto("chrome://sandbox", { timeout: 10000 });
    result.chromeSandboxPage = (await page.evaluate(() => document.body.innerText)).trim().slice(0, 1500);
  } catch (e) { result.chromeSandboxPage = `not available: ${String(e).split("\n")[0]}`; }
  await browser.close().catch(() => {});
}
app.kill("SIGKILL");
console.log(JSON.stringify(result, null, 1));
process.exit(result.ok ? 0 : 1);
````

### `lib/idle.mjs`

<!-- file: lib/idle.mjs -->
````js
// CPU of the idle app's whole process tree, per thread, from /proc: the budget in plans/ade.md is 2.4 s per 60 s, and
// tauri-apps/tauri#16189 is the browser's main thread spinning at 100% of a core with no voluntary context switches.
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, readdirSync } from "node:fs";

const exe = process.env.ADE_APP;
const SETTLE_S = Number(process.env.ADE_IDLE_SETTLE ?? 20);
const WINDOW_S = Number(process.env.ADE_IDLE_WINDOW ?? 60);
const HZ = 100; // CLK_TCK on Linux
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const home = mkdtempSync("/tmp/ade-t3-6517-idle-");
const app = spawn(exe, [], { env: { ...process.env, HOME: home }, stdio: "ignore" });
const read = (p) => { try { return readFileSync(p, "utf8"); } catch { return null; } };

function tree() {
  const procs = readdirSync("/proc").filter((n) => /^\d+$/.test(n)).map((n) => {
    const stat = read(`/proc/${n}/stat`);
    return stat && { pid: Number(n), ppid: Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]) };
  }).filter(Boolean);
  const pids = new Set([app.pid]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const p of procs) if (pids.has(p.ppid) && !pids.has(p.pid)) (pids.add(p.pid), (grew = true));
  }
  return [...pids];
}
function sample() {
  const threads = new Map();
  let rssKb = 0;
  for (const pid of tree()) {
    const cmd = (read(`/proc/${pid}/cmdline`) ?? "").split("\0");
    const type = cmd.find((a) => a.startsWith("--type="))?.slice(7) ?? "browser";
    rssKb += Number((read(`/proc/${pid}/status`)?.match(/^VmRSS:\s*(\d+)/m) ?? [])[1] ?? 0);
    for (const tid of readdirSync(`/proc/${pid}/task`)) {
      const stat = read(`/proc/${pid}/task/${tid}/stat`);
      if (!stat) continue;
      const comm = stat.slice(stat.indexOf("(") + 1, stat.lastIndexOf(")"));
      const f = stat.slice(stat.lastIndexOf(")") + 2).split(" ");
      const vol = Number((read(`/proc/${pid}/task/${tid}/status`)?.match(/^voluntary_ctxt_switches:\s*(\d+)/m) ?? [])[1] ?? 0);
      threads.set(`${pid}/${tid}`, { pid, tid: Number(tid), type, comm, ticks: Number(f[11]) + Number(f[12]), vol, main: pid === Number(tid) });
    }
  }
  return { threads, rssMb: rssKb / 1024 };
}

await sleep(SETTLE_S * 1000);
const a = sample();
const t0 = Date.now();
await sleep(WINDOW_S * 1000);
const b = sample();
const wall = (Date.now() - t0) / 1000;
let total = 0;
const rows = [];
for (const [key, tb] of b.threads) {
  const ta = a.threads.get(key);
  const cpu = (tb.ticks - (ta?.ticks ?? 0)) / HZ; // a thread new since the first sample counts whole
  total += cpu;
  rows.push({ proc: tb.type, pid: tb.pid, tid: tb.tid, comm: tb.comm, mainThread: tb.main, cpuS: +cpu.toFixed(2), busyPct: +((cpu / wall) * 100).toFixed(1), voluntarySwitches: tb.vol - (ta?.vol ?? 0) });
}
rows.sort((p, q) => q.cpuS - p.cpuS);
const browserMain = rows.find((r) => r.proc === "browser" && r.mainThread);
const result = {
  exe, settleS: SETTLE_S, windowS: WINDOW_S, wallS: +wall.toFixed(1),
  cpuS: +total.toFixed(2), cpuPer60s: +((total / wall) * 60).toFixed(2), budgetPer60s: 2.4,
  rssMb: +b.rssMb.toFixed(0), processes: new Set([...b.threads.values()].map((t) => t.pid)).size,
  browserMainThread: browserMain,
  // the issue: the browser main thread never sleeps: >50% busy and fewer wake-ups than one per second
  spinsLikeIssue16189: !!browserMain && browserMain.busyPct > 50 && browserMain.voluntarySwitches < wall,
  topThreads: rows.slice(0, 8),
  ok: (total / wall) * 60 <= 2.4,
};
app.kill("SIGKILL");
console.log(JSON.stringify(result, null, 1));
process.exit(result.ok ? 0 : 1);
````

### `lib/kbd.mjs`

<!-- file: lib/kbd.mjs -->
````js
// Keyboard input through the real X11 path (XTEST, as a person's keyboard) in the packaged app. Scenarios follow
// tauri-apps/tauri#16251 and #16351, which ADR 0008 waits on: keys lost after the window is activated without a click.
// A page-side keydown listener says whether a key reached the page; nothing here uses CDP's synthetic key events.
// Usage: node kbd.mjs nowm|openbox   (nowm: no window manager, as tauri.yml's xvfb-run; openbox: ICCCM and EWMH focus.)
import { chromium } from "@playwright/test";
import { execFileSync, spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";

const mode = process.argv[2] ?? "nowm";
const exe = process.env.ADE_APP;
const port = mode === "openbox" ? 9431 : 9430;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const x = (cmd, ...args) => { try { return execFileSync(cmd, args, { encoding: "utf8" }).trim(); } catch (e) { return `ERR ${e.status}`; } };
const result = { mode, scenarios: [], ok: true };

const wm = mode === "openbox" ? spawn("openbox", [], { stdio: "ignore" }) : null;
await sleep(mode === "openbox" ? 2000 : 200);
// Control: a plain X client under the same window manager must get the same XTEST key. If xev does not, the harness is at fault, not the app.
{
  let out = "";
  const xev = spawn("xev", ["-geometry", "300x200+400+300", "-event", "keyboard"], { stdio: ["ignore", "pipe", "ignore"] });
  xev.stdout.on("data", (d) => (out += d));
  await sleep(1200);
  const xw = x("xdotool", "search", "--onlyvisible", "--name", "Event Tester").split("\n")[0];
  if (xw && !/^ERR/.test(xw)) { if (mode === "openbox") x("xdotool", "windowactivate", "--sync", xw); else x("xdotool", "windowfocus", xw); }
  await sleep(400);
  x("xdotool", "mousemove", "--sync", "--window", xw, "100", "100");
  x("xdotool", "click", "1");
  await sleep(300);
  x("xdotool", "key", "--clearmodifiers", "x");
  await sleep(500);
  result.control = { client: "xev", window: xw, keyPressSeen: /KeyPress/.test(out) && /keysym 0x78/.test(out) };
  xev.kill("SIGKILL");
  await sleep(300);
}
const home = mkdtempSync("/tmp/ade-t3-6517-kbd-");
const app = spawn(exe, [`--remote-debugging-port=${port}`], { env: { ...process.env, HOME: home }, stdio: "ignore" });
let targets = [];
for (let i = 0; i < 90 && !targets.length; i++) {
  targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
  if (!targets.length) await sleep(1000);
}
const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
const page = browser.contexts()[0].pages()[0];
await page.locator("#root > *").first().waitFor({ timeout: 60000 });
await sleep(2000);
await page.evaluate(() => {
  window.__keys = [];
  window.__ptr = [];
  window.__focus = [];
  addEventListener("keydown", (e) => window.__keys.push(e.key), true);
  for (const t of ["pointerdown", "mousedown", "click"]) addEventListener(t, () => window.__ptr.push(t), true);
  for (const t of ["focus", "blur"]) addEventListener(t, () => window.__focus.push(t), true);
});

// The app's top-level X window: the visible one of its pid with the largest area.
const wids = x("xdotool", "search", "--onlyvisible", "--pid", String(app.pid)).split("\n").filter((s) => /^\d+$/.test(s));
const area = (w) => { const g = x("xdotool", "getwindowgeometry", "--shell", w); const m = Object.fromEntries(g.split("\n").map((l) => l.split("="))); return Number(m.WIDTH) * Number(m.HEIGHT); };
const wid = wids.sort((a, b) => area(b) - area(a))[0];
result.window = { wid, candidates: wids, geometry: x("xdotool", "getwindowgeometry", wid) };
result.tree = x("xwininfo", "-root", "-tree").split("\n").slice(0, 25);
result.windowHints = {
  wmHints: x("xprop", "-id", wid, "WM_HINTS"),
  wmProtocols: x("xprop", "-id", wid, "WM_PROTOCOLS"),
  netWmState: x("xprop", "-id", wid, "_NET_WM_STATE"),
  allowedActions: x("xprop", "-id", wid, "_NET_WM_ALLOWED_ACTIONS").slice(0, 200),
};

const activate = (w) => (mode === "openbox" ? x("xdotool", "windowactivate", "--sync", w) : x("xdotool", "windowfocus", w));
const clickPage = async () => { x("xdotool", "mousemove", "--sync", "--window", wid, "640", "400"); await sleep(200); x("xdotool", "click", "1"); await sleep(500); };
let ptrSeen = 0;
async function press(label, key, expectActivation) {
  const before = await page.evaluate(() => window.__keys.length);
  x("xdotool", "key", "--clearmodifiers", key);
  await sleep(700);
  const state = await page.evaluate((b) => ({ delivered: window.__keys.length > b, hasFocus: document.hasFocus(), active: document.activeElement?.tagName, pointerEvents: window.__ptr.length, focusEvents: window.__focus.slice(-4) }), before);
  const row = { label, key, ...state, xFocus: x("xdotool", "getwindowfocus"), activeWindow: x("xprop", "-root", "_NET_ACTIVE_WINDOW"), pointer: x("xdotool", "getmouselocation"), expectActivation };
  result.scenarios.push(row);
  return row.delivered;
}

await press("S0 launch, no activation, no click", "x");
activate(wid);
await sleep(500);
await press("S1 window activated, no click", "x");
await clickPage();
const s2 = await press("S2 after a click in the page", "x");
// Focus goes to another client, then back through activation, as alt-tab does.
const dummy = spawn("xmessage", ["-geometry", "240x80+20+20", "away"], { stdio: "ignore" });
await sleep(1200);
const dw = x("xdotool", "search", "--onlyvisible", "--class", "xmessage").split("\n")[0];
if (dw && !/^ERR/.test(dw)) activate(dw);
await sleep(600);
dummy.kill();
await sleep(400);
activate(wid);
await sleep(600);
await press("S3 focus left and came back through activation, no click", "x");
const recovered = await clickPage().then(() => press("S4 after a click in the page again", "x"));

// Text, not only keydown: the command palette opens on ctrl+k and takes typed text.
await clickPage();
x("xdotool", "key", "--clearmodifiers", "ctrl+k");
await sleep(800);
x("xdotool", "type", "--delay", "40", "settings");
await sleep(500);
result.palette = await page.evaluate(() => {
  const input = document.querySelector('[role="dialog"] input, [cmdk-input], input[role="combobox"]');
  return { dialog: !!document.querySelector('[role="dialog"]'), typed: input?.value ?? null };
});
x("xdotool", "key", "Escape");

// Where does the key stop? Under a window manager, try X focus set directly (XSetInputFocus, not through the WM) on the
// top-level and on every large window below it, and see which one lets a real key through to the page.
if (mode === "openbox") {
  const tryKey = async (label, target) => {
    const before = await page.evaluate(() => window.__keys.length);
    x("xdotool", "windowfocus", target);
    await sleep(300);
    const focus = x("xdotool", "getwindowfocus");
    x("xdotool", "key", "--clearmodifiers", "x");
    await sleep(500);
    return { label, target, xFocusAfter: focus, delivered: await page.evaluate((b) => window.__keys.length > b, before) };
  };
  const sub = x("xwininfo", "-id", wid, "-tree").split("\n");
  const kids = sub.map((l) => l.match(/^\s+(0x[0-9a-f]+) .*\s(\d+)x(\d+)\+/)).filter((m) => m && Number(m[2]) >= 200 && Number(m[3]) >= 200).map((m) => String(parseInt(m[1], 16)));
  result.focusExperiments = [await tryKey("X focus set directly on the top-level", wid)];
  for (const k of kids) result.focusExperiments.push(await tryKey("X focus set directly on a Chromium child window", k));
  await clickPage();
  result.focusExperiments.push(await tryKey("direct focus on the top-level, then a click already done", wid));
}
{
  const before = await page.evaluate(() => window.__keys.length);
  await page.keyboard.press("y");
  result.cdpKeyControl = { delivered: await page.evaluate((b) => window.__keys.length > b, before) };
}
result.summary = {
  keysAfterClick: s2,
  keysAfterActivationWithoutClick: result.scenarios.filter((s) => /no click/.test(s.label) && /activated|came back/.test(s.label)).every((s) => s.delivered),
  startupKeysDelivered: result.scenarios[0].delivered,
  typedIntoPalette: result.palette.typed === "settings",
  clickRecovers: recovered,
};
result.ok = result.summary.keysAfterClick && result.summary.keysAfterActivationWithoutClick && result.summary.typedIntoPalette;
await browser.close().catch(() => {});
app.kill("SIGKILL");
wm?.kill("SIGKILL");
console.log(JSON.stringify(result, null, 1));
process.exit(result.ok ? 0 : 1);
````

### `lib/sandbox-probe.mjs`

<!-- file: lib/sandbox-probe.mjs -->
````js
// Feasibility probe, run before any build: can a stock Chromium start with its sandbox ON in this container?
// Playwright's headless shell stands in for CEF here; the layers (user namespace, seccomp-bpf) are the same ones.
// Passes when a renderer runs in its own user and pid namespace with a seccomp filter and nothing turns the sandbox off.
import { chromium } from "@playwright/test";
import { readFileSync, readdirSync, readlinkSync } from "node:fs";

const browser = await chromium.launch({ chromiumSandbox: true });
const page = await browser.newPage();
await page.goto("data:text/html,<title>probe</title><p>hello");
const read = (p) => { try { return readFileSync(p, "utf8"); } catch { return null; } };
const status = (pid, key) => (read(`/proc/${pid}/status`)?.match(new RegExp(`^${key}:\\s*(.*)$`, "m")) ?? [])[1];
const ns = (pid, kind) => { try { return readlinkSync(`/proc/${pid}/ns/${kind}`); } catch { return "?"; } };
const rows = readdirSync("/proc").filter((n) => /^\d+$/.test(n)).map((pid) => {
  const args = (read(`/proc/${pid}/cmdline`) ?? "").split("\0");
  if (!args[0].includes("headless_shell") && !args[0].includes("chrome")) return null;
  return {
    pid: Number(pid),
    type: args.find((a) => a.startsWith("--type="))?.slice(7) ?? "browser",
    off: args.filter((a) => /no-sandbox|disable-setuid-sandbox|disable-seccomp|disable-namespace-sandbox/.test(a)),
    userns: ns(pid, "user"), pidns: ns(pid, "pid"), seccomp: status(pid, "Seccomp"), nnp: status(pid, "NoNewPrivs"),
  };
}).filter(Boolean);
console.table(rows);
const main = rows.find((r) => r.type === "browser");
// Children forked from the zygote keep its --type, so a sandboxed child is told by its namespaces, not its name.
const sandboxed = rows.filter((r) => r.pid !== main?.pid && r.userns !== main?.userns && r.pidns !== main?.pidns);
const problems = [];
if (!sandboxed.length) problems.push("no child runs in its own user and pid namespace");
if (rows.some((r) => r.off.length)) problems.push("a sandbox-off switch is set");
for (const r of sandboxed) if (r.seccomp !== "2") problems.push(`child ${r.pid} is in its own namespaces but has no seccomp filter`);
console.log("version", browser.version(), "uname", process.arch);
console.log(problems.length ? `PROBE FAILED: ${problems.join("; ")}` : "PROBE OK: renderers are in their own user namespace under seccomp, sandbox on");
await browser.close();
process.exit(problems.length ? 1 : 0);
````

### `lib/viewport.mjs`

<!-- file: lib/viewport.mjs -->
````js
// e2e/navigation.e2e.ts:3 and activity.e2e.ts:189 narrow the page with Emulation.setDeviceMetricsOverride and page.setViewportSize and
// expect the layout to follow (below 768 px the sidebar is an overlay). On Linux the sidebar stayed visible. Does the emulation
// reach the page here, and does a real change of the window size?
import { chromium } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";

const exe = process.env.ADE_APP;
const port = 9460;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const home = mkdtempSync("/tmp/ade-t3-6517-viewport-");
const app = spawn(exe, [`--remote-debugging-port=${port}`], { env: { ...process.env, HOME: home }, stdio: "ignore" });
let targets = [];
for (let i = 0; i < 90 && !targets.length; i++) {
  targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
  if (!targets.length) await sleep(1000);
}
const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
const page = browser.contexts()[0].pages()[0];
await page.locator("#root > *").first().waitFor({ timeout: 60000 });
const read = () => page.evaluate(() => ({
  innerWidth, outerWidth, visualViewport: visualViewport?.width, clientWidth: document.documentElement.clientWidth,
  narrow: matchMedia("(max-width: 767px)").matches, dpr: devicePixelRatio,
  sidebarVisible: !!document.querySelector('aside[aria-label="Sessions"]')?.getBoundingClientRect().width,
}));
const out = { exe, steps: [] };
const step = async (label, fn) => { try { await fn(); } catch (e) { out.steps.push({ label, error: String(e).slice(0, 200) }); return; } await sleep(700); out.steps.push({ label, ...(await read()) }); };
const cdp = await page.context().newCDPSession(page);
await step("start", async () => {});
for (const width of [1100, 720, 460]) await step(`Emulation.setDeviceMetricsOverride width ${width}`, () => cdp.send("Emulation.setDeviceMetricsOverride", { width, height: 780, deviceScaleFactor: 2, mobile: false }));
await step("Emulation.clearDeviceMetricsOverride", () => cdp.send("Emulation.clearDeviceMetricsOverride"));
await step("page.setViewportSize 460x680", () => page.setViewportSize({ width: 460, height: 680 }));
await step("page.setViewportSize 1100x780", () => page.setViewportSize({ width: 1100, height: 780 }));
await step("Browser.setWindowBounds 720x780 (the real window)", async () => {
  const { windowId } = await cdp.send("Browser.getWindowForTarget");
  out.windowBefore = (await cdp.send("Browser.getWindowBounds", { windowId })).bounds;
  await cdp.send("Browser.setWindowBounds", { windowId, bounds: { width: 720, height: 780 } });
  out.windowAfter = (await cdp.send("Browser.getWindowBounds", { windowId })).bounds;
});
out.ok = out.steps.find((s) => s.label.includes("width 720"))?.narrow === true;
await browser.close().catch(() => {});
app.kill("SIGKILL");
console.log(JSON.stringify(out, null, 1));
process.exit(out.ok ? 0 : 1);
````

### `lib/webgl.mjs`

<!-- file: lib/webgl.mjs -->
````js
// WebGL in the packaged app on a machine with no GPU (Xvfb, a container): the terminal and the bench need WebGL2. Each variant
// starts the app with extra Chromium switches on its command line (CEF reads them from argv, as it does --remote-debugging-port)
// and asks the page for a WebGL2 context and its renderer. The GPU process's own log lines are kept for the first failing variant.
import { chromium } from "@playwright/test";
import { spawn } from "node:child_process";
import { mkdtempSync } from "node:fs";

const exe = process.env.ADE_APP;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const variants = [
  { name: "default", flags: [] },
  { name: "enable-unsafe-swiftshader", flags: ["--enable-unsafe-swiftshader"] },
  { name: "use-angle=swiftshader + unsafe", flags: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader"] },
  { name: "use-gl=angle use-angle=swiftshader-webgl + unsafe", flags: ["--use-gl=angle", "--use-angle=swiftshader-webgl", "--enable-unsafe-swiftshader"] },
  { name: "ignore-gpu-blocklist + unsafe", flags: ["--ignore-gpu-blocklist", "--enable-unsafe-swiftshader"] },
];
const results = [];
let port = 9440;
for (const v of variants) {
  port++;
  const home = mkdtempSync("/tmp/ade-t3-6517-webgl-");
  let log = "";
  const app = spawn(exe, [`--remote-debugging-port=${port}`, ...v.flags], { env: { ...process.env, HOME: home }, stdio: ["ignore", "pipe", "pipe"] });
  app.stdout.on("data", (d) => (log += d));
  app.stderr.on("data", (d) => (log += d));
  const row = { variant: v.name, flags: v.flags };
  try {
    let targets = [];
    for (let i = 0; i < 90 && !targets.length; i++) {
      targets = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json()).catch(() => []);
      if (!targets.length) await sleep(1000);
    }
    const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
    const page = browser.contexts()[0].pages()[0];
    await page.locator("#root > *").first().waitFor({ timeout: 60000 });
    row.page = await page.evaluate(() => {
      const out = {};
      for (const t of ["webgl2", "webgl"]) {
        const gl = document.createElement("canvas").getContext(t);
        out[t] = !!gl;
        if (gl && !out.renderer) {
          const i = gl.getExtension("WEBGL_debug_renderer_info");
          out.renderer = i ? gl.getParameter(i.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
        }
      }
      return out;
    });
    // Why: the browser's own account of its GPU features (what chrome://gpu lists), over CDP.
    try {
      const session = await browser.newBrowserCDPSession();
      const info = (await session.send("SystemInfo.getInfo")).gpu;
      row.featureStatus = info.featureStatus;
      row.devices = (info.devices ?? []).map((d) => `${d.vendorString ?? ""} ${d.deviceString ?? ""}`.trim());
      row.glRenderer = info.auxAttributes?.glRenderer ?? info.auxAttributes?.gl_renderer;
      row.driverBugWorkarounds = (info.driverBugWorkarounds ?? []).slice(0, 12);
    } catch (e) { row.featureStatusError = String(e).slice(0, 160); }
    await browser.close().catch(() => {});
  } catch (e) {
    row.error = String(e).slice(0, 300);
  }
  row.gpuLog = log.split("\n").filter((l) => /gpu|angle|swiftshader|vulkan|webgl|gl_|egl|glx/i.test(l)).slice(0, 12).map((l) => l.slice(0, 260));
  app.kill("SIGKILL");
  results.push(row);
  await sleep(1500);
}
const out = { exe, results, firstWorking: results.find((r) => r.page?.webgl2)?.variant ?? null };
console.log(JSON.stringify(out, null, 1));
process.exit(out.firstWorking ? 0 : 1);
````

### `patches/linux-webgl-and-focus.diff`

<!-- file: patches/linux-webgl-and-focus.diff -->
````diff
--- a/ade/tauri/src/main.rs	2026-12-20 18:10:13
+++ b/ade/tauri/src/main.rs	2026-12-20 18:58:26
@@ -135,6 +135,15 @@
     // The end to end tests drive the window over CDP. A listening port lets any local process drive it, so only on ask.
     let debugging_port = args.iter().find_map(|arg| arg.strip_prefix("--remote-debugging-port=")).and_then(|port| port.parse().ok());
     let mut cef = tauri_runtime_cef::Cef::default();
+    // EXPERIMENT (linux-evidence): a machine with no GPU (Xvfb, a container, a CI runner) blocklists WebGL, and the terminal
+    // needs WebGL2. SwiftShader is Chromium's software fallback; the process command line is ignored in a shipped app, so
+    // the switch has to be set here.
+    #[cfg(target_os = "linux")]
+    {
+        cef = cef.command_line_arg("ignore-gpu-blocklist", None::<String>);
+        cef = cef.command_line_arg("use-gl", Some("angle"));
+        cef = cef.command_line_arg("use-angle", Some("gl"));
+    }
     if let Some(port) = debugging_port {
         // A profile that ever ran without the port keeps the server pinned off in its Local State, so a CDP run gets
         // its own cache root, away from the user's profile and its lock.
@@ -191,6 +200,20 @@
     };
     let app = tauri::Builder::default()
         .runtime(cef)
+        // EXPERIMENT (linux-evidence): under a window manager the toplevel gets X focus but the CEF child never does, so keys
+        // do not reach the page (XSetInputFocus set by hand works). Hand the focus to the browser when the window gets it.
+        .on_window_event(|window, event| {
+            #[cfg(target_os = "linux")]
+            {
+                if let tauri::WindowEvent::Focused(true) = event
+                    && let Some(webview) = window.app_handle().get_webview_window(window.label())
+                {
+                    let _ = AsRef::<tauri::Webview>::as_ref(&webview).set_focus();
+                }
+            }
+            #[cfg(not(target_os = "linux"))]
+            let _ = (window, event);
+        })
         .manage(sidebar::Missing(ade_core::sidebar::missing(&store)))
         .manage(std::sync::Mutex::new(store))
         .plugin(tauri_plugin_notification::init())
````

