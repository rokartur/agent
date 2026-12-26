# Dyktowanie i zrzut okna z prawdziwymi zgodami macOS

Wiersze: VOX-12, VOX-16, VOX-18
Data: 2026-12-26
Rewizja: `39fca975` na gałęzi próby `ci/beta-perms`. Jej folder `ade/` (drzewo `78358740`) zawiera wszystkie cztery poprawki opisane niżej.
Wynik: spełnione, 32 z 32 sprawdzeń. Zdanie wypowiedziane do mikrofonu trafia przez Apple Speech do kompozytora, a zrzut okna TextEdit z jego tekstem do szkicu.
Test: przebieg GitHub Actions 51977840777, skrypt tymczasowy (najważniejsze polecenia są w sekcji „Jak powtórzyć”). Usterek pilnują `a_start_does_not_wait_for_the_answer_about_the_microphone`, `a_recording_ended_before_the_answer_stops_at_once_and_never_begins` i `a_refused_speech_recognition_keeps_the_button_and_is_the_reason` w `ade-tauri` oraz `dictation.test.tsx`. Po przeniesieniu poprawek na nowszy `main` (`f8f2b7e9`) przeszły jeszcze testy okna z atrapami: `dictation.e2e.ts` i `window-snapshot.e2e.ts`, 23 z 23.

## Maszyna

Runner `macos-26-arm64`: macOS 26.7.3 (25G342), język `en_US`, System Integrity Protection wyłączone. Paczka release `Agent.app` 0.1.138 z podpisem ad hoc, SHA-256 `ade-tauri` `e547bd23e49da7f4bceb82abb2001595b74d4911294a2a8c294378efb45a1db6`.

Dyktowanie i zrzut działają bez atrap: Apple Speech na urządzeniu, `screencapture`, dostępność i okno TextEdit są prawdziwe. Podstawiona jest tylko sesja (`--fake-agent`), bo próba nie ma konta dostawcy. Człowieka zastępują `say`, które mówi do wirtualnej karty BlackHole (domyślne wejście i wyjście), Playwright, który klika w Agencie, i System Events, które klika w pytania macOS. Przed każdą próbą zgody Agenta są kasowane, a potrzebne wpisywane do bazy TCC.

## Dyktowanie

Każde zdanie jest losowane tuż przed próbą, więc nie może pochodzić z aplikacji. Do kompozytora trafiło słowo w słowo 7 z 7 zdań, bez kropki na końcu:

| Próba | Zdanie |
|---|---|
| Pierwsze użycie, zgoda na oba pytania macOS | The silver monkey carries heavy lanterns across the golden desert |
| Zgody nadane wcześniej | The yellow tiger carries heavy umbrellas across the frozen river |
| Zgody nadane wcześniej | The orange elephant carries heavy umbrellas across the frozen river |
| Zgody nadane wcześniej | The silver elephant carries broken lanterns across the quiet airport |
| Po zatrzymaniu nagrania w trakcie pytania | The silver rabbit carries wooden umbrellas across the golden desert |
| Po odrzuceniu nagrania w trakcie pytania | The purple rabbit carries wooden pianos across the quiet airport |
| Drugi start, gdy pytanie wciąż było otwarte | The orange elephant carries tiny umbrellas across the golden desert |

Kontrola: nagranie bez mowy daje „No speech heard” i pusty kompozytor.

We wcześniejszym przebiegu 51967016978 każde z trzech zdań różniło się jednym słowem: „forty” i „eleven” rozpoznanie zapisało cyframi, a „carries” jako „carry”. Dlatego losowane słowa nie mają już liczebników.

Gdy macOS pyta o mikrofon, okno odpowiada. „Stop” i „Discard” od razu kończą nagranie, a późniejsza zgoda niczego nie zaczyna. Zamknięcie okna kończy aplikację.

## Zrzut okna

TextEdit pokazywał plik z losowym znacznikiem. Obraz (673×439) i notatka trafiły do szkicu, a znacznik jest i na obrazie, i w notatce:

| Próba | Znacznik |
|---|---|
| Menu dodawania → „Attach a window snapshot” | `marker-a304e2d9169b` |
| Skrót: oba klawisze Shift, gdy TextEdit jest na pierwszym planie | `marker-04149a1525ea` |
| Menu dodawania, dźwięk zrzutu wyłączony | `marker-e1b7fb50f544` |

Notatka z drugiej próby zawiera `text_area value="Shopping list for the lighthouse.\nmarker-04149a1525ea\nThird line." [0,32 656×384] (focused)`. Po skrócie okno Agenta wyszło przed TextEdit, a szkic nie został wysłany. Nad oknem stało pytanie macOS o mikrofon, opisane w sekcji „Co próba znalazła”.

Przy pierwszym zrzucie macOS pyta też, czy Agent może ominąć systemowy wybór okna („bypass the system private window picker”). Obraz trafił do szkicu, choć nikt na to pytanie nie odpowiedział.

## Co widać bez zgody

| Zgoda | Co mówi Agent |
|---|---|
| Mikrofon: odmowa w pytaniu albo w Ustawieniach systemowych | „Mic blocked” z przyciskiem „Open settings”, który otwiera stronę Microphone. macOS nie pyta już o Speech Recognition. |
| Speech Recognition: odmowa w pytaniu albo w Ustawieniach systemowych | „Speech Recognition blocked” z przyciskiem „Open settings”, który otwiera stronę Speech Recognition. |
| Nagrywanie ekranu | Okno wyboru: „Allow Screen Recording for Agent to capture pictures and recordings of windows.” Po wyborze: „Attached the window note only. Check Screen Recording permission in System Settings, Privacy & Security.” Skrót się nie włącza: „Allow Screen Recording for Agent before enabling SnapShots.” |
| Dostępność | Okno wyboru: „Allow Accessibility for Agent to include the text of a window in its snapshot.” Obraz jest, a notatka mówi „No text: allow Agent in System Settings, Privacy & Security, Accessibility.” Skrót się nie włącza: „Allow Accessibility for the global SnapShot shortcut.” |

Bez nagrywania ekranu macOS ukrywa tytuł okna, więc notatka nie ma też tekstu: Agent nie zgaduje, które to okno.

## Co próba znalazła

1. Kliknięcie mikrofonu zawieszało całe okno, dopóki użytkownik nie odpowiedział macOS (przebieg 51949226323: brak reakcji przez 15 s w każdej z trzech prób). Poprawka: „keep the window alive while macOS asks for the microphone”, a po niej „begin nothing when a dictation ends before the microphone opens”.
2. Odmowa Speech Recognition dawała „Voice input unavailable” bez drogi do ustawień. Po odmowie w Ustawieniach systemowych przycisk mikrofonu znikał bez słowa. Poprawka: „say when Speech Recognition is refused and where to allow it”.
3. Odmowa mikrofonu w pierwszym pytaniu nie dawała żadnej informacji: Agent pokazywał „Listening…”, a potem „Heard nothing.” (przebieg 51967016978), bo Core Audio po odmowie podaje ciszę. Poprawka: „name the microphone a user refuses at the first question”.

Zostaje jedno zachowanie, którego nie zmieniono: zrzut z dźwiękiem wywołuje pytanie macOS o mikrofon. Ten sam zrzut bez dźwięku nie pyta. Prawdopodobna przyczyna to BlackHole, które jest jednocześnie wyjściem i wejściem. Zrzut trafia do szkicu także bez odpowiedzi na to pytanie.

## Czego próba nie pokazuje

- Paczki z podpisem Developer ID i hardened runtime. Wymaga ona uprawnienia `com.apple.security.device.audio-input`; jest ono w `ade/tauri/entitlements.plist`, ale przy podpisie ad hoc macOS go nie sprawdza.
- Ludzkiego głosu, fizycznego mikrofonu i języka innego niż angielski.
- Przełączników w Ustawieniach systemowych: odmowę „w Ustawieniach” wpisano do bazy TCC.

## Jak powtórzyć

Tylko na jednorazowej maszynie z wyłączonym SIP: te polecenia zmieniają jej ustawienia prywatności i dźwięku.

```sh
brew install --cask blackhole-2ch && brew install switchaudio-osx && sudo killall coreaudiod; sleep 3
for type in input output system; do SwitchAudioSource -t $type -s "BlackHole 2ch"; done
defaults write com.apple.assistant.support "Dictation Enabled" -bool true

# auth_value: 2 zgoda, 0 odmowa, brak wiersza oznacza pytanie. Ekran (ScreenCapture) i Accessibility są w /Library/…/TCC.db.
tccutil reset All com.rokartur.agent
for service in Microphone SpeechRecognition; do
  sudo sqlite3 "$HOME/Library/Application Support/com.apple.TCC/TCC.db" "INSERT OR REPLACE INTO access (service,client,client_type,auth_value,auth_reason,auth_version,indirect_object_identifier_type,indirect_object_identifier,flags) VALUES ('kTCCService$service','com.rokartur.agent',0,2,3,1,0,'UNUSED',0);"
done
sudo killall tccd

open -n Agent.app # Uruchomiony z powłoki Agent korzystałby ze zgód powłoki.
say -r 150 "The silver elephant carries broken lanterns across the quiet airport."
osascript -e 'tell application "System Events" to tell process "UserNotificationCenter" to click button "Don’t Allow" of window 1'
```
