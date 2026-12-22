# Telefony odłożone (2026-12-22)

Użytkownik zdecydował: „wywal na razie opcje Telefonow”. Opcje są ukryte, a kod i zapisane ustawienia zostają.
Przełącznik to `AGENT_FEATURE_FLAGS=phones` (`ade/tauri/src/features.rs`, `ade/web/src/phones.ts`), domyślnie wyłączony.

Bez flagi nie ma:

- strony **Devices** w ustawieniach, w ich wyszukiwarce i w palecie; link do niej otwiera General;
- karty **Device** w panelu; karta zapisana w układzie okna znika przy starcie i trzeba ją potem otworzyć ponownie;
- pozycji **Capture a device screen**; nagrywanie obejmuje same okna i jest tylko na macOS;
- sekcji **Phone** na stronie powitalnej;
- narzędzi `device_*` u agentów i gniazda `devices.sock`; przechwytywanie nie uruchamia `adb` ani `simctl`.

Zostaje **Sharing & access**. Ten sam serwer obsługuje inne przeglądarki i zewnętrzne aplikacje MCP, więc link
z tej strony nadal otworzy się też w przeglądarce telefonu.

Wiersze DEV-01…DEV-06, MOB-01 i MOB-03 są zablokowane do czasu przywrócenia telefonów.

Test domyślnego ukrycia: `ade/web/e2e/phones-hidden.e2e.ts`. Testy urządzeń włączają flagę.

Zgłoszenia #682 i #686 zamknięto 2026-12-22 jako „not planned”. Niesprawdzone pola zostały puste.
