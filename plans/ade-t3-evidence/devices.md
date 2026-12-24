# Urządzenia: podgląd i sterowanie (DEV-01 do DEV-06, T3-137 i T3-138)

## Zakres i decyzja

Panel Urządzenia pokazuje symulatory iOS, emulatory Androida i podłączone telefony z Androidem: z tego komputera i z maszyn przez SSH. Ekran działa na żywo, przyjmuje dotyk, przeciągnięcia i pisanie. Pasek ma Home, Back, Recents, obrót, zrzut ekranu i wyłączenie, a szuflada Tools ustawienia urządzenia. Agenci dostają narzędzia `device_*` przez serwer MCP. Wszystko działa w Ruście, w procesie aplikacji. Polecenia urządzeń uruchamia `xcrun`, `adb`, `emulator`, a dla wejścia iOS `axe` albo `idb`, zawsze jako program z argumentami, nigdy jako wiersz powłoki.

Wzorzec: T3 Code (Nightly) 0.1.18-nightly.20261220.6517, commit `3f4e5a218213c8885d9fe10f2c4478829385e5fc`, źródła w `/tmp/ade-t3-6517.S7fUck/t3` (`apps/web/src/components/device/*`, `apps/web/src/components/settings/DeviceSourcesSettings.tsx`, `DeviceHostEditor.tsx`, `apps/server/src/device/*`, `apps/server/src/mcp/toolkits/device/*`, `docs/user/devices.md`). UI: `@rokartur/ui` 6.0.1, `@tanstack/react-query` 5.108.7, `@tanstack/react-hotkeys` 1.0.1. Ikony przez `Icon` z `ade/web/src/icon.tsx`, czyli Iconly z modułu `ade/assets/iconly`, a bez niego Lucide. Nie dodałem żadnego pliku SVG.

Zasady bezpieczeństwa, niezależnie od danych wejściowych:

- **Domyślnie wyłączone.** Dopóki „Use devices” jest wyłączone, nie uruchamia się żadne narzędzie urządzeń i nic nie jest listowane. Start aplikacji niczego nie skanuje. Polecenia zwracają wtedy „Devices are off. Turn on Use devices in Settings → Devices first.”.
- **Dostęp agentów osobno.** „Agents can use devices” jest osobnym przełącznikiem, domyślnie wyłączonym. Włączenie urządzeń go nie włącza. Wyłączenie urządzeń wyłącza też dostęp agentów, jak w T3 Code, więc ponowne włączenie urządzeń nigdy go nie przywraca.
- **Agent tylko w swoim wątku.** Sesja agenta dostaje serwer `ade-devices` tylko wtedy, gdy przy jej starcie oba przełączniki są włączone. Każdy wątek ma własny losowy token (128 bitów z `ring`). Gniazdo `~/.agents/app/devices.sock` ma tryb 0600 i przyjmuje jedno żądanie JSON na połączenie, do 64 KiB, z limitem 10 s. Token wskazuje wątek, więc agent widzi i steruje tylko urządzeniami otwartymi w swoim wątku. Wyłączenie dostępu odrzuca już następne wywołanie sesji, która narzędzia dostała.
- **Walidacja w Ruście** przed uruchomieniem czegokolwiek: UDID (36 znaków szesnastkowych i myślników), numer seryjny adb, nazwa AVD, identyfikator wątku, cel SSH (bez `-` na początku, bez spacji i znaków powłoki), plik klucza (`~/` albo ścieżka bezwzględna), port 1–65535, identyfikator i nazwa hosta, tekst do wpisania (ASCII dla Androida, do 2000 znaków), współrzędne w zakresie 0–1, identyfikator aplikacji i adres URL w Tools.
- **SSH bez pytań.** `ssh -o BatchMode=yes -o ConnectTimeout=10 -o RemoteCommand=none -o RequestTTY=no … -- <cel> sh -s`, z kluczami i agentem użytkownika. Polecenie idzie przez standardowe wejście `sh -s` z każdym słowem w apostrofach, więc powłoka logowania hosta (bash, zsh, fish) nie interpretuje niczego poza `sh -s`. Połączenie trzymane przez `ControlMaster` w katalogu 0700 `~/.agents/app/ssh`; na Windows, gdzie `ssh` tego nie umie, każde polecenie łączy się osobno. Zawsze z `ClearAllForwardings=yes`. Na hoście nic się nie instaluje.
- **Zapis tylko po teście.** Host SSH zapisuje się wyłącznie z biletu testu, który przeszedł. Bilet działa raz i przez 10 minut. Nieudany test nie zapisuje niczego.
- **Ustawienia** są w `~/.agents/app/devices.json`. Zapis jest atomowy, przez plik tymczasowy 0600 i `rename`. Nieznane klucze i nieczytelne wpisy hostów zostają nietknięte, a uszkodzony plik jest błędem, którego odczyt nigdy nie nadpisuje.
- **Telefon nigdy nie jest wyłączany.** „Power off” zatrzymuje emulator (`adb emu kill`) albo symulator (`simctl shutdown`). Zamknięcie karty zatrzymuje tylko strumień.
- Żaden sekret nie przechodzi przez ADE. Token agenta trafia wyłącznie do środowiska procesu MCP danej sesji.

Różnice wobec T3 Code, celowe:

- **Strumień to klatki, nie wideo.** T3 Code przesyła wideo H.264 przez swój device hub (`serve-sim`, `ffmpeg` z `libx264` dla emulatorów, pomocnicze pakiety npm instalowane też na hostach SSH). ADE czyta ekran poleceniami `simctl io … screenshot` i `adb exec-out screencap -p` i wysyła obrazy przez kanał IPC: 16 bajtów nagłówka `ADF1`, numer, szerokość, wysokość, potem PNG albo JPEG. Tempo jest najwyższe tuż po wejściu, potem 4 klatki na sekundę, a przy niezmiennym ekranie 1. Obraz taki sam jak poprzedni nie jest wysyłany. Nie potrzeba `ffmpeg`, Node.js ani instalacji na hoście SSH. Brzeg z DEV-02, czyli zwykłe HTTP, które degraduje iOS do obrazów i wyłącza wideo Androida, nie dotyczy ADE: obraz zawsze idzie przez IPC okna.
- **Wejście iOS** idzie przez AXe (`axe`) albo `idb`, jeśli są zainstalowane. Bez nich symulator jest tylko do podglądu, a panel i `device_open` mówią, co zainstalować. T3 Code buduje do tego własny runner XCTest (`agent-device`).
- **Agenci** mają T3 Code-owe `device_list`, `device_open`, `device_screenshot` i `device_close` z tymi samymi nazwami pól (`hostId`, `deviceId`, `platform`), a zamiast CLI `agent-device` dodatkowe narzędzie `device_input` (tap, press, swipe, text, key, button, w pikselach ostatniego zrzutu). Serwer MCP to ten sam plik wykonywalny ADE z `--device-mcp`, połączony z oknem przez gniazdo.
- **Pominięte opcje iOS.** `simctl` nie ustawia VoiceOver, Reduce Motion ani filtrów kolorów. Powiadomienia nie mają uprawnienia do nadania przez `simctl privacy`. Tych pozycji szuflada Tools dla iOS nie pokazuje, a Rust odrzuca je jako niedostępne na platformie. Brzeg z DEV-03 to dopuszcza.

## Pliki

| Plik | Zawartość |
|---|---|
| [`ade/tauri/src/devices.rs`](../../ade/tauri/src/devices.rs) | Stan `Devices`, 16 poleceń Tauri, sesje wątków, strumienie, bilety hostów, tokeny agentów, `listen_agents`, `agent_mcp_server`, `forget_window`. Testy na fałszywych narzędziach. |
| [`devices/model.rs`](../../ade/tauri/src/devices/model.rs) | Typy widoku i poleceń (serde i specta). |
| [`devices/config.rs`](../../ade/tauri/src/devices/config.rs) | `devices.json`: odczyt, atomowy zapis 0600, walidacja hostów, nowe identyfikatory. |
| [`devices/exec.rs`](../../ade/tauri/src/devices/exec.rs) | Uruchamianie programów lokalnie i przez `ssh … sh -s`, limity czasu i wyjścia, wyszukiwanie Android SDK w kolejności T3 Code. |
| [`devices/discover.rs`](../../ade/tauri/src/devices/discover.rs) | Sprawdzenie hosta i lista urządzeń (`simctl list`, `adb devices -l`, `getprop`, `emulator -list-avds`), walidacja identyfikatorów. |
| [`devices/control.rs`](../../ade/tauri/src/devices/control.rs) | Uruchamianie, zatrzymywanie, odczyt ekranu, wejście (adb `input`, AXe, idb), co obsługuje platforma. |
| [`devices/actions.rs`](../../ade/tauri/src/devices/actions.rs) | Tools: wygląd, rozmiar tekstu, kontrast, sieć, orientacja, lokalizacja, uprawnienia, link, aplikacja na wierzchu, testowy push. Odczyt ustawień urządzenia. |
| [`devices/stream.rs`](../../ade/tauri/src/devices/stream.rs), [`devices/frame.rs`](../../ade/tauri/src/devices/frame.rs) | Wątek strumienia z tempem, zastojem i wznowieniem. Format klatki. |
| [`devices/ssh.rs`](../../ade/tauri/src/devices/ssh.rs) | „Test connection” i komunikaty błędów SSH mówiące, co zrobić. |
| [`devices/agent.rs`](../../ade/tauri/src/devices/agent.rs), [`devices/mcp.rs`](../../ade/tauri/src/devices/mcp.rs) | Narzędzia agentów w kształtach T3 Code, gniazdo aplikacji, serwer MCP stdio (`--device-mcp`). |
| [`ade/web/src/device-bindings.ts`](../../ade/web/src/device-bindings.ts) | Typy wygenerowane z Rusta (`UPDATE_BINDINGS=1 cargo test -p ade-tauri devices::bindings`), sformatowane przez oxfmt. Test sprawdza zgodność. |
| [`device-ipc.ts`](../../ade/web/src/device-ipc.ts) | Wywołania poleceń, `useDeviceState` (TanStack Query, odświeżane zdarzeniem `device-state`), `openDeviceStream`. |
| [`device-model.ts`](../../ade/web/src/device-model.ts), [`device-model.test.ts`](../../ade/web/src/device-model.test.ts) | Logika bez Reacta: dekodowanie klatek, gesty, klawisze, wklejany tekst, grupy urządzeń, słowa stanu, presety lokalizacji, walidacja pól. |
| [`device-panel.tsx`](../../ade/web/src/device-panel.tsx), [`device-panel.css`](../../ade/web/src/device-panel.css) | `DevicePanel`: konfiguracja przy pierwszym użyciu, lista, ekran na `canvas` z wejściami wysyłanymi po kolei i wklejaniem, pasek, skróty (TanStack Hotkeys). |
| [`device-tools.tsx`](../../ade/web/src/device-tools.tsx) | Szuflada Tools. |
| [`device-settings.tsx`](../../ade/web/src/device-settings.tsx) | `DeviceSettings`: strona Settings → Devices. |
| [`ade/web/e2e/devices.e2e.ts`](../../ade/web/e2e/devices.e2e.ts) | Testy end to end na fałszywych narzędziach. |

## Jak podłączyć

W trakcie pracy zmieniłem tylko własne pliki. Poniższe spięcie zastosowałem wyłącznie w kopii na Studio (`integrate-devices.py` i `integrate-devices-web.py` w `/tmp/ade-t3-6517-devices-S7fUck`).

`ade/tauri/src/main.rs`:

```rust
mod devices;
// przed startem CEF, obok `--fake-agent`
if std::env::args().any(|arg| arg == "--device-mcp") {
    return devices::mcp::run();
}
// w builderze
.manage(devices::Devices::default())
// w setup, z uchwytem aplikacji
if let Err(error) = devices::listen_agents(&handle) { /* zapis w logu: agenci nie dostaną narzędzi */ }
// przy WindowEvent::Destroyed
devices::forget_window(app, &label);
```

`ade/tauri/src/ipc.rs`, w `prepare()`, przy już trzymanym `store`:

```rust
let (command, mut launch) = launch_of(&store, &meta);
launch.mcp_servers.extend(crate::devices::agent_mcp_server(app, &store.root, id));
```

`agent_mcp_server` nie blokuje `Store`, więc można ją wywołać pod tą blokadą.

`commands.rs`, w makrze `all!`: `devices::device_state`, `device_configure`, `device_refresh`, `device_open`, `device_close`, `device_shutdown`, `device_stream_start`, `device_stream_stop`, `device_input`, `device_action`, `device_detail`, `device_screenshot`, `device_versions`, `device_host_test`, `device_host_save`, `device_host_remove`. W `capabilities/default.json` odpowiadające im `allow-device-…`. Test `permissions` przechodzi z tym spięciem.

Okno:

- Settings: strona „Devices” z `DeviceSettings` z `./device-settings`, za „Environments”.
- Prawy panel: zakładka `DEVICE_TAB` (`"device"`) z `<DevicePanel threadId active floating onFloat onClose />`. W T3 Code to pozycja „Device” w menu nowej karty prawego panelu, z opisem „Watch an iOS Simulator or Android Emulator.” i skrótem M.
- Urządzenie otwarte przez agenta: `useDeviceState()` i `threadSessions(view, thread)` z `by_agent: true`. T3 Code pokazuje je domyślnie jako pływające nad czatem.
- W kopii testowej na Studio panel otwiera przycisk „Device” w pasku tytułu, a panel pływa nad czatem (`createPortal`, `floating`). W `devices.e2e.ts` zna to tylko `openDevicePanel`. Po spięciu z prawym panelem wystarczy zmienić tę jedną funkcję.

## DEV-01

**Panel Urządzenia: lista, strumień, zamknięcie karty bez wyłączania urządzenia**

Wiersz: DEV-01

Data: 2026-12-20

Rewizja: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` ze zmianami roboczymi. Moje pliki są nieśledzone, wymienione w sekcji „Pliki”.

Test: `devices::tests::until_devices_are_on_no_device_tool_runs_and_nothing_is_listed`, `turning_devices_on_lists_every_platform_and_grants_agents_nothing`, `input_reaches_only_an_opened_device_and_closing_keeps_it_running`, `turning_devices_off_stops_streams_and_forgets_sessions`, `devices::stream::tests::*`, `devices::discover::tests::*`, `devices::control::tests::*`; vitest `device-model.test.ts` („pasted text keeps its lines and tabs…”); e2e: „no device tool runs until Use devices is on…”, „an open device streams its screen and takes a tap…”, „the Device panel shows a live screen…”, „Tools offers only what the open device takes… and an iOS Simulator takes taps through AXe”, „a device that is off starts when opened…”.

Kroki: Uruchomić ADE na tymczasowym HOME z fałszywymi `xcrun`, `adb`, `emulator` i `axe`. Sprawdzić, że przed włączeniem urządzeń nic się nie uruchamia. Włączyć „Use devices”. Otworzyć emulator, odebrać klatki kanałem, kliknąć ekran, zamknąć kartę. Otworzyć telefon i symulator iOS, kliknąć ekran symulatora i Home. Z listy panelu uruchomić wyłączony obraz AVD i wyłączony symulator, potem oba wyłączyć. Spróbować wyłączyć telefon.

Wynik: Zgodny z T3 Code w zakresie wiersza, z różnicą strumienia opisaną w „Zakres i decyzja” (klatki zamiast H.264, bez `ffmpeg`).

- Lista pokazuje symulatory iOS (z Xcode), emulatory, obrazy AVD i telefony z Androidem z tego komputera i z hostów SSH, w grupach jak w T3 Code.
- Wyłączone urządzenie startuje z listy, a wiersz pokazuje „Starting device…”. Obraz AVD otwiera się jako emulator, pod którym działa (`emulator-5556`, `opened_as: Tablet_35`). Symulator startuje przez `simctl bootstatus -b`. Po „Power off” oba wracają na listę jako wyłączone.
- Ekran na `canvas` pokazuje piksele urządzenia: e2e porównuje kolory obu połówek.
- Dotyk, przeciągnięcie, długie naciśnięcie i pisanie trafiają do urządzenia: Android przez `adb shell input` w pikselach ekranu, iOS przez AXe w punktach. 360×640 px na iPhone 17 Pro to `axe tap -x 30 -y 107`.
- Wklejanie (Cmd+V, Ctrl+V albo Shift+Insert nad ekranem) wpisuje tekst w urządzeniu, jak `onPaste` w `DeviceStreamView.tsx` T3 Code. Na Androidzie to `input text` z `%s` w miejscu spacji i Enter na końcu linii, na iOS `axe type --stdin`. Tekst dłuższy niż 2000 znaków idzie w kawałkach, po kolei.
- Wejścia idą po kolei, każde po zakończeniu poprzedniego. Wykrył to e2e: dotyk i zaraz po nim Home mogły dojść w odwrotnej kolejności, bo polecenia Tauri biegną równolegle, więc tak samo tekst i Enter. Panel ma teraz kolejkę wejść (`device-panel.tsx`, `send`), a e2e sprawdza kolejność na iOS.
- Brzeg: zamknięcie karty („All devices” albo `device_close` bez `shutdown`) zatrzymuje odczyt ekranu, a urządzenie działa dalej. Nie ma `emu kill` ani `simctl shutdown`, a e2e liczy odczyty `screencap` przed zamknięciem i po nim.
- Telefony przez Wi-Fi lista pokazuje, gdy adb je zna. Parowanie (`adb pair`, `adb connect`) robi się w terminalu, jak każe `docs/user/devices.md` T3 Code.

## DEV-02

**Pasek: Home, Back, Recents, obrót, wyłączenie, pływanie nad czatem**

Wiersz: DEV-02

Data: 2026-12-20

Rewizja: jak w DEV-01.

Test: `devices::control::tests::android_gestures_become_input_commands_in_screen_pixels`, `ios_input_goes_through_axe_in_points_and_typing_through_stdin`, `an_ios_simulator_without_an_input_tool_is_view_only`, `closing_never_powers_a_phone_off_and_power_off_stops_an_emulator`, `devices::actions::tests::a_rotation_follows_the_displays_natural_orientation`, `power_off_stops_an_emulator_and_never_a_phone`; e2e: „an open device streams…” (Home jako `input keyevent 3`), „the Device panel shows…” (przycisk Home, klik w ekran), „Tools offers only what the open device takes…” (Home na iOS jako `axe button home`, brak przycisków Androida na iOS, brak wyłączenia telefonu), „a device that is off starts when opened…” („Power off device” dla emulatora i symulatora).

Kroki: Otworzyć emulator, nacisnąć Home, kliknąć ekran w 1/4 szerokości i 1/2 wysokości, wyłączyć. Telefon otworzyć i zamknąć z wyłączeniem. Otworzyć symulator iOS, nacisnąć Home, sprawdzić pasek.

Wynik: Home, Back, Recents, obrót, zrzut, wyłączenie i „Float device over chat” (`onFloat`) są. Pasek pokazuje tylko to, co urządzenie przyjmuje: na iOS Home (i blokadę) przez AXe albo idb, bez Back, Recents i obrotu, a przy telefonie nie ma „Power off device”. Klawisze nad ekranem idą do urządzenia, a skróty z Cmd zostają w oknie, jak w T3 Code. Dodatek ADE, którego T3 Code nie ma: skróty aplikacji Simulator, Mod+S zapisuje zrzut, a Mod+Shift+H to Home. **Częściowo:** nie ma 3D view, Duo, sterowania zawiasem (`DeviceAndroidFoldControls`) i trackpada. Nie ma też Cmd+R ani skrótów z Ctrl wysyłanych do urządzenia. Przyczyny:

- 3D view i Duo w T3 Code to scena WebGL (`mountDeviceViewer.ts`) z modelami GLB urządzeń (`components/device/models/*.glb`, w tym `iphone-duo.glb`). Teksturą jest w niej wideo H.264 z device huba. ADE nie ma ani tych modeli, ani wideo.
- Trackpad (`phoneTrackpad.ts`) należy do tej samej sceny. Kółko obraca model, a szczypanie i Ctrl z kółkiem go przybliżają (`phoneWheelNavigation`). Płaski obraz w T3 Code kółka nie obsługuje, w ADE też nie. Przewijanie zamienione na przeciągnięcie byłoby zachowaniem spoza T3 Code, więc go nie dodałem.
- Stan zawiasu T3 Code czyta i zmienia przez device hub (`androidFoldReadAtom`). Następny krok: zawias emulatora przez konsolę `adb emu fold` i `adb emu unfold`, a obsługę rozpoznawać po `hw.sensor.hinge` w `config.ini` obrazu.
- T3 Code wysyła do urządzenia Cmd+R (przeładowanie aplikacji React Native) i skróty z Ctrl poza Ctrl+V, jako klawisze z modyfikatorami (`DeviceStreamView.tsx`, `sendKey`). ADE wysyła klawisze bez modyfikatorów (`adb shell input keyevent`, `axe key`), więc te skróty zostają w oknie.

## DEV-03

**Tools, aktywna aplikacja, „Check versions”**

Wiersz: DEV-03

Data: 2026-12-20

Rewizja: jak w DEV-01.

Test: `devices::actions::tests::ios_actions_run_simctl_with_typed_arguments`, `android_actions_quote_every_word_for_the_devices_shell`, `what_a_platform_lacks_is_hidden_and_refused`, `bad_input_runs_nothing`, `settings_and_the_app_in_front_are_read_back`; vitest `device-model.test.ts` (presety lokalizacji, walidacja identyfikatora aplikacji i adresu); e2e: „Tools offers only what the open device takes and shows what the device answers…”, „Check versions” na stronie Settings → Devices, `device_screenshot` zapisuje PNG w Downloads.

Kroki: Na fałszywych narzędziach wykonać każdą akcję Tools dla iOS i Androida i porównać polecenia. Sprawdzić, że akcja niedostępna na platformie nie uruchamia niczego. W panelu otworzyć Tools emulatora, telefonu i symulatora, porównać sekcje, przełączyć Dark i sieć.

Wynik: Wygląd, rozmiar tekstu, Increase Contrast, sieć (Android), orientacja (Android), lokalizacja z presetami T3 Code, uprawnienia (nadanie, odebranie, reset), otwarcie linku, aplikacja na wierzchu (ponowne uruchomienie, zakończenie), testowy push (iOS) i „Check versions” (Xcode, adb, Android Emulator, AXe, idb). Niedostępne na platformie są ukryte w Tools i odrzucane w Ruście: VoiceOver, Reduce Motion i filtry kolorów na iOS, uprawnienie do powiadomień na iOS.

W oknie, na brzegu wiersza:

- Tools emulatora ma 9 sekcji: Appearance, Text size, Accessibility (tylko Reduce Motion), Network, Orientation, Location, Permissions, Open link i App.
- Telefon ma 7 sekcji, bez sieci i lokalizacji: wyłączenie sieci odcięłoby adb przez Wi-Fi, a telefon nie ma konsoli emulatora.
- Symulator ma 8 sekcji: z Push notification i Increase Contrast, bez Network, Orientation i Reduce Motion.
- Dark i wyłączenie sieci uruchamiają na tym emulatorze `cmd uimode night yes`, `svc wifi disable` i `svc data disable`. Szuflada pokazuje potem odpowiedź urządzenia: Dark wciśnięte, przełącznik sieci wyłączony.
- Na telefonie samo otwarcie Tools niczego nie zmienia. Na symulatorze Dark to `simctl ui … appearance dark`.

## DEV-04

**Źródła urządzeń: Machine over SSH; Expo Simulators (EAS)**

Wiersz: DEV-04

Data: 2026-12-20

Rewizja: jak w DEV-01.

Test: `devices::ssh::tests::*` (5), `devices::config::tests::host_fields_are_checked_before_anything_runs_or_is_saved`, `devices::tests::a_host_is_saved_only_from_a_passed_test`, `a_new_host_gets_an_id_from_its_label`; e2e: „a machine over SSH is saved only after its connection test passed…”, „a connection test result says what to do…”.

Kroki: W Settings → Devices dodać źródło „Office” z celem `unreachable.test`, uruchomić „Test connection”, spróbować zapisać. Zmienić cel na `lab`, przetestować, zapisać, poczekać na listę hosta, usunąć źródło.

Wynik: Machine over SSH działa: test bez pytań o hasło, czytelne błędy (klucz hosta, logowanie, nazwa, połączenie, Windows, brak narzędzi), zapis tylko po udanym teście, lista urządzeń hosta obok lokalnych, usunięcie. **Zablokowane: Expo Simulators (EAS).** `EasDeviceHostEditor.tsx` łączy się z usługą Expo (konto i token EAS) i odbiera strumień przez device hub T3 Code. Polecenie zabrania łączenia z usługami zewnętrznymi, a ADE nie ma tego huba. Dlatego tej opcji nie ma w „Add source”.

## DEV-05

**Simlock pool (alpha)**

Wiersz: DEV-05

Data: 2026-12-20

Rewizja: jak w DEV-01.

Porównanie: `SimlockDeviceHostEditor.tsx`, `LabsSettingsPanel.tsx` (`simlock-hosts`) i `docs/user/devices.md#simlock-hosts-alpha` wobec `device-settings.tsx`.

Wynik: **Zablokowane.** Simlock wymaga zewnętrznej bramy HTTPS z tokenem agenta (`simlock --gateway token create --role agent`), dzierżawy urządzeń z puli i strumienia device huba T3 Code. Polecenie zabrania łączenia z zewnętrznymi usługami, a w środowisku nie ma bramy Simlock do testu. ADE nie pokazuje tej opcji ani przełącznika w Labs. Model ustawień (`HostConfig` z polem `kind`) pozwala dodać rodzaj `simlock` bez migracji pliku.

## DEV-06

**Dostęp agentów: `device_list`, `device_open`, `device_screenshot`, `device_close`**

Wiersz: DEV-06

Data: 2026-12-20

Rewizja: jak w DEV-01.

Test: `devices::tests::agents_get_tools_only_while_both_settings_are_on`, `devices::agent::tests::the_tools_keep_t3_codes_names_and_shapes`, `an_agent_sees_and_drives_only_its_own_threads_devices`, `unclear_requests_say_what_to_pass`, `the_socket_answers_one_request_a_connection`, `devices::mcp::tests::*` (4); e2e: „no device tool runs…” (przełączniki), „agents get the device tools only in sessions started while both switches are on…”, „the agents' MCP bridge answers without ADE…”.

Kroki: Dwa wątki z fałszywym agentem i `ADE_FAKE_DUMP`. Sesja wątku B startuje przy wyłączonych urządzeniach. Włączyć urządzenia, potem dostęp agentów, otworzyć wątek A. Z parametrów `session/new` wątku A uruchomić serwer MCP i wywołać narzędzia. Wyłączyć dostęp i wywołać ponownie. Spróbować z wymyślonym tokenem.

Wynik: Zgodny z T3 Code.

- „Agents can use devices” (`enableAgentDeviceAccess`) jest domyślnie wyłączone i nieaktywne, dopóki „Use devices” jest wyłączone.
- Brzeg wiersza: włączenie urządzeń, w Settings i w ekranie „Set up devices” panelu, nie włącza dostępu agentów. Wyłączenie urządzeń wyłącza go, a ponowne włączenie urządzeń go nie przywraca (e2e i `agents_get_tools_only_while_both_settings_are_on`).
- Sesja dostaje serwer MCP `ade-devices` tylko wtedy, gdy przy jej starcie oba przełączniki są włączone. Serwer to `--device-mcp` ze zmiennymi `ADE_DEVICE_SOCKET` i `ADE_DEVICE_TOKEN`. Sesja wątku B, zaczęta przy wyłączonych urządzeniach, go nie ma, a sesja wątku A ma.
- Narzędzia działają przez MCP po stdio, tak jak u agenta:
  - `device_list` listuje urządzenia i otwarte w wątku.
  - `device_open` otwiera Pixel 9, a panel widzi je w wątku A z `by_agent: true`.
  - `device_screenshot` daje PNG równy ekranowi.
  - `device_input` z dotykiem w pikselach zrzutu daje `input tap 180 480`.
  - Po `device_close` urządzenie działa dalej.
- Po wyłączeniu dostępu następne wywołanie tej samej sesji dostaje „Agent device access is turned off.”, a wymyślony token tak samo. Bez działającego ADE most odpowiada „ADE is not running”, a nieznana metoda dostaje -32601.
- Z kluczy `settings.ts` z wiersza: `deviceHosts` to źródła SSH z DEV-04, a `easDeviceHosts`, `simlockDeviceHosts` i `simlockDeviceHostsEnabled` są zablokowane (DEV-04, DEV-05).

## Dowody

Wszystkie przebiegi na Studio, w izolowanej kopii `/tmp/ade-t3-6517-devices-S7fUck/src` (klon APFS `/tmp/ade-t3-6517.S7fUck/src` z moimi plikami i spięciem), na tymczasowych HOME. Bez rzeczywistych urządzeń, symulatorów, emulatorów i hostów.

| Etap | Polecenie | Wynik |
|---|---|---|
| Rust, moduł | `cargo test -p ade-tauri --locked devices::` | **59/59 moich** (filtr łapie też 3 testy `media::devices`, które przechodzą) |
| Rust, uprawnienia | `cargo test -p ade-tauri --locked permissions` | 3/3, w tym `permissions::only_local_workspace_windows_can_call_the_registered_commands` ze spięciem |
| Rust, typy | `devices::bindings::device_bindings_match_the_rust_types` bez `UPDATE_BINDINGS` | zgodne z plikiem po oxfmt |
| Clippy | `cargo clippy -p ade-tauri --all-targets --locked -- -D warnings` | 0 uwag w moich plikach. Pierwsze uruchomienie zgłosiło `type_complexity`, `double_ended_iterator_last`, `redundant_closure` i `unnecessary_lazy_evaluations`, poprawione. Cały przebieg kończy się kodem 101 przez pliki spoza mojej grupy: `forge.rs`, `forge/watch.rs`, `automations/*`, `file_preview/editors.rs`, `project_settings/edit.rs`, `speech/pcm.rs` |
| Format | `rustfmt --edition 2024` na `devices.rs` (z podmodułami), `cargo fmt --check -p ade-tauri` | moje pliki czyste |
| Web | `bunx tsc --noEmit -p .` (z katalogiem `e2e`), `oxlint` i `oxfmt --check` na `src/device-*` i `e2e/devices.e2e.ts` | 0 błędów, 0 ostrzeżeń, sformatowane |
| Vitest | `bunx vitest run src/device-model.test.ts` | 14/14 |
| Paczka | `bun run tauri build --debug --bundles app -- --locked` w kopii ze spięciem | `Agent.app`, 429 MiB. `Contents/MacOS/ade-tauri` ma sha256 `ec05ed96fcc20c0836ed071bd84a5df835b22586fc410352d27f29246bb01c20` |
| End to end | `ADE_APP=…/Agent.app/Contents/MacOS/ade-tauri bunx playwright test e2e/devices.e2e.ts` | **9/9 w trzech kolejnych przebiegach** na tej paczce: 39,0 s, 35,1 s i 34,9 s. Plik testów ma sha256 `c22aebfe855a2ae060825663764c66b9f0099de9b873ca8b2090731dbefdb619`, logi `e2e-17.log`, `e2e-18.log` i `e2e-19.log` w katalogu kopii. Wcześniejsze paczki też przeszły trzy razy z rzędu: 7/7, potem 8/8 z testem Tools, potem 9/9 z testem startu urządzeń. e2e wykrył dwa błędy, oba poprawione. Wejścia mogły dojść w odwrotnej kolejności, co poprawiła kolejka w panelu. Test klikał ekran, zanim urządzenie podało, co przyjmuje, więc teraz czeka na przycisk Home |

## Ograniczenia i rzeczy otwarte

- **3D view, Duo, sterowanie zawiasem, trackpad, Cmd+R i skróty z Ctrl wysyłane do urządzenia** (DEV-02): brak, przyczyny w DEV-02.
- **EAS** (DEV-04) i **Simlock** (DEV-05): zablokowane, przyczyny w wierszach.
- **Telefony z Androidem przez Wi-Fi** (`adb pair`, `adb connect`): lista je pokazuje, gdy adb je zna. Parowania z okna nie ma, tak jak w T3 Code, gdzie robi się to w terminalu.
- **Pierwszy dotyk iOS** wymaga AXe albo idb na hoście. Bez nich symulator jest tylko do podglądu, z powodem w panelu i w `device_open`.
- `media::devices` (zrzut ekranu urządzenia do załącznika, nie moja grupa) listuje symulatory i urządzenia Androida osobnym kodem. Oba moduły można później połączyć.
