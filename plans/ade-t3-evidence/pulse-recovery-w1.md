# Mikrofon na Linuksie po utracie serwera dźwięku

Wiersze: WIN-29
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `4bb1b49a`, commity `961f3314`, `44272cd0` i `6f42c6a7`. ADE 0.1.138.

Test: `ade/web/e2e/microphone-linux.e2e.ts` i testy z PulseAudio w `ade/tauri/src/speech/whisper.rs`.

Wynik: 2/2 w spakowanej aplikacji oraz 1641/1641 testów `ade-tauri`, w tym 3 z prawdziwym PulseAudio. Sąsiednie pliki w tym samym kontenerze (`dictation`, `voice`, `serve-events`): razem 37 zaliczonych, 1 pominięty (Video wymaga osobnej zmiennej).

Środowisko: kontener Ubuntu 24.04.5 ARM64 bez uprawnień i bez sieci, PulseAudio 16.1, ffmpeg 6.1.1 z pakietów systemu. SHA-256:

- `ADE-linux-aarch64.tar.gz`: `9442a79a6c1a6f81f19f223b746820468be726e9ff1078f7a92ee822aa5f4a6d`
- `ADE/ade-tauri`: `6594319f34b8e1130a28f5128435b5b87d983e7007d9bb97372ec0df1358774e`

Serwer dźwięku, ffmpeg i aplikacja były prawdziwe. Mikrofony były wirtualne (`module-pipe-source`), a głosem był ton 400 Hz. Zatrzymany serwer uruchamiał ponownie test, tak jak robi to systemd.

## WIN-29

Wiersz: WIN-29
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- „WIN-29 a recording outlives a sound server that restarts before the first sound, once, on its microphone”
- „WIN-29 a sound server that turns the app away is asked once, and the error says what to do”
- `a_pulseaudio_that_comes_back_before_any_sound_goes_on_recording_the_same_source`
- `a_pulseaudio_that_stays_away_is_asked_once_more_and_not_after_a_cancel_or_a_sound`
- `a_pulseaudio_that_refuses_the_app_says_how_to_allow_the_microphone`

Kroki: W ustawieniach wybrany jest mikrofon `studio-mic`, który nie jest domyślny. Record audio → Start recording, SIGKILL dla serwera, po 100 ms nowy serwer. Każdy start ffmpeg jest zapisywany razem z urządzeniem.

Wynik:

- Serwer wrócił przed pierwszym dźwiękiem: nagrywanie trwało dalej, ffmpeg wystartował drugi raz na `studio-mic`, a do szkicu trafił jeden WAV z tonem.
- Serwer padł po pierwszym dźwięku: „Recording failed”, bez ponowienia.
- Serwer nie wrócił: jedno ponowienie, potem „No microphone” z wyjaśnieniem. Start recording był znów dostępny.
- Anulowanie w czasie oczekiwania na ponowienie: brak drugiego startu i brak błędu.
- Odmowa serwera (obcy plik cookie): jeden start, „Mic blocked” i zdanie „Allow Agent to use the microphone in your system sound settings, then try again.”.
- Ponowienie jest włączone tylko w programie dla Linuksa. Na macOS błąd kończy nagranie od razu.

Usterki znalezione i usunięte:

- Ponowienie nie działało z prawdziwym PulseAudio. Po zabiciu serwera ffmpeg kończy się kodem 0, zostawia WAV z samym nagłówkiem (78 bajtów) i pisze „Generic error in an external library”. Bez serwera pisze „No such process”. Program wymagał pliku długości zero i innych słów. Teraz ponawia każde nagranie bez dźwięku, które samo się skończyło, poza odmową.
- Prawdziwa odmowa brzmi w ffmpeg „Operation not permitted”. Program nie rozpoznawał jej jako odmowy i nie podawał instrukcji.
- Przycisk „Open settings” nic nie robił poza macOS, a w kompozytorze instrukcja była tylko w dymku. Teraz przycisku tam nie ma, a instrukcję widać.

Nie sprawdzono: fizycznego mikrofonu. Źródło PipeWire (1.4.2 w Debianie) od razu podaje ciszę, więc nagranie po awarii `pipewire-pulse` nie jest puste i nie jest ponawiane, zgodnie z wierszem.
