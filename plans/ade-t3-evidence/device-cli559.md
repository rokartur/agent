# Otwieranie urządzeń z agent-device

Wiersze: DEV-06, potwierdzenie częściowe

Data: 2026-12-22

Rewizja: 31d2733e ze zmianami roboczymi na Studio. SHA-256 ade-tauri w DeviceCli559.app 2e65a1d9f28f3b5e215ed74dbf60cf7e654fb49457ee816e8443679c3820c800. Porównanie z apps/server/src/mcp/toolkits/device/handlers.ts i deviceToolVersions.json w T3 Code 3f4e5a2.

Test: W /tmp/ade-622-47a0 na Studio zapisano chat559/devA559/log (Playwright), devCheck559.log (Tauri), devCheck559-core.log (rdzeń) i cliDeviceSmoke559/snapshot.log (agent-device 0.22.0). TypeScript wygenerowany z kontraktu Rust zgadza się z plikiem w repozytorium.

Wynik: Przeszło 6/6 testów okna, w tym 2 dotyczące urządzeń, 1216/1216 wybranych testów Tauri i 360 testów rdzenia (6 pominiętych). Samo włączenie panelu nie udostępnia narzędzi. Po dodatkowej zgodzie nowy wątek dostał urządzenie i parametry programu, bez jego samoczynnego uruchomienia. Osobne testy obejmują zmianę identyfikatora po starcie emulatora, rozdzielenie wątków, brak lokalnego celu dla SSH i poprzednie zachowanie bez instalacji. Wyłączenie dostępu blokuje kolejne wywołanie MCP.

Próba okna używała atrap urządzeń i programu rejestrującego argumenty. Oddzielnie uruchomiono help snapshot w prawdziwym agent-device 0.22.0 z argumentami Androida i sesji w tymczasowym katalogu. Xcode na Studio nie zgłasza dostępnych symulatorów, nie ma też zainstalowanego emulatora Android SDK. Nadal trzeba sprawdzić sterowanie aplikacją na urządzeniu, powiązanie procesu z sesją po odwołaniu dostępu oraz obsługę hostów zdalnych. ADE nie instaluje pakietu npm za użytkownika.

Po poprawce widoczności karty i obsługi awarii na Studio przeszło 25/25 prób okna OverlayFix559.app, w tym wszystkie scenariusze devices.e2e.ts. Dziennik /tmp/ade-622-47a0/chat559/devC559/log. Ta seria nadal używała kontrolowanych urządzeń.
