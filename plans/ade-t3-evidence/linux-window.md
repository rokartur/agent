# Linux: klawiatura pod menedżerem okien i bezczynność (rozwiązanie L-01 i L-02)

Wzorzec obejmuje `plans/ade-t3-evidence/linux.md` (sekcje L-01 i L-02), ADR 0008 i `plans/ade-t3-code-prompt.md`. Ten dokument opisuje przyczyny obu błędów, mały produkcyjny moduł `ade/tauri/src/linux_window/`, który je naprawia w samej aplikacji (bez zmian w `tauri-runtime-cef`, bez wyłączania zabezpieczeń Chromium, bez wymuszania WebGL, bez globalnego przechwytywania klawiszy), oraz dowody z kontenera Linux arm64 na Mac Studio.

Próby wykonano 20 grudnia 2026 r., w tym samym izolowanym środowisku co `linux.md`: nieuprzywilejowany kontener Docker (uid 1000, `--cap-drop ALL`, `no-new-privileges`, seccomp Dockera plus trzy wywołania systemowe sandboxa Chromium, sieć wyłączona w testach), Xvfb 1280×800×24, kontekst Dockera `kiri` (silnik 27.5.1, 4 procesory współdzielone z innymi sesjami: obciążenie maszyny wahało się od 6 do ponad 100, patrz „Ograniczenia”). Migawka źródeł jest ta sama co w `linux.md`: `5361bbe1eeb0cf8ae40b970baa53fee3ff6428af` z lokalnymi zmianami (591 plików, odcisk drzewa `18348addd9672c91260214c01688963280ed38f5ce30d1ed83b8951490beaece`, archiwum źródeł sha256 `9c6d765e1e28f0f291f6ea3e16f62bcccb59a889bc4df71168ee2985d9ddece9`, dystrybucja web `1dd07c9bbd8935b9e31a9a07f687e157f4f87e880129727017b77a91d8550322`). Własne przebiegi mają identyfikatory `lw1` (paczka bez modułu), `lw2` i `lw3` (paczki z wcześniejszymi wersjami modułu, użyte do badań, zob. „Zegar fokusu”) i **`lw4` (paczka z wersją końcową: wszystkie wyniki w tabelach pochodzą z niej, o ile nie napisano inaczej)**. Przebiegi `arm64` i `arm64-patched` z `linux.md` nie były ruszane. W repozytorium powstały wyłącznie nowe pliki (lista na końcu); nic nie zatwierdzono ani nie opublikowano, a pliki centralne (`ade/tauri/Cargo.toml`, `ade/Cargo.lock`, `ade/tauri/src/main.rs`) zostały bez zmian: potrzebne w nich linie są w sekcji „Kontrakt”.

## Wynik dotychczasowych prób

W próbce ARM64 w Xvfb procesy zużyły 0,58 s CPU przez minutę bezczynności z modułem i 60,06 s z wyłączonym modułem. Budżet to 2,4 s. Osobna próba klawiatury lw4 przeszła w pięciu z siedmiu konfiguracji. We Fluxbox i IceWM nie udał się powrót klawiatury między dwoma oknami w scenariuszu S13. To wyniki wcześniejszych paczek. Nie rozstrzygają o gotowości bieżącej wersji.

## Integracja w aplikacji

W paczce nav22b na Linux ARM64 brakowało wywołań modułu. Po 20 s stabilizacji procesy zużyły 60,09 s CPU na minutę. S8 z wpisaniem tekstu w palecie przeszedł na Fluxbox i IceWM w sesji z projektem. W S13 Fluxbox nie przekazał klawisza do drugiego okna, a główne odebrało klawisz po powrocie. IceWM przeszedł obie części S13. Osobna próba na pustym profilu nie otworzyła palety. Pięć prób dostępu klientów przeszło. SHA-256 archiwum wynosi `5f41f14d46ce86283d7fdb00110fdbe979ce501c524c72aed313c655e6db3721`.

W źródłach nav23 kompilacja dla Linuksa dołącza `linux_window` w `ade/tauri/src/main.rs`. Builder rejestruje `on_window_event` dla kolejnych okien, a `setup` uruchamia `start` dla istniejących okien i pętli GLib. Zależności `glib-sys`, `libc`, `raw-window-handle` i `x11rb` z obsługą XInput są w sekcji dla Linuksa w `ade/tauri/Cargo.toml` i we wpisie `ade-tauri` w pliku blokady. Historyczna łatka dla lw4 nie jest potrzebna.

Domyślnie działają oba mechanizmy. W izolowanej próbie `ADE_LINUX_WINDOW=focus` albo `idle` włącza wyłącznie wskazany mechanizm, a `off` wyłącza oba. `ADE_LINUX_WINDOW_TRACE=1` zapisuje decyzje przy zmianach fokusu. Próby X11 wymagają `DISPLAY`.

## Przyczyny

### L-01. Klawisze giną, bo fokus X ma okno GTK, a nie okno Chromium

Okno aplikacji to drzewo okien X (źródło: `tauri-runtime-cef` 3.0.0-alpha.8, `src/platform/linux/window.rs`; potwierdzone `xwininfo -tree` w każdym przebiegu):

```text
T  toplevel GTK, to je zarządza menedżer okien (WM_HINTS input=True, WM_PROTOCOLS zawiera WM_TAKE_FOCUS)
├─ F  okno fokusu GTK, 1×1 na −1,−1
└─ H  CefX11Host, kontener o rozmiarze T
   └─ B  okno Chromium, po jednym na webview
```

Chromium czyta klawisze z B. Menedżer okien nie wie o B: aktywując okno, ustawia fokus na T (`SetInputFocus`) i/lub wysyła mu `WM_TAKE_FOCUS`. Zapisy zdarzeń fokusu XInput 2 z paczki bez modułu (`spy-*.log` w wynikach, `test-linux-window-spy.c`):

* **openbox** (tak samo fluxbox, icewm, xfwm4, metacity, zob. tabelę): fokus wchodzi na T (`FocusIn T Inferior`, 1,258 s od startu zapisu), po 4 ms GTK odpowiada na `WM_TAKE_FOCUS` przez `XSetInputFocus(F)` (`FocusIn F Ancestor`, 1,262 s). F jest rodzeństwem H, nie jego przodkiem: klawisz idzie do GTK i ginie. Z modułem strażnik przenosi fokus z F na B w ciągu kilku milisekund po tym zdarzeniu.
* **i3** 4.23: ustawia fokus na T bezpośrednio i nigdy nie pyta GTK (`xtrace` dołączony do i3 pokazuje wyłącznie `SetInputFocus`, bez `WM_TAKE_FOCUS`). Fokus zostaje na T: klawisz trafia do okna pod wskaźnikiem w obrębie T, więc do B, gdy wskaźnik jest nad stroną, i do T (ginie), gdy jest poza nią (S9). To jest ten sam błąd, tylko mniej widoczny.
* **bez menedżera okien** fokus to `PointerRoot` i klawisz idzie za wskaźnikiem prosto do B, więc CI z `xvfb-run` błędu nie widzi.

`WindowEvent::Focused(true)` w Tauri nie wystarcza (zob. `linux.md`, L-01): po kolejnej aktywacji X przenosi fokus na T bez przejścia `Focused(false)` → `Focused(true)`, więc aplikacja nie dostaje żadnego zdarzenia, które mogłaby obsłużyć. Dlatego moduł słucha zdarzeń fokusu X, nie zdarzeń okna Tauri.

### L-02. Bezczynny wątek główny kręci się, bo źródło GLib Chromium ma czas oczekiwania 0

`tauri-runtime-cef` uruchamia CEF z `external_message_pump`, więc wątek UI CEF działa na `MessagePumpExternal`, czyli (na Linuxie) na `base::MessagePumpGlib`. Jego `Run` nigdy się nie wykonuje (CEF napędza źródło GLib samego runtime przez `OnScheduleMessagePumpWork`), ale konstruktor klasy bazowej podpiął do domyślnego kontekstu GLib źródło pracy (priorytet `G_PRIORITY_DEFAULT_IDLE`, nasłuchuje na rurze budzącej), a `MessagePumpGlib::HandlePrepare` zwraca czas oczekiwania 0, dopóki `state_` jest puste, czyli poza `Run`. Każde blokujące `g_main_context_iteration` pętli zdarzeń aplikacji wraca natychmiast i pętla kręci się na 100 % rdzenia (tauri-apps/tauri#16189, cef#3002; poprawka Chromium crrev.com/c/8829952 nie wchodzi do CEF 156.6.1). Przebiegi `arm64` i `arm64-patched` z `linux.md` mierzyły to samo: 59,95 s CPU na 60 s bezczynności.

## Rozwiązanie

### Strażnik fokusu (L-01): `focus.rs` i `policy.rs`

Jeden wątek i jedno połączenie X na każdy toplevel aplikacji (okno główne i okna otwarte później). Reguły są w czystej logice `policy.rs`, testowanej bez X (14 testów); `focus.rs` to cienka warstwa na `x11rb`.

1. **Zasięg.** Strażnik wybiera wyłącznie zdarzenia XInput 2 `FocusIn` na T i jego potomkach oraz zdarzenia struktury T i H (pojawienie się i znikanie okien Chromium). Nie wybiera zdarzeń klawiszy, niczego nie przechwytuje (żadnych grabów), nie czyta ani nie zmienia niczego poza własnym drzewem okien. Zmienia tylko fokus (punkt 3) i dopisuje zero elementów do własności `_ADE_LINUX_WINDOW_CLOCK` okna T (punkt 6).
2. **Kiedy działa.** Tylko gdy okno z jego drzewa właśnie dostało fokus (`FocusIn`, detal Ancestor, Inferior lub Nonlinear, tryb inny niż grab): (a) F, czyli GTK odpowiedział na `WM_TAKE_FOCUS`: fokus idzie na B; (b) T: odczekanie 20 ms, bo GTK przenosi fokus na F zwykle po 4 do 17 ms; jeśli po 20 ms T nadal go ma, menedżer okien nie pyta GTK (i3), więc fokus idzie na B, a kolejne takie aktywacje są obsługiwane od razu, bez czekania; (c) B: zapamiętanie, które okno Chromium ma klawiaturę, bo przy kilku webview to ono dostaje fokus z powrotem.
3. **Nie kradnie.** Prośba `XISetFocus` niesie czas serwera zdarzenia, na które odpowiada. Serwer X ignoruje prośbę o fokus z czasem wcześniejszym niż ostatnia zmiana fokusu, więc jeśli po tym zdarzeniu fokus przejął ktoś inny (inna aplikacja, osoba, dialog), prośba jest ignorowana. Po odczekaniu z punktu 2b strażnik dodatkowo pyta (`XIGetFocus`), czy fokus ma jeszcze okno z jego drzewa, i inaczej nic nie robi.
4. **Grab to grab.** Zdarzenia fokusu wywołane grabem (menu GTK, przeciąganie) są pomijane, bo ten, kto ma grab, ma klawisze. Po puszczeniu grabu fokus wraca na B tylko wtedy, gdy zostawił go GTK.
5. **Bezpiecznik.** Więcej niż 6 przekazań w 1 s oznacza, że coś zabiera fokus z powrotem za każdym razem. Strażnik robi 3 s przerwy, a po trzech takich seriach kończy pracę dla tego okna i pisze o tym na stderr.
6. **Zegar fokusu.** Po każdym przekazaniu fokusu strażnik dopisuje zero elementów do własności `_ADE_LINUX_WINDOW_CLOCK` okna T. Powód i dowód: następna sekcja.
7. **Start i okna dodane później.** Po starcie, gdy T lub F ma fokus (menedżer zdążył aktywować okno przed modułem), fokus idzie na B; gdy ma go ktoś inny, nic. Okno otwarte później (pop-out) dostaje własnego strażnika przy pierwszym zdarzeniu okna (`on_window_event`); strażnik kończy się wraz z oknem.

Przełączniki: `ADE_LINUX_WINDOW=off` (lub `focus`, `idle`), `ADE_LINUX_WINDOW_TRACE=1` (wydruk każdego rozważanego zdarzenia z decyzją, na stderr).

### Zegar fokusu: dlaczego strażnik dopisuje coś do własności okna

Serwer X pamięta czas ostatniej zmiany fokusu i ignoruje każde `SetInputFocus` z czasem wcześniejszym. Menedżery okien podają w prośbie czas ostatniego zdarzenia, które widziały; i3 bierze go ze zdarzeń z czasem (wskaźnik, przyciski, klawisze i `PropertyNotify`) i wpisuje do każdego swojego `SetInputFocus`. Prośba strażnika z czasem zdarzenia `FocusIn` jest zwykle późniejsza niż to, co menedżer widział (i3 ustawia fokus czasem sprzed kilku sekund, a `FocusIn` ma czas serwera z chwili przetworzenia). Od tej chwili serwer ignoruje następną prośbę menedżera, na przykład o fokus dla nowego dialogu aplikacji: dialog ma `_NET_ACTIVE_WINDOW`, ale nie ma fokusu X, więc klawisze idą na stronę zamiast do niego.

Tak wyglądała wersja `lw3` (zapis `xtrace` dołączonego do i3, `ADE_LW_WM_TRACE`, czasy serwera w milisekundach):

```text
Event PropertyNotify window=0x800008 (T) atom=_NET_WM_NAME time=0x0138363e (20 461 118)   <- ostatnie zdarzenie z czasem, które i3 widział
Request SetInputFocus focus=0x00800008 (T)      time=0x0138363e                          <- i3 aktywuje T czasem sprzed 3,5 s
        serwer: FocusIn T o 20 464 603; strażnik daje fokus oknu B z tym czasem (zmiana fokusu: 20 464 603)
Request SetInputFocus focus=0x02000001 (dialog) time=0x0138363e                          <- i3 fokusuje nowy dialog starszym czasem: serwer ignoruje
```

Skutek: `S7a` (dialog aplikacji ma klawiaturę) przeszedł w `lw3` na i3 1 raz na 5 (patrz „i3: zegar fokusu”). Dlatego `lw4` po każdym przekazaniu fokusu dopisuje zero elementów do własnej, pustej własności okna T. Taki dopisek to `PropertyNotify` z czasem serwera na oknie, na którym menedżer okien wybrał zdarzenia własności (każdy to robi, bo musi widzieć zmiany `WM_NAME` i `WM_HINTS`), więc czas, który menedżer widzi jako następny, nie jest wcześniejszy niż czas prośby strażnika. Zapis `lw4`:

```text
Event PropertyNotify window=0x800008 (T) atom=0x1bb (_ADE_LINUX_WINDOW_CLOCK) time=0x0145abda (21 343 194)
Request SetInputFocus focus=0x02000001 (dialog) time=0x0145abda                          <- ten sam czas: serwer przyjmuje
```

Inne drogi: `CurrentTime` w prośbie strażnika odpada (jest zawsze późniejszy niż to, co menedżer widział, więc psuje każdą jego następną prośbę; doświadczenie w tabeli „Zegar fokusu”). Prośba z czasem, którego użył menedżer, byłaby najlepsza, ale strażnik go nie zna i nie ma jak odczytać (prośba z czasem za wczesnym serwer ignoruje). Zmiany `WM_HINTS` okna T nie próbowano: GTK pisze je sam, a menedżery reagują na ich zmianę.

### Bezczynność (L-02): `idle.rs`

Po starcie CEF, w `setup`, moduł niszczy jedno źródło GLib: to, które `MessagePumpGlib` zostawił na domyślnym kontekście i które nie ma już nic do roboty (praca CEF przychodzi przez `OnScheduleMessagePumpWork`). Rozpoznaje je po tym, czym jest, nie po położeniu: jego funkcja `prepare` leży w `libcef.so` (sprawdzane przez `dladdr`), priorytet to `G_PRIORITY_DEFAULT_IDLE`, a nasłuchuje dokładnie jednego deskryptora, który jest rurą. Źródło X11 Chromium nasłuchuje gniazda X, a źródło obserwatora niczego, więc żadne z nich nie pasuje. Destruktor `MessagePumpGlib` niszczy to źródło jeszcze raz, co GLib traktuje jako brak operacji. CEF z poprawką Chromium nie ma takiego źródła: moduł pisze wtedy, że nic nie znalazł, i nie robi nic.

## Dane pomiarowe na Studio

Katalog roboczy to `/tmp/ade-t3-6517-linux-S7fUck/lw`. Polecenia w katalogu repozytorium na Studio odczytują wyniki poprzednich prób bez uruchamiania aplikacji.

```sh
runs=/tmp/ade-t3-6517-linux-S7fUck/lw/out
python3 ade/scripts/test-linux-window-table.py "$runs/idle1" idle
python3 ade/scripts/test-linux-window-table.py "$runs/lw4-kbd-partial" keyboard fix
```

W pliku `check9.log` zapisano wynik 21/21 testów modułu. W `lw4-kbd-partial/summary.txt` tryb fix ukończył próby bez menedżera okien oraz z Openbox, Xfwm4, Metacity i i3. We Fluxbox i IceWM pojedyncze okno przyjmuje klawisze, ale po otwarciu drugiego okna użytkownik może stracić możliwość wpisywania tekstu w wybranym oknie. Aby odtworzyć S13, uruchom `ade/scripts/test-linux-window.sh keyboard fluxbox S13` i analogicznie dla icewm z katalogami opisanymi na początku skryptu. Powtórz na bieżącej paczce. Sprawdź osobno cel zdarzenia po otwarciu drugiego okna i po reaktywacji pierwszego. Zapis `off-none` jest próbą kontrolną. Dalsza część serii off została przerwana.

## Ponowne próby po podłączeniu obsługi X11

Na Studio w środowisku Kiri ARM64 próba nav23 zużyła 0,76 s CPU na minutę bezczynności. W S13 pozostał problem z drugim oknem we Fluxbox. Po dodaniu obsługi VisibilityNotify w nav24 wynik wyniósł 0,62 s, ale przełączenie okien zawiodło w IceWM i Openbox. W nav25 podczas pierwszego wyświetlania okna program sprawdza jeszcze przez krótki czas, czy menedżer okien zdążył je uaktywnić. Próby następują po 20, 40, 80, 160, 320 i 640 ms. Moduł przeszedł formatowanie, Clippy oraz 22/22 testy w `nav25-lwcheck.log`, w tym test opóźnionego pokazania okna. Pomiar bezczynności wyniósł 0,65 s. W `/tmp/ade-t3-6517.S7fUck/nav25-lw/summary.txt` wszystkie próby S1, S3, S8 i S13 zakończyły się kodem 0 w IceWM, Openbox, Fluxbox, Xfwm4, Metacity, i3 oraz bez menedżera okien. Zakres dotyczy X11 w maszynie wirtualnej. Do osobnego sprawdzenia pozostają rzeczywista sesja Wayland i dłuższa praca na sprzęcie użytkownika.

## nav27

21 grudnia 2026 na Studio, Linux ARM64 w Kiri. Przed zmianą w `nav27diag/fix-fluxbox/keyboard-fluxbox.json` okno Files miało fokus i kontener 720 × 560 bez potomka Chromium. Klawisz nie dotarł do strony. Samo czekanie na przejęcie fokusu nie wystarczało. W nav27 po utworzeniu okna aplikacja sprawdza przez osobne połączenie z X11, czy serwer widzi już kontener, a dopiero później tworzy widok. W razie błędu zamyka niekompletne okno, a karta wraca do głównego okna.

W `nav27lw/fix-fluxbox/keyboard-fluxbox.json` kontener ma potomka 720 × 560. Obie strony otrzymały klawisze. W `nav27lw/summary.txt` IceWM, Fluxbox, Openbox, Xfwm4, Metacity, i3 i sesja bez menedżera przeszły S1, S3, S8 i S13. Dodatkowe S13 w `nav27repeat/summary.txt` przeszły dla IceWM, Fluxbox i Openbox, a w `nav27confirm/summary.txt` dla Fluxbox i IceWM. Próby nie wykluczają sporadycznego błędu w innych warunkach.

Logi w `/tmp/ade-t3-6517.S7fUck` na Studio. Format, Clippy i 23 testy w Xvfb przeszły w `nav27-lwcheck3.log`. Paczka i identyfikator wejścia są w [dowodzie WIN-61](window-nav27.md). W `nav27-test.log` przeszły pierwszy obraz, CEF, viewport i cztery testy okien. W `nav27-term.log` przeszło osiem powtórzeń tych prób i bezczynność 0,8 s CPU na minutę. Ten przebieg użył oryginalnych testów paczki, gdyż skrypt usuwa nakładkę bez ADE_LINUX_PATCH. Nowy test procesów i zatrzymanie zegara potwierdza osobny przebieg `nav27-clock.log`.
