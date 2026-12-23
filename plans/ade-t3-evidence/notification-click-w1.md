# Kliknięcie powiadomienia systemowego

## NTF-05

Wiersz: NTF-05
Data: 2026-12-23
Rewizja: kod aplikacji 3859c61cb59fc5080a9b9d83f4185513bee2cff6, testy 226982a14ea93fea59242e236b4d61236f5cbee3 na Linuksie i 28b2086adfd18c7193596e1157de82a6ea70050b na macOS (różni je tylko obsługa okna wyboru GTK). ADE 0.1.138.

- macOS 27.3 ARM64 na Studio, pakiet debug `Agent.app` podpisany ad hoc. SHA-256 programu `ade-tauri`: `a4173e872c2511ad37a72743c76bd140425dfeed6453c7a0c96b6abe3201b85b`.
- Ubuntu 24.04 ARM64 w kontenerze bez sieci, pakiet release `ADE-linux-aarch64.tar.gz`. SHA-256: `37c390a821e8f26b3f115465f50361dacbc8d0cc4dbbaa89f5389d0c4189ab09`.

Wynik: na Linuksie przeszło prawdziwe kliknięcie powiadomienia. Na macOS przeszło wszystko poza samym banerem, którego kliknięcie było symulowane. Na Windows test jest napisany i nie był jeszcze uruchomiony.

Test: `e2e/system-notification.e2e.ts` w `ade/web`. `e2e/activity.e2e.ts -g NTF-05` sprawdza to samo na komunikacie w aplikacji, przeszło na macOS 4/4.

### Kroki

Sesja „target” kończy turę w tle, a aplikacja z wyłączonymi komunikatami w oknie wysyła powiadomienie do systemu. Potem sesja zmienia miejsce i test klika powiadomienie. Po każdym kliknięciu powiadomienie zniknęło.

1. Po przypięciu sesji kliknięcie otworzyło ją w głównym widoku. Okno miało otwartą kartę przeglądarki, a na macOS było zminimalizowane i wróciło z Docka.
2. Po otwarciu sesji w osobnym pasie kliknięcie ustawiło fokus w jego polu wiadomości. Główna rozmowa i jej szkic zostały.
3. Po przeniesieniu do osobnego okna kliknięcie dało fokus temu oknu, na macOS po jego zminimalizowaniu. Główna rozmowa została.
4. Po usunięciu sesji pojawił się komunikat „This session is no longer available.”, a otwarta rozmowa się nie zmieniła.

### Linux

Test uruchamia własną szynę D-Bus i serwer powiadomień dunst na osobnym Xvfb. Kliknięcie wysyła `xdotool` w okno powiadomienia. Każdy z czterech przypadków przeszedł 4/4, od 2,1 s do 8,0 s.

### macOS: co było symulowane

Kopia pakietu z własnym identyfikatorem `com.rokartur.t3e2e` nie ma zgody na powiadomienia, a test nie odpowiada na pytanie systemu. Baner nie pokazał się więc na ekranie i nikt go nie kliknął. Biblioteka `e2e/notification-click.m`, wczytana do kopii aplikacji, odczytuje powiadomienia przyjęte przez `NSUserNotificationCenter`. Potem ustawia w powiadomieniu prywatne pole `_activationType` i sama wywołuje delegata aplikacji, tak jak system po kliknięciu. Test dowodzi, że aplikacja oddała powiadomienie systemowi i że jej obsługa kliknięcia otwiera właściwe miejsce. Nie dowodzi samego kliknięcia banera.

Cztery przypadki przeszły po razie, od 6,8 s do 9,0 s.

### Windows

Powiadomienia wysyła własny kod w `ade/tauri/src/notice.rs`, bo według T3 Code system gubi kliknięcie powiadomienia, które zeszło już z ekranu.

- Gdy użytkownik jest poza Agentem, powiadomienie zostaje na ekranie do odpowiedzi albo do powrotu do dowolnego okna Agenta. Powrót zdejmuje wszystkie, jak w T3 Code.
- Sesja ma naraz jedno powiadomienie o stanie i jedno z wiadomością od modelu. Koniec tury zastępuje wcześniejszy stan, ale nie zdejmuje wiadomości, którą model wysłał tuż przed nim.
- Gdy okno Agenta jest z przodu, powiadomienie znika samo. T3 Code nie wysyła wtedy żadnego. W Agencie zostaje, bo wyłączenie komunikatów w oknie nie może wyłączyć powiadomień systemowych (NTF-04).
- Zostają też powiadomienia o prośbie o uwagę. T3 Code trzyma na ekranie tylko te o końcu pracy, ale kliknięcie prośby byłoby gubione tak samo.
- Przycisk „Open session” jest w języku okna, w każdym z dziesięciu katalogów.

Powrót do Agenta zdejmuje powiadomienie, więc na Windows nie da się go kliknąć po przeniesieniu sesji do pasa lub okna w samej aplikacji. Test sprawdza tam, że powiadomienie wtedy zniknęło. Przypięcie i usunięcie robi poleceniami przy oknie w tle, jak zrobiłby to inny klient, i klika prawdziwe powiadomienie.

`notice.rs` przeszedł `cargo clippy --all-targets --target x86_64-pc-windows-msvc -- -D warnings` w osobnym małym pakiecie z atrapą `tauri`. Składnię `windows-native.ps1` sprawdził PowerShell 7.4.6 na macOS. Niczego nie uruchomiono na Windows.

### Pozostaje

- Windows: `system-notification.e2e.ts` w tauri.yml, pięć testów, oraz `notice::tests::windows_reads_the_toast`.
- macOS: kliknięcie prawdziwego banera. Wymaga zgody właściciela na powiadomienia dla pakietu testowego w Ustawieniach systemowych.
