# Zamykanie Agent.app na macOS: watchdog teardownu Chromium

Diagnoza objawu „Teardown watchdog expired; recording dump and terminating.” przy zamykaniu aplikacji. Wszystkie pomiary, testy i analizy logów wykonano 2026-12-20 na Studio (Apple M1 Max, 8 rdzeni P i 2 E, 32 GB, macOS 27.3 26C62). Działały we własnej kopii `/tmp/ade-t3-6517-cef-quit-S7fUck`, z osobnymi `HOME`, `CFFIXED_USER_HOME` i `TMPDIR`, na portach 33700–33759, z jedną aplikacją CEF naraz. Pliki produkcyjne pozostały bez zmian. Nowy jest tylko test [teardown.e2e.ts](../../ade/web/e2e/teardown.e2e.ts) i ten opis.

## Wynik

1. Aplikację zabija watchdog Chromium na macOS ([`shutdown_watchdog_mac.cc`](#watchdog)). Uzbraja się w `BrowserProcessImpl::StartTearDown`, wewnątrz `cef::shutdown()`. Po 10 s wypisuje ten komunikat i kończy proces przez `_exit(2)` (`RESULT_CODE_HUNG`).
2. Te 10 s obejmuje oczekiwanie przeglądarki, nawet do 10 s, na wyjście procesu usługi sieciowej. Obejmuje też zadania `BLOCK_SHUTDOWN` puli wątków. Część z nich ma priorytet `BEST_EFFORT` i biegnie z QoS `background`. Jeśli takie zadanie już wisi w wywołaniu blokującym, nikt go nie podnosi.
3. Odtworzenie jest deterministyczne. Zatrzymaną usługę sieciową przeglądarka czeka 7 s i kończy z kodem 0. Usługę zatrzymaną na stałe watchdog przerywa 10,006–10,017 s po starcie teardownu, z kodem 2 (tabela w [Odtworzenie](#odtworzenie)).
4. Własna praca ADE przy wyjściu (`RunEvent::Exit`) kończy się przed `cef::shutdown()`, więc nie zużywa tych 10 s. Od `quit` do startu teardownu mija 30–67 ms (`td2`, `td4`, `offset1`).
5. Wszystkie 13 przypadków to e2e na Studio, które tego dnia dzieliło wiele równoległych przebiegów i kompilacji. W czterech przypadkach znam czas zamknięcia: nav15 ×2, nav16 i `real1`. We wszystkich czterech zamknięcie zaczęło się 2,5–5 s po starcie aplikacji na świeżym profilu, a przy `real1` w trakcie skoku obciążenia z 8,9 do 74,8. Przy obciążeniu 11–69, bez wstrzykiwania usterek, zmierzyłem 99 zamknięć. Wszystkie miały kod 0, najdłuższe trwało 2,9 s.
6. Nie ma dowodu regresji ani w aplikacji, ani w CEF. Kod watchdoga jest identyczny w Chromium 154.0.8037.98, z którego ADE korzystało do `d876ec3d`, i w 156.0.8078.96. Zabicia występowały już na nav6–nav8, od 16:57. Ówczesny `quit()` w e2e ignorował kod wyjścia i komunikat watchdoga, więc 7 takich testów przeszło jako ✓. Obecny `quit()` z drzewa roboczego zamienia każde zabicie w błąd testu. Nie mierzyłem, czy zmiany między nav6 a nav16 wydłużyły teardown.
7. Zmiana w repo nie wyłączy watchdoga. Wyłączają go tylko `--test-type` i podłączony debugger. Szczegóły w [Minimalne zmiany](#minimalne-zmiany).

## Wersje

| Element | Wartość |
|---|---|
| Paczka | `/tmp/ade-t3-6517.S7fUck/nav16/dist/tauri/Agent.app/Contents/MacOS/ade-tauri`, SHA-256 `0617c1838aead9c55de42ab47f4448244398b95a587ddfdaf011de282fe4cafd`, 0.1.138, UUID `AA2251E4-8C5E-3CC1-B139-04C771084416` (bez symboli) |
| CLI dla testów serve | `/tmp/ade-t3-6517.S7fUck/nav16/agent-16`, SHA-256 `351bedf4438cff35e5a89a996fd8283c4628f60b7a217b54d88d1d723d557047` |
| CEF | 156.0.30+g6028375+chromium-156.0.8078.96, commit CEF `6028375a4532fb89d23b58635f5c0d3a82c93959`, UUID frameworka `4C4C4449-5555-3144-A12B-2215FEBAADFD` |
| Chromium | 156.0.8078.96, `2ad9b7f5a86846e0b264090723a6a78964bb84c4` (refs/branch-heads/8078@{#2121}) |
| Symbole | `cef_binary_156.0.30+g6028375+chromium-156.0.8078.96_macosarm64_release_symbols`, SHA-1 `d65e7f78dc285e2fd8ce05305e7034cb321b17f5` zgodne z `index.json` CEF |
| Skrzynki | `cef`/`cef-dll-sys` 156.6.1+156.0.30, `tauri` 3.0.0-alpha.7, `tauri-runtime-cef` 3.0.0-alpha.8 ([Cargo.lock](../../ade/Cargo.lock)) |
| Wcześniejszy CEF | 154.0.34+g14c5a08+chromium-154.0.8037.98 (`cef` 154.5.0+154.0.34) do `d876ec3d` z 2026-12-14 |
| Narzędzia | Playwright 1.66.0, bun 1.5.0 (`bun install --frozen-lockfile`: bez zmian), [app.ts](../../ade/web/e2e/app.ts) SHA-256 `552a7b3d…`, [app-cdp.ts](../../ade/web/e2e/app-cdp.ts) `77544279…` |

## Mechanizm w źródłach

Źródła Chromium pobrałem z `chromium.googlesource.com` dokładnie dla rewizji `2ad9b7f5`, a dla porównania także tagu 154.0.8037.98. Kopie leżą w `/tmp/ade-t3-6517-cef-quit-S7fUck/chromium/`, `patch.cfg` CEF w `cef-src/`. Numery linii dotyczą tych plików.

### Watchdog

- `chrome/browser/shutdown_watchdog_mac.cc`: `GetEmergencyTimeout()` zwraca 10 s w buildzie release, a 60 s w buildach debug i z sanitizerami. `WatchdogsEnabled()` wyłącza mechanizm wyłącznie przy `--test-type` albo `BeingDebugged()`. Nie ma flagi funkcji ani przełącznika. `TearDownWatchdog::ThreadMain` czeka na `OnShutdownComplete()`, a gdy czas minie, wykonuje `RAW_LOG(ERROR, "Teardown watchdog expired; …")`, potem `DumpWithoutCrashing()` i `_exit(content::RESULT_CODE_HUNG)`. W paczce nie ma `crash_reporter.cfg`, więc Crashpad nie jest skonfigurowany. Nie sprawdzałem, czy powstaje zrzut.
- `chrome/browser/browser_process_impl.cc:606-609`: `StartTearDown()` woła `shutdown_watchdog::OnBrowserTearDownStarted()`. Ta sama funkcja zatrzymuje serwer DevTools (`remote_debugging_server_.reset()`, :655), dlatego zerwanie połączenia CDP wyznacza początek odliczania. Dalej usuwa `profile_manager_` (:687) i wywołuje `local_state_->CommitPendingWrite()` (:739).
- `chrome/browser/chrome_browser_main.cc:896`: watchdog dostaje sygnał końca w `~ChromeBrowserMainParts`.
- Wersja z tagu 154.0.8037.98 jest identyczna co do bajtu (`diff` pusty). W `browser_process_impl.cc` 154 wywołanie stoi w :602.
- `patch/patch.cfg` CEF dla `6028375a` (930 linii) nie wymienia watchdoga. Nie przeglądałem samych łatek, ale odtworzenie pokazuje, że w buildzie CEF 156.0.30 watchdog działa: wypisuje komunikat i kończy proces kodem 2.

### Co obejmuje budżet

`content/browser/browser_main_loop.cc:1192` `ShutdownThreadsAndCleanUp()` wykonuje kroki w kolejności:

1. `PostMainMessageLoopRun()` (:1223), czyli `StartTearDown` i uzbrojenie watchdoga.
2. midi, TTS.
3. `ShutDownNetworkService()` (:1243).
4. `BrowserProcessIOThread::ProcessHostCleanUp()` (:1245).
5. `ResetThread_IO` (:1292).
6. `ThreadPoolInstance::Get()->Shutdown()` (:1305), czyli `TaskTracker::CompleteShutdown`.

- `content/browser/browser_process_io_thread.cc:108-145` przy każdym zamknięciu czeka na proces usługi sieciowej („cookies and cache are flushed”, crbug.com/841001), poza ChromeOS do `kMaxSecondsToWaitForNetworkProcess = 10` s (:123). Dopiero potem woła `TerminateAll()`. Dla ChromeOS ten sam plik skraca czekanie do 1 s, z komentarzem: „ChromeOS will kill the browser process if it doesn't shut down within 3 seconds” (:119-121). Na macOS oba limity wynoszą 10 s, a watchdog startuje wcześniej, więc wygrywa.
- `ThreadPoolImpl::Shutdown` czeka na zadania `BLOCK_SHUTDOWN` i na zadania `SKIP_ON_SHUTDOWN`, które już ruszyły.

### Zadania BEST_EFFORT przy zamykaniu

- `base/threading/platform_thread_apple.mm:284-289`: `kBackground` oznacza `QOS_CLASS_BACKGROUND`, a `kDefault` oznacza `QOS_CLASS_USER_INITIATED`. Robotnicy puli dla `BEST_EFFORT` zaczynają w tle (`environment_config.cc:20-44`).
- `base/task/thread_pool/worker_thread.cc:261-279`: po starcie zamykania robotnik podnosi się do `kDefault` tylko sam i tylko między zadaniami (`MaybeUpdateThreadType`), albo przy wejściu w nowe wywołanie blokujące (`MaybeBoostPriorityForShutdown`, wołane z `thread_group_impl.cc:765`). `ThreadGroupImpl::OnShutdownStarted` (:1012) nie zmienia priorytetu robotników w trakcie zadania. Zadanie, które już czeka w wywołaniu systemowym, zostaje więc w tle.
- `services/network/public/cpp/simple_url_loader.cc:999-1001`: `SaveToFileBodyHandler::FileWriter` zapisuje na sekwencji `{MayBlock, priority, BLOCK_SHUTDOWN}`. Priorytet pochodzi z `GetTaskPriority()` (:401-413), a dla `net::IDLE` daje `BEST_EFFORT`.
- `components/update_client/net/network_impl.cc:172-226`: pobieranie CRX przez updater komponentów korzysta z `DownloadToFile`. Priorytet żądania podnosi do `LOW` tylko build `CHROME_FOR_TESTING`. W tym buildzie zapis CRX jest więc zadaniem `BEST_EFFORT` + `BLOCK_SHUTDOWN`.
- `components/metrics/content/subprocess_metrics_provider.cc:34-36`: scalanie histogramów zakończonych procesów potomnych ma cechy `{BEST_EFFORT, BLOCK_SHUTDOWN}`. Procesy potomne kończą się przy każdym zamknięciu.
- `content/browser/devtools/devtools_http_handler.cc:243-257`: wątek serwera DevTools, aktywny tylko w przebiegach CDP, kończy zadanie `BEST_EFFORT` z domyślnym `SKIP_ON_SHUTDOWN`.

### Ścieżka wyjścia ADE

- [window.rs:148-150](../../ade/tauri/src/window.rs): komenda `quit` wywołuje `exiting()` oraz `app.exit(0)`.
- `tauri-runtime-cef-3.0.0-alpha.8/src/runtime.rs:2182-2206`: `exit_if_done` czeka, aż znikną wszystkie przeglądarki i popupy. Potem wywołuje `RunEvent::Exit` i `event_loop.exit()`. Następnie `run()` (:3715-3724) wraca z `run_app` i dopiero wtedy wywołuje `cef::shutdown()`.
- [main.rs:285-290](../../ade/tauri/src/main.rs): `RunEvent::Exit` zatrzymuje `desktop`, `linked_hosts`, `client_access` i `onboarding`, a potem wykonuje `ade_core::store::settle()`. Wszystko to dzieje się przed teardownem CEF. W pomiarach od `quit` do zerwania CDP mija 30–67 ms.
- [main.rs:156-165](../../ade/tauri/src/main.rs): `Cef::default()` z portem DevTools i `SecretStorage::Mock`. ADE nie zmienia `component_updates`, `safe_browsing` ani `chrome_policy_id`, więc updater komponentów działa domyślnie.

## Odtworzenie

Test zatrzymuje (`SIGSTOP`) usługę sieciową swojej aplikacji, czyli bezpośrednie dziecko procesu przeglądarki z `--utility-sub-type=network.mojom.NetworkService`, a potem zamyka aplikację. Zaraz potem wznawia proces i sprawdza, że się zakończył. Pole „własne” to czas od `quit` do zerwania CDP. „Teardown” to czas od zerwania CDP do wyjścia procesu.

| Przebieg | Obciążenie (1 min) | Usługa sieciowa | Wynik |
|---|---|---|---|
| `stall1` 21:34 (sonda) | 44,6 → 57,3 | zatrzymana 3 s | wyjście po 3972 ms od `quit`, kod 0 |
| `stall1` | | zatrzymana 8 s | 8052 ms, kod 0 |
| `stall1` | | zatrzymana na stałe | „Teardown watchdog expired”, 10 096 ms, kod 2 |
| `td2` 21:43 ([teardown.e2e.ts](../../ade/web/e2e/teardown.e2e.ts)) | 37,6 → 34,1 | zatrzymana 7 s | własne 33 ms, teardown 7008 ms, kod 0 |
| `td2` | | na stałe | własne 37 ms, teardown 10 006 ms, kod 2, watchdog |
| `td4` 21:46 (`--repeat-each=2`) | 43,1 → 19,3 | 7 s | teardown 6982 i 6996 ms, kod 0 |
| `td4` | | na stałe | teardown 10 006 i 10 017 ms, kod 2, watchdog |

Naturalne zabicie w `real1` (PID 62255) trwało dokładnie tyle samo, 10 096 ms od `quit`.

## Zabicia w przebiegach e2e

Czas i PID pochodzą z najbliższej wcześniejszej linii `ApplePersistenceIgnoreState`, czyli ze startu procesu, a nie z chwili zabicia. Logi orkiestratora leżą w `/tmp/ade-t3-6517.S7fUck/`.

| Log | Start, PID | Test | Wynik testu |
|---|---|---|---|
| `serve-tests/runs/nav6-serve.log` | 16:57:27.557, 10032 | `serve-panels.e2e.ts:402` | ✓ 23,1 s |
| `serve-tests/runs/nav6-stop.log` | 17:04:02.484, 34108 | `serve.e2e.ts:553` | ✓ 16,6 s |
| `serve-tests/runs/nav7-activity-turn.log` | 17:20:23.829, 95093 | `serve-panels.e2e.ts:900` | ✓ 21,8 s |
| `serve-tests/runs/nav7-activity-final.log` | 17:21:03.761, 97274 | `activity.e2e.ts:98` | ✓ 14,7 s |
| `serve-tests/runs/nav8-mode.log` | 17:33:34.036, 34948 | `serve-panels.e2e.ts:693` | ✓ 21,7 s |
| `studio-nav8goto.log` | 17:33:37.786, 35061 | `add-project.e2e.ts:319` | ✓ 14,2 s |
| `serve-tests/runs/nav8-mode.log` | 17:33:54.528, 35474 | `serve-panels.e2e.ts:716` | ✓ 16,6 s |
| `serve-tests/runs/nav8-port-popup.log` | 17:43:23.787, 85167 | `window.e2e.ts:153` | ✘ 13,9 s |
| `integrity/nav11wide.log` | 18:50:16.797, 97989 | `migration.e2e.ts:406` | ✘ 14,1 s |
| `studio-nav15welcome.log` | 20:02:22.417, 74402 | `onboarding.e2e.ts:136` | ✘ 13,9 s |
| `studio-nav15history.log` | 20:02:22.440, 74414 | `keys.e2e.ts:143` | ✘ 15,0 s |
| `serve-tests/runs/nav16-history-arrow.log` | 20:53:19.755, 81665 | `serve-history.e2e.ts:119` (Ctrl+R) | ✘ 17,8 s |
| `/tmp/ade-t3-6517-cef-quit-S7fUck/runs/real1.log` (mój) | 21:09:58.194, 62255 | `keys.e2e.ts:127` | ✘, `quit` 2,47 s po starcie, kod 2 po 10 096 ms |

- Dwie aplikacje nav15 wystartowały w odstępie 23 ms, a zamknięcie każdej zaczęło się około 3,8 s i 4,9 s później: czas testu minus 10 s watchdoga. W nav16 okno zniknęło około 20:53:24.15, 4,4 s po starcie, a w ujednoliconym logu nie ma później żadnego wpisu z głównego wątku. W `real1` obciążenie 1-min wzrosło z 8,86 (21:09:44) do 74,77 (21:10:26) w trakcie przebiegu.
- W ujednoliconym logu w oknach 20:02:20–40, 20:53:19–36 i 21:09:58–21:10:12 nie ma wpisów `memorystatus`, kompresora ani swapu poza rutynowymi komunikatami runningboardd. Presji pamięci w chwili zabić nie wykazałem.

## Obciążenie i procesy

| Przebieg (mój) | Obciążenie | Zamknięcia | Czas od `quit` do wyjścia | Kod |
|---|---|---|---|---|
| `probe1` 21:05, świeże profile | 19,7–21,7 | 5 | 85–308 ms | 0 |
| `real3` 21:14, `keys.e2e.ts` | 14,9–16,1 | 13 | 62–465 ms | 0 |
| `window1` 21:20, zamknięcie 1,5 / 2,5 / 15 s po starcie | 19–39 | 9 | 68–287 ms | 0 |
| `real4` 21:25, keys + onboarding | 11,5–15,4 | 21 | do 1737 ms | 0 |
| `real5` 21:28, keys + serve-history + onboarding | 37–60 | 25 | mediana 275, p90 2069, maks. 2902 ms | 0 |
| `offset1` 21:37, 2,5 s po otwarciu okna | 38,1–66,3 | 7 | 87–1454 ms (mediana 126) | 0 |
| `offset1`, 20 s po otwarciu okna | 38,7–69,2 | 7 | 79–785 ms (mediana 155) | 0 |
| `td1`, `td2`, `td4` bez zatrzymania | 19–46 | 12 | teardown 29–439 ms (`td2`, `td4`) | 0 |

- W 7 zamknięciach `real5` dłuższych niż 0,7 s procesy GPU, sieci i magazynu znikały w tym samym odczycie, 0,46–2,13 s po `quit`. To pasuje do wyjścia usługi sieciowej, po którym `TerminateAll()` kończy resztę. Przeglądarka wychodziła 0,2–1,8 s później, co pasuje do zamykania puli wątków. Obie fazy rosną z obciążeniem.
- O 21:45 na Studio działały 43 główne procesy `ade-tauri`. Sześć z nich było osieroconych (PPID 1), żaden nie jest mój i żadnego nie ruszałem:
  - nav11: 25381, 28048, 29651, 59030;
  - `ade-t3-6517-updates-run`: 38379, od 4 h 39 min;
  - nav17: 93871.
- Moje przebiegy działały pojedynczo, za blokadą w `run-e2e.sh`, po sprawdzeniu, że porty 33700–33765 są wolne.

## Próbki stosów

Próbki symbolizowałem symbolami CEF przez `atos` (`tools/symbolicate.py`). Binarka ADE nie ma symboli.

- **Wolne, udane zamknięcie nav15**, PID 99397: QUIT→EXIT 2525 ms (`studio-nav15retry.log:8-9`). Sampler orkiestratora ruszył 1,8 s po `quit` z interwałem 5 ms i zdążył zebrać 15 próbek przed wyjściem procesu (`/tmp/ade-t3-6517.S7fUck/shutdown-nav15/nav15-sample-99397.txt`, po symbolizacji `runs/nav15-sample-99397.sym.txt`):
  - wątek główny 15/15: `CefShutdown → CefMainRunner::Shutdown → BrowserMainRunnerImpl::Shutdown → BrowserMainLoop::ShutdownThreadsAndCleanUp+900 → TaskTracker::CompleteShutdown → WaitableEvent::Wait`;
  - `ThreadPoolBackgroundWorker`: 13/15 bezczynnie, po 1/15 w `RunBlockShutdown` z `SubprocessMetricsProvider::MergeHistogramDeltasFromAllocator` oraz z `SaveToFileBodyHandler::FileWriter::StartWritingOnFileSequence → base::File::Initialize → open`;
  - nowy robotnik tła: 14/15 w `_pthread_set_properties_self → __bsdthread_ctl` (ustawia własne QoS przy starcie), 1/15 w `RunBlockShutdown` z `MergeHistogramDeltasFromAllocator`;
  - wątek `MacShutdownWatchdog` 15/15 czeka uzbrojony;
  - kolejka `NSPersistentUILocalStorageClient` pracuje osobno, a wątek główny na nią nie czeka.
- **Zwykłe zamknięcie**, `window1`, PID 12085, 80 próbek co 2 ms: 69 w `-[NSApplication run]` (zamykanie okien, przed teardownem) i 11 w `CefShutdown`:
  - `ProcessHostCleanUp → WaitForExitWithTimeout` 2 (plus 1 dalej w `ProcessHostCleanUp`);
  - `CompleteShutdown` 3;
  - `StartTearDown → ~ProfileManager → ~ProfileImpl` 2;
  - `RunAllPendingTasksOnThreadForTesting` 2.
- Ograniczenie narzędzia: `sample -mayDie` daje pusty graf, jeśli proces zakończy się w trakcie próbkowania. Tak było w 7 z 9 prób `window1`, w `real4` (PID 40501, zamknięcie 1,7 s) i w `real1` (PID 62255). Próbki zabicia po 10 s nie mam. lldb odpada, bo debugger wyłącza watchdoga (`BeingDebugged()`).

## Czego nie potwierdzono

- **Podbicie CEF 154→156 jako przyczyna**: wykluczone, bo kod watchdoga jest identyczny w obu wersjach.
- **Updater komponentów**:
  - Za: działa w każdym świeżym profilu. Katalog `component_crx_cache` istnieje już w chwili otwarcia okna; jest tak w 14/14 prób `offset1`, a przebieg `td3` padł na tym sprawdzeniu po 1,2 s. W sondzie `comp1`, z czasem liczonym od otwarcia okna, plik CRX `OptimizationGuideModelsManifest/1.20261018.2` (136 340 B) pojawił się po 2,04 s, a `component_crx_cache/metadata.json` po 9,19 s. `extensions_crx_cache/metadata.json` należy do updatera rozszerzeń i pojawił się po 12,0 s. Zapis CRX widać w 1 z 15 próbek nav15.
  - Przeciw: przy obciążeniu 38–69 zamknięcia 2,5 s po otwarciu okna nie są wolniejsze niż po 20 s (`offset1`, mediany 126 i 155 ms).
  - Wniosek: wpływu na zabicia nie wykazałem.
- **Wspólny katalog `com.rokartur.agent.savedState`**: wszystkie instancje zapisują ten sam katalog w `/var/folders/…/T`, mimo osobnych `TMPDIR`. Wątek główny na niego nie czekał, a dalej tego nie badałem.
- **Utrata danych profilu CEF przy zabiciu**: localStorage, którego ADE używa w modułach `src/` (wygląd, szkice, panele), przy `_exit` nie było badane.

## „Regresja” to wykrywanie

- W `HEAD` (`5361bbe1`) `quit()` zwracał kod wyjścia i niczego nie sprawdzał. `toBe(0)` stało w 4 z 76 wywołań `.quit()` (`migration.e2e.ts:27`, `window.e2e.ts:92,109,393`), a komunikatu watchdoga nikt nie czytał.
- W drzewie roboczym [`app-cdp.ts`](../../ade/web/e2e/app-cdp.ts) wykrywa komunikat, a [`quit()`](../../ade/web/e2e/app.ts) rzuca błąd przy nim i przy kodzie różnym od 0, w każdym z 405 wywołań.
- Pierwsze 7 zabić z tabeli wyżej przeszło jako ✓.

## Test trwały

[`ade/web/e2e/teardown.e2e.ts`](../../ade/web/e2e/teardown.e2e.ts) działa tylko na macOS i używa wspólnych fixture'ów `launch` i `newHome` z `app.ts`, bez ich zmian. Mierzy dwie połowy zamknięcia: własne ADE (od `quit` do zerwania CDP) i teardown CEF (od zerwania CDP do wyjścia).

1. „the app quits cleanly 2.5 s after a fresh profile's window opens” (×3): kod 0 i brak watchdoga przy zamknięciu w oknie czasu, w którym padały przebiegi. Pod skokami obciążenia może zawieść jak inne testy, i to jest objaw, a nie wada testu.
2. „a network service that exits 7 s into teardown is waited for, and the app exits with 0”: budżet obejmuje czekanie na usługę sieciową, a wyjście poniżej 10 s jest poprawne.
3. „a network service that never exits holds the app for 10 s at most”: kod 2 i komunikat watchdoga albo, gdy obciążona maszyna spóźni jego wątek (runner GitHuba), kod 0 po zabiciu usługi przez Chromium; teardown 9–13 s. Ten test opisuje obecne zachowanie CEF. Jeśli CEF wyłączy albo wydłuży watchdoga, test się zmieni i trzeba będzie wrócić do tej diagnozy.

Wyniki na nav16, z niezmienionym `app.ts`:

- `td1`: 5/5 w 35,5 s;
- `td2`: 5/5 z czasami jak w [Odtworzenie](#odtworzenie);
- `td4`: 10/10 w 80,8 s.

Lint i formatowanie:

- `oxlint e2e/teardown.e2e.ts`: 0 ostrzeżeń i 0 błędów;
- `oxfmt --check`: czysto po sformatowaniu przez `oxfmt`;
- `tsc --noEmit`: bez błędów w tym pliku.

Uruchomienie z `ade/web`: `ADE_APP=<…/ade-tauri> bun run e2e -- e2e/teardown.e2e.ts`.

## Minimalne zmiany

1. **Kod produkcyjny ADE**: zmiana nie jest konieczna i nie istnieje taka, która wyłączy watchdoga. ADE kończy swoją pracę przed teardownem. Jedyne wyłączniki to `--test-type`, przełącznik testowy z innymi skutkami, i debugger. Opcjonalnie można przyciąć pracę w tle przez `tauri_runtime_cef::Cef::component_updates(false)` w [main.rs:156](../../ade/tauri/src/main.rs). Ta zmiana usuwa pobrania CRX z zapisem `BEST_EFFORT` + `BLOCK_SHUTDOWN`. Kosztem jest nieaktualny CRLSet, lista logów CT i zasady typów plików w natywnej karcie przeglądarki (#622): dokumentacja `tauri-runtime-cef`, `runtime.rs:1055-1068`, zaleca ją tylko bez dostępu do `update.googleapis.com`. Korzyści dla zabić nie wykazałem. Weryfikacja wymaga paczki z tą jedną zmianą i porównania A/B naprzemiennie z nav16. Po przyjęciu tej zmiany test może dodatkowo sprawdzać, że w ciągu 12 s nie pojawia się `tmp/cef-profile/component_crx_cache`; na nav16 ten warunek padł po 1,2 s (`td3`).
2. **Testy**: zostawić ścisły `quit()`, bo zabicie przez watchdoga to rzeczywiście nieczyste zamknięcie, i dodać `teardown.e2e.ts`. Nie dodawać `--test-type` i nie łagodzić sprawdzeń.
3. **Środowisko**: zabicia występują tylko przy skokach obciążenia Studio, np. z 8,9 do 74,8 w 40 s. Pomoże nieuruchamianie przebiegów CEF równolegle z budowaniem oraz posprzątanie osieroconych instancji z listy wyżej przez ich właścicieli.
4. **Upstream (CEF)**: zgłosić, że w stylu Chrome CEF 156 na macOS uzbraja `TearDownWatchdog` z budżetem 10 s, który zawiera 10-sekundowe czekanie Chromium na usługę sieciową, więc aplikacja osadzająca ginie z kodem 2, gdy usługa wychodzi po około 9,9 s. Repro: `SIGSTOP` usługi sieciowej przed zamknięciem (test 3). Analogia: dla ChromeOS ten sam plik skraca czekanie do 1 s. Propozycja: CEF wyłącza watchdoga (`WatchdogsEnabled()`) albo udostępnia ustawienie.

## Ścieżki na Studio

Wszystkie ścieżki względem `/tmp/ade-t3-6517-cef-quit-S7fUck`:

- `run-e2e.sh`: jeden przebieg naraz, kontrola portów, prywatne `HOME`/`CFFIXED_USER_HOME`/`TMPDIR`.
- `runs/*.log`, `runs/*.jsonl`, `runs/td2.json`, `runs/td4.json`: przebiegi z tabel.
- `runs/real4-quits/`, `runs/real5-quits/`: czasy znikania procesów potomnych.
- `runs/nav15-sample-99397.sym.txt`, `runs/window1-2500-r0.sym.txt`: próbki po symbolizacji.
- `chromium/`, `cef-src/`: źródła; `symbols/`: dSYM CEF.
- `tools/symbolicate.py`.
- `tools/probes/`: sondy, poza drzewem e2e, łącznie z instrumentacją `app.ts.instrumented`.
