# Powiadomienia i dostępność sesji

Wiersze: NTF-01, NTF-02, NTF-03, NTF-04, NAV-04, NAV-05
Data: 2026-12-22
Rewizja: Studio, macOS ARM64, podpisana Reader559.app SHA-256 `76e8667734c1d539837ff0537d37f0040740d091c41c8be5c7d7c21a837a9089`, CLI 0.1.142 SHA-256 `e33fe39a03a9619f447492d63d800a1d192de717da2157b174f06429f6db8567`. Wzorzec T3 Code 3f4e5a2, packages/contracts/src/settings.ts, ThreadActivityAnnouncer i BackgroundThreadAnnouncer.
Test: W `/tmp/ade-622-47a0/chat559/ade/web` wykonano `bun run e2e e2e/activity.e2e.ts -g 'NTF-01|the bell opens the oldest|BAR-26'` oraz `bun run e2e e2e/serve.e2e.ts -g 'NAV-04|SES-01: an answer|a new project session streams'`.
Wynik: 3/3 i 3/3 w CEF. Dzienniki `/tmp/ade-622-47a0/chat559/readntf559/log` i `/tmp/ade-622-47a0/chat559/readnav559/log`. Vitest 2677/2677, tsc i oxlint bez błędów w `readercheckb559.log`. Test Rust `notification_channels_are_independent_and_muting_wins` przeszedł w `alertbind559.log`.

## Powiadomienia

Decyzje o wysłaniu do systemu, wyborze dźwięku Glass lub Funk oraz pokazaniu komunikatu sprawdzono w obu kategoriach dla wszystkich czterech trybów, z włączonymi i wyłączonymi komunikatami. Sprawdzono też pusty dźwięk, wyłączoną kategorię i wyciszenie projektu. Wartości domyślne trybu i komunikatów to off oraz false. W CEF sesja w tle skończyła pracę przy wyłączonych alertach systemowych. Dzwonek i niezależnie włączony komunikat zadziałały, kliknięcie otworzyło właściwą sesję. Po wyłączeniu komunikatów nadal wzrósł licznik. Po wyciszeniu projektu dwie sesje widniały w dzwonku bez kolejnego komunikatu. Odpowiedź z odrębnego terminala na pytanie w widocznym oknie zmieniła wywołanie set_badge z 1 na 0. Próba ze 104 sesjami sprawdziła też spadek po otwarciu najstarszej i najnowszej oraz zbiorcze oznaczenie jako przeczytane. Poprawiono podwójne odczytywanie statusu ikony w dzwonku.

## Czytnik ekranu

W trybie zen zmierzono tytuł oraz treść regionów aria-live podczas pracy, zgody na zapis i końca. Osobna próba sprawdziła pytanie, odpowiedź z terminala i powrót tytułu do zwykłego stanu. Poziom messages przekazał odpowiedź, everything także nazwę narzędzia. Test reduktora odrzucił myśli, argumenty narzędzia i poprzednie fragmenty po replay. Zakończenie w tle trafiło do osobnego regionu z nazwą właściwej sesji.

## Granice

Sprawdzono decyzje aplikacji i dane wysyłane do systemu. Testy nie mierzyły sprzętowego wyjścia audio, wypowiedzi VoiceOver ani kliknięcia banera w centrum powiadomień macOS. Weryfikacja NTF-05 pozostaje otwarta.

## Otwarcie sesji w bieżącym panelu lub oknie

22 grudnia 2026 r., Studio, macOS ARM64, ADE 0.1.138, baza 31d2733e ze zmianami roboczymi. SHA-256 programu w NoticeLane559.app wynosi 6573651ad2156573e6178a68fcb6ca3418d56108566defdcb4ead6c43aa45270.

NTF-05 pozostaje częściowo sprawdzone. Na DropFix559.app kliknięcie komunikatu po przeniesieniu sesji do osobnego panelu zostawiało jego pole wiadomości bez fokusu. Po zmianie przycisk w aplikacji i zdarzenie systemowe korzystają z tej samej funkcji wyboru panelu. Wybranie przeniesionej sesji zachowało szkic głównej rozmowy. Kliknięcie po przypięciu otworzyło właściwą sesję. Po usunięciu użytkownik zobaczył ostrzeżenie i pozostał w swojej rozmowie. Na macOS osobna próba zminimalizowała dodatkowe okno przez Accessibility. Kliknięcie przywróciło to okno i ustawiło w nim fokus.

Test: skompilować e2e/desktop-native.swift i podać ścieżkę programu w ADE_TEST_NATIVE_MENU. W ade/web uruchomić bun run e2e e2e/activity.e2e.ts e2e/window.e2e.ts -g 'NTF-05|NTF-01|WIN-62/63/64|WIN-58/59'. Wynik 7/7. Dzienniki na Studio w /tmp/ade-622-47a0/chat559, podkatalogi noticeLaneA559 i noticeLaneE559. Sprawdzenie banera o unikatowym tytule w Centrum powiadomień nie znalazło go w drzewie dostępności (noticeA559). Nie zmieniano systemowych zgód ani trybu skupienia.
