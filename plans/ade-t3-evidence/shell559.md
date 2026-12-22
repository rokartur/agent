# Polecenia powłoki w kompozytorze ADE

Wiersze: KEY-01
Data: 2026-12-21 i 2026-12-22
Rewizja: ADE 0.1.138, Studio, macOS ARM64. Agent CLI z `rewcli559/cli/target/debug/agent` ma SHA-256 `e33fe39a03a9619f447492d63d800a1d192de717da2157b174f06429f6db8567`.

## Granice wykonania

Polecenie wprowadzone do kompozytora wymaga osobnego zatwierdzenia po zakończeniu bieżącej tury. Okno pokazuje pełny tekst, katalog roboczy i informację o dołączeniu wyniku do następnej wiadomości. CLI przyjmuje decyzję tylko raz, w ciągu dwóch minut od podglądu, na tym samym połączeniu, w tej samej sesji i katalogu. Zatwierdzenie przekazuje tylko numer decyzji. Nowa tura unieważnia podgląd.

Okno korzysta z istniejącego wykonawcy `Command::Bash`. Ograniczone sesje, tryb planowania, brak zaufania, odmowa polityki powłoki lub pasujący hak `before_tool` blokują wykonanie. CLI sprawdza aktualny plik ustawień także przy zatwierdzeniu. Polecenia zdalne, API klientów mobilnych i przyciski odpowiedzi modelu nie mają dostępu do tej operacji. Po utracie połączenia trzeba dokonać nowego przeglądu.

Test: Testy CLI i test przekazywania połączenia przez tailnet przeszły na Studio, 38/38 w `/tmp/ade-622-47a0/rewcli559/window.log`. Dwa dodatkowe scenariusze na żywym gnieździe CLI potwierdziły odmowę w sesji zarządzanej i wygaśnięcie potwierdzenia po ponownym połączeniu (`win559/shell17-cli2.log`). Vitest w plikach composer-queue, transcript-model, composer-send i thread przeszedł 100/100 prób (`win559/shell17-vitest.log`). Próba z danymi transkrypcji wymagała skopiowania do izolowanego katalogu istniejących plików `ade/tests`.

Pełna próba kompozytora objęła 28 plików i 384/384 testy Vitest (`win559/shell17-composer.log`). Kontrola typów TypeScript zakończyła się kodem 0.

Test `shell_reviews_require_a_current_unrestricted_local_window` w ade-core przeszedł na Studio (`rewcore559.log`). Pierwsze uruchomienie okna w Rew559 dało 12/17. Tauri odrzuciło pięć prób z komunikatem `session_shell not allowed` jeszcze przed wywołaniem CLI (`win559/shell17-rew.log`). W pliku `ade/tauri/capabilities/default.json` dodano rejestrację tej jednej metody dla tych samych lokalnych okien głównych i odłączonych. Nie włączono wtyczki powłoki ani dostępu zdalnego.

Na Shell559 (SHA-256 `31e495d666e46f4941966d6ba78e14eceded18dd99fad70ef2157745f26bc66e`) przeszło 16/17 prób (`win559/shell17-signed.log`). Dwie powtórki diagnostyczne potwierdziły, że po obu prawidłowych wynikach komend okno próbowało zbyt wcześnie dostarczyć wiadomość z kolejki (`win559/shell17-diag.log`). CLI zwrócił komunikat `A turn is running. Your draft is unchanged.` i zachował treść. Poprawka w kompozytorze czeka na zakończenie nowej tury w transkrypcji. Działa również, gdy cały proces powłoki kończy się pomiędzy odświeżeniami widoku. Po tej zmianie powtórzono kontrolę typów, lint i 384/384 testy Vitest (`win559/shell17-pump-composer.log`).

## KEY-01

Alert559.app (SHA-256 `61f8f2e52f6354a1f4f3a297e8e844360e7e62c26340120d448269b7d445576c`) przeszła trzy kolejne powtórki scenariusza z dwoma poleceniami i następną wiadomością (`win559/shell17-alert-repeat.log`). Poprawne powiązanie komend z lokalnymi oknami i zgodność typów sprawdzono w `alertbind559.log`. Ten przebieg zastępuje częściowy wynik KEY-01 z `follow-ups559.md` dotyczący dawnego przekierowania do terminala.

W kontrolowanej turze modelu wysłano kolejno `!echo apples>> picked.txt && cat included.txt`, `!!echo pears>> picked.txt && cat excluded.txt` i zwykłą wiadomość. Wszystkie trzy wpisy czekały w oryginalnej kolejności. Skryptowe kliknięcie przycisku nie wystarczyło do wykonania pierwszej komendy. Po dwóch osobnych potwierdzeniach plik zawierał dokładnie dwie linie w oczekiwanej kolejności, a w transkrypcji pojawiły się oba wyniki. Dopiero wtedy model otrzymał następną wiadomość z wynikiem z included.txt, bez treści i nazwy excluded.txt.

## DYN-02

Pojedynczy `!` bez tekstu nie wywołuje modelu ani powłoki. Weryfikacja obejmuje też obsługę błędu polecenia, anulowanie, brak zaufania oraz dodanie odmowy w ustawieniach po podglądzie. Nie zmieniano sposobu wykonywania tych poleceń w terminalu. Test dla Windows wybiera `shell: "cmd"` i `type`, a CLI sprawdza reguły aktywnej powłoki. W tej serii wykonano wyłącznie wariant macOS na Studio, więc zachowanie na Windows nadal wymaga potwierdzenia.

Wynik: 17/17 Playwright w 1,6 min (`win559/shell17-alert.log`). Na Studio w `/tmp/ade-622-47a0/win559/shell17/ade/web` wykonano `bunx playwright test e2e/{serve-follow-ups,serve,serve-dynamic,thread}.e2e.ts -g 'KEY-01|KEY-07|Steer joins|CHAT-17: Queue|CHAT-17 and CHAT-18: ACP|DYN-02' --timeout 80000` na porcie 25417, z Alert559.app oraz rewcli559. Log zawiera ostrzeżenia macOS o rozszerzeniu piaskownicy dla tymczasowej paczki. Testy ukończono bez pominięć.
