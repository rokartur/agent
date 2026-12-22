# Cofanie zmian i zimny start ACP

Wiersze: SES-10, SES-15
Data: 2026-12-22
Rewizja: Studio, macOS ARM64, podpisana Rew559.app SHA-256 `de3eaa2f24d324d5bb03e7ef30edad17d5c32990060c5dd519437d633370d4ea`, agent 0.1.142 SHA-256 `e33fe39a03a9619f447492d63d800a1d192de717da2157b174f06429f6db8567`.
Test: W `/tmp/ade-622-47a0/chat559/ade/web` wykonano `bun run e2e e2e/serve.e2e.ts -g 'KEY-30|SES-10|switching model keeps context|SES-11'` oraz `bun run e2e e2e/thread.e2e.ts -g 'SES-15|CHAT-19'`.
Wynik: 5/5 oraz 3/3 w CEF. Dzienniki `/tmp/ade-622-47a0/chat559/rewfile/log` i `/tmp/ade-622-47a0/chat559/rewcold/log`. Dodatkowo 38/38 przypadków CLI w `rewcli559/window.log`, 2674/2674 Vitest w `rewcheck559.log`, bez błędów tsc i oxlint.

## SES-10

Rzeczywisty CLI i lokalny model HTTP. Zweryfikowano odrzucenie brakującego indeksu, decyzji o plikach, niepoprawnego typu i nieaktualnego promptu. Żywy proces testu z kartą drugiej sesji w podkatalogu zablokował cofnięcie plików. Po odmowie zapis i historia pozostały na miejscu. Cofnięcie samej rozmowy zachowało zapis i przywróciło szkic. W osobnym scenariuszu przywrócono plik i zachowano późniejszą ręczną edycję. Poza repozytorium CLI wypisał oba pominięte repozytoria Git, web oraz services/api. Osobny przypadek potwierdził podwójny Escape i brak plików do przywrócenia.

## SES-15

Adapter testowy ACP czekał przed uzgodnieniem protokołu. Pasek wyświetlił Working i Stop. Zatrzymanie zachowało drugi prompt w kolejce. Zgodnie z CHAT-19 dopiero Resume uruchomiło ten wpis po starcie procesu. Brak pliku wykonywalnego i niedozwolony tryb zachowały szkic zarówno w edytorze, jak i w indeksie po zapisie. W obu przypadkach transkrypt pozostał pusty.
