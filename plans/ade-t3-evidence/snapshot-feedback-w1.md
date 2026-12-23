# Błysk, dźwięk i animacja przechwycenia okna

Wiersze: VOX-15
Data: 2026-12-23
Rewizja: gałąź ade-w1-verify na bazie `4bb1b49a`, commit `15a6613a`. ADE 0.1.138.

Test: `ade/web/e2e/window-snapshot.e2e.ts` na podpisanej aplikacji, Studio (macOS 27.3, ekran 3072×1728).

Wynik: 16/16 w całym pliku, w tym 2/2 VOX-15. Test błysku przeszedł potem jeszcze trzy razy z rzędu.

SHA-256 `Agent.app/Contents/MacOS/ade-tauri`: `6354825d2f84ad6ebf3535868360c8e83f719abac41f4a98ccfc73590219b05b`

## VOX-15

Wiersz: VOX-15
Data: 2026-12-23
Rewizja: jak wyżej

Test:

- „VOX-15: the flash lights up another app's window for a moment and takes neither clicks nor focus, with an audible pop”
- „VOX-15: snapshot sound, flash and motion are independent, including a failed capture”

Kroki: Osobny program (`ade/web/e2e/snapshot-flash.swift`) otwiera zwykłe okno i co 4 ms pyta serwer okien o listę okien. Okno wybiera się z menu „Attach a window snapshot”.

Wynik: Błysk, dźwięk i animacja działają zgodnie z wierszem, każde z własnym ustawieniem. Źródło obrazu było atrapą.

Prawdziwy panel `snap::flash`:

- Panel ma dokładnie położenie i rozmiar wybranego okna: [1326, 717, 420, 292] dla obu.
- Jasność panelu to 0,16. Zniknął po 131,8, 133,1 i 136,3 ms.
- Kliknięcie w tym miejscu trafiłoby w okno pod spodem, a nie w panel. Aplikacja na pierwszym planie się nie zmieniła.
- Dźwięk Pop zagrał raz: szczyt próbek w prawdziwym `AudioContext` przekroczył 0,05, po czym kontekst się zamknął.
- Przechwycenie, które się nie udało, nie pokazało drugiego błysku.

Ustawienia: Pop to jeden bufor 120 ms, Click jeden 180 ms, Off żadnego, także przy nieudanym przechwyceniu. Miniatura leci do szkicu i znika. Nie ma jej po wyłączeniu animacji ani przy systemowym ograniczeniu ruchu. Po wyłączeniu błysku kolejny zrzut go nie wywołał.

Symulowane było źródło obrazu (`ADE_MEDIA_TOOLS`), bo Studio nie ma zgody na nagrywanie ekranu. Dźwięk zmierzono przed głośnikiem i wyciszono, więc nikt go nie słyszał. Usterek nie znaleziono.
