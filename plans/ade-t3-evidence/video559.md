# Odczyt wideo i napisów

Wiersze: TOOL-28
Data: 2026-12-22
Rewizja: Studio macOS ARM64, ADE ForgeLogin559 5c74011e6dab109dcb8ec22d9ff16b1345a19a7ebf9db6b69619ab3fb43b77ca i CLI 0.1.142 7b20cf4ad16f116e13c483892df3746f433b65b33a837871504eee5f5fc6f9d6.
Test: ADE_VIDEO_E2E=1 bun run e2e e2e/serve-events.e2e.ts -g TOOL-28, cargo test -j 2 --locked --bin agent oraz oddzielne testy materiału lokalnego z whisper.cpp. Dzienniki Studio /tmp/ade-622-47a0/chat559/videoD559/log, videocli559/window.log i device559/{speech2,video-extra}.log.
Wynik: 1/1 w oknie i 1021 testów CLI, 4 pominięte w zwykłym przebiegu. Na wcześniejszej wersji shelltools559 z osobnym modelem przeszły również obie zwykle pomijane próby rozpoznawania mowy. Syntetyczne nagranie w klipie z metadanymi, rozdziałami i trzema klatkami zwróciło słowa „brown fox”. Zbliżenie od 1 do 4 s użyło zapisanej transkrypcji. Osobny klip zawierał napisy angielskie.

Próba w oknie użyła prawdziwego yt-dlp i lokalnego adresu HTTP. Ujawniła pominięcie napisów filmu bez dźwięku. Po poprawce jedna dostępna ścieżka napisów dała tekst „Orchard harvest 485” i klatkę JPEG, a test jednostkowy sprawdził odmowę zgadywania przy wielu językach. Przy ścieżce audio nadal wymagany jest język zgodny z nagraniem. Sprawdzono kartę Video, błąd pustego zakresu, instrukcje instalacji bez ffprobe, ffmpeg i whisper-cli oraz wskazówkę pobrania modelu. Pliki imitujące zainstalowane modele w teście błędu nie służyły do transkrypcji.
