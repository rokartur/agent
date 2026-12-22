# Czas pracy i koszt w rozmowie

Wiersze: JRN-07

Data: 2026-12-21

Rewizja: ADE 0.1.138, macOS arm64 na Mac Studio. Kopia nav51 z bazy `0f671972cccd99a23e75447e19194781da4b5e05` i lokalnymi zmianami. SHA-256 paczki `1b4e830721c0a410b604bed867980b82a7224410148cf55ec0b75c0f5b94bc3e`, programu `2b2a594f32653920f40eb1d7692d9f58ec0e410032a681beaa43742ba3672f60`. Podpis aplikacji i archiwum przeszły kontrolę.

Test: Dwa testy Playwright `JRN-07` z `serve-preferences.e2e.ts` i `transcript.e2e.ts` uruchomione razem na Studio w `ade-657-usage.e2e.ts` (jrn657c.log). CLI SHA-256 `9b03641d5cf374cbd124d6604c686a18a50594aeb147b5c6e71af4df77524dfa`. Lokalnie sprawdzono zakresy czasu i widok Stats w testach CLI oraz [rozliczanie żądań i kont](cli-contracts.md#jrn-07) w pierwotnej weryfikacji.

Wynik: 2/2 na Studio po wcześniejszym przekroczeniu czasu zamykania aplikacji. Trzy żądania do symulowanego modelu dały 380 tokenów z odczytem i zapisem cache. `/usage` pokazało brak wyceny oraz osobne sumy `spent` i `tool_time` zgodne z dziennikiem po wykonaniu `sleep 0.2`. Odtworzenie dwóch tur z kosztem narastającym 0,35 i 0,50 USD pokazało w stopkach 0,350 i 0,150 USD. Lokalne fmt i clippy przeszły, 1128 testów CLI przeszło, 4 pominięto.
