# Prywatność logów, diagnozy i historii odpowiedzi — kryteria, wynik, ograniczenia

Obszar: „Uprawnienia i prywatność” z `plans/ade-t3-code-prompt.md` §8 i zakres `SECURITY.md` (wyciek kluczy API,
tokenów OAuth i innych danych z `~/.agents`). Dotyczy `ade.log`, jego ogona w ustawieniach, pliku czytanego przez
sesję triage oraz zdarzenia `Answered` w historii sesji. Wszystkie dane w testach są sztuczne (`fake-…`, `FAKEfake…`).

Pliki: `ade/core/src/log.rs`, `ade/core/src/log/redact.rs` (nowy), `ade/core/src/event.rs` (`without_secrets`).
Bez nowych zależności. Bez commitów.

## API do integracji

`ade_core::log::redact(text: &str) -> String` — czysta funkcja: nie czyta plików ani zmiennych środowiska, nie
loguje. Tekst bez sekretów wraca bajt w bajt. Zastępnik to `ade_core::event::SECRET` (`[secret]`). Idempotentna.
Do użycia w widoku logu worktree, błędach IPC i triage. Dla strumienia czytanego linia po linii klucz prywatny wymaga
stanu: `log::redact::Lines` jest `pub(crate)`; poza `ade-core` redaguj cały bufor albo ogon naraz.

## Kryteria (zapisane przed zmianą)

| ID | Oczekiwany wynik | Przypadek brzegowy | Test |
|---|---|---|---|
| PRV-01 | Token o znanym prefiksie znika z tekstu w dowolnym miejscu: `sk-`, `sk_live_`/`sk_test_`, `rk_live_`/`rk_test_`, `whsec_`, `ghp_`/`gho_`/`ghu_`/`ghs_`/`ghr_`, `github_pat_`, `glpat-`, `xox[bpars]-`, `xapp-`, `AKIA`/`ASIA`, `AIza`, `npm_`, `hf_`, JWT (`eyJ….….…`), `ya29.` | w nawiasach, sam w linii, obok znaków spoza ASCII | `a_token_with_a_known_prefix_is_cut_wherever_it_stands` |
| PRV-02 | Wartość pola, zmiennej, nagłówka lub flagi o nazwie sekretu znika, nazwa zostaje. Nazwy (końcówka, bez rozróżniania wielkości liter): `token`, `secret`, `password`, `passwd`, `passphrase`, `api[_-]key`, `access[_-]key`, `secret[_-]key`, `private[_-]key`, `credential(s)`, `signature`; całe: `auth`, `pwd`, `sig`. `Authorization` i `Cookie` tracą resztę linii | `K=v`, `K = v`, `'v ze spacją'`, JSON, JSON w napisie JSON (`\"k\":\"v\"`), cudzysłów w wartości, `Some("v")` z `Debug`, parametr zapytania do `&`, `--flaga v`, `--flaga=v`, `\r\n` | `the_value_of_a_secret_key_is_cut_and_its_name_is_kept` |
| PRV-03 | `Bearer <≥16 znaków>` oraz hasło w adresie `schemat://użytkownik:hasło@host` znikają; długa (≥20) nazwa użytkownika bez hasła też | `@` w haśle, pusty użytkownik (`redis://:hasło@`) | `a_bearer_token_and_a_password_in_a_url_are_cut` |
| PRV-04 | Klucz prywatny PEM znika w całości, także gdy log dostaje go linia po linii | brak linii `END`: ukryte najwyżej 100 linii, potem log pisze dalej | `a_private_key_is_cut_whole`, `a_private_key_without_an_end_does_not_silence_the_log` |
| PRV-05 | Dozwolona treść zostaje bez zmian: SHA commita, UUID sesji, ścieżki, adresy bez hasła, `input_tokens=1200`, `max_tokens`, `token_count`, `token == x`, `token::Kind`, `password=true`, `token=null`, `ssh://git@host`, certyfikat (nie klucz), polskie znaki i emoji | pusty tekst | `what_is_not_a_secret_stays_as_it_was` |
| PRV-06 | Ponowna redakcja niczego nie zmienia | zastępnik po nazwie sekretu i w adresie | `redacting_twice_changes_nothing_more` |
| PRV-07 | Wydajność: 1 MiB logu, sekret w każdej linii, jedno przejście bez wyrażeń regularnych | — | `a_megabyte_of_log_is_redacted_fast` |
| PRV-08 | `ade.log`: każda linia stderr okna i procesów potomnych oraz tekst paniki są redagowane przed zapisem; plik ma `0600`; linie sprzed tej zmiany w `ade.log` i `ade.log.1` są oczyszczane przy starcie przechwytywania, bo sesja triage czyta plik sama | stary log z tokenem, klucz PEM z procesu, istniejący plik `0644` | `log::tests::stderr_lands_in_the_log` |
| PRV-09 | Ogon logu w ustawieniach (`log::tail`) jest redagowany także przy odczycie | sekret w ostatnich liniach | `the_triage_prompt_names_the_log_and_the_tail_keeps_the_last_lines` |
| PRV-10 | Historia odpowiedzi: pole oznaczone `writeOnly: true` lub `format: "password"` ma zastępnik na dowolnej głębokości: obiekt w obiekcie, `items`, `prefixItems`, `additionalProperties`, `$ref` lokalny, `allOf`/`anyOf`/`oneOf`; sekretny obiekt znika cały | `$ref` wskazujący sam siebie (limit głębokości 32), odpowiedź bez `content`, schemat `null`, pole spoza schematu zostaje | `a_secret_field_of_an_answer_is_stored_as_a_placeholder`, `a_nested_secret_field_of_an_answer_is_stored_as_a_placeholder` |
| PRV-11 | Sekret wpisany w zwykłe pole odpowiedzi jest wycinany z tekstu; reszta odpowiedzi i liczby zostają | tablica napisów | `a_secret_typed_into_a_plain_field_of_an_answer_is_cut` |

Stan sprzed zmiany: `without_secrets` obsługiwał tylko `writeOnly` na pierwszym poziomie `properties` (web maskował
też `format: "password"`, rdzeń go zapisywał); log, panika i ogon były zapisywane bez redakcji; `ade.log` miał `0644`.

## Wynik

Środowisko: macOS (Darwin 27.3.0, aarch64), rustc 1.100.1, drzewo robocze na `5361bbe1` z lokalnymi zmianami.

| Krok | Polecenie (w `ade/`) | Wynik | Log |
|---|---|---|---|
| red | `cargo test -p ade-core --locked --lib -- log:: event::tests::a_` (testy + atrapa `redact`) | 4 zielone, **11 czerwonych** | `/tmp/ade-t3-privacy-red.log` |
| green | to samo po implementacji | **15/15** | `/tmp/ade-t3-privacy-green.log` |
| release | `cargo +stable test --release -p ade-core --locked --lib -- log:: event::tests::a_` | 15/15; 1 048 524 bajty w **6,4 ms** (debug: 53 ms) | `/tmp/ade-t3-privacy-release.log` |
| sąsiedzi | `cargo test -p ade-core --locked --lib` | 327 zielonych, 1 czerwony niezwiązany: `agents::codex::tests::the_installed_codex_prints_the_committed_schema` (zainstalowany `codex` drukuje inny schemat niż `ade/tests/codex-schema.json`) | `/tmp/ade-t3-privacy-core.log` |
| fmt | `rustfmt --check --edition 2024` na trzech plikach | czysto | — |
| clippy | `cargo +stable clippy -p ade-core --all-targets --locked -- -D warnings` | 6 błędów, wszystkie w cudzych plikach (`review_git.rs`, `workspace/layout.rs`, `workspace/recover.rs`, `store.rs`); żaden w `log.rs`, `log/redact.rs`, `event.rs` | `/tmp/ade-t3-privacy-clippy.log` |

Clippy nie jest zainstalowany dla aktywnego 1.100.1, więc poszedł na `stable` (clippy 0.1.100) w osobnym katalogu
budowania. Nie uruchomiono: `ade-tauri`, GPUI (`ade/src`), E2E i zbudowanej aplikacji — to integracja głównego wątku.

## Zakres uprawnień

Zmiana nie dotyka zgód, trybów uprawnień ani IPC. `without_secrets` dalej zmienia tylko kopię odpowiedzi zapisywaną w
`Event::Answered`; agent dostaje to, co wpisano. Jedyna zmiana dostępu to zawężenie `ade.log` do `0600` (Unix).

## Ograniczenia

1. Redakcja rozpoznaje wzorce, nie entropię: sekret bez znanego prefiksu, poza polem o nazwie sekretu i poza adresem
   zostanie (np. samo hasło w zdaniu). Losowych ciągów nie zgaduje, żeby nie niszczyć SHA i identyfikatorów.
2. Wartość bez cudzysłowu kończy się na białym znaku, `&`, `"` lub `'`: z hasła ze spacją znika tylko pierwsze słowo, a
   przyległy `,` lub `)` znika razem z wartością.
3. Fałszywe trafienia w prozie: `Unexpected token: }` traci `}`, `--password is required` traci `is`,
   `token: String` traci `String`. Wybrano utratę słowa zamiast wycieku.
4. Zagnieżdżony JSON w napisie JSON: wartość kończy się na pierwszym cudzysłowie, więc reszta sekretu zawierającego
   cudzysłów zostanie.
5. Terminal, z którego uruchomiono okno, nadal dostaje stderr bez redakcji (jak dotąd); redagowany jest plik.
6. Oczyszczenie starego logu dzieje się przy starcie `capture` w wątku logu; `ade.log` niebędący UTF-8 jest pomijany
   (ogon i tak go nie pokazuje). Uprawnień `0600` nie ustawia się na Windows ani na `ade.log.1` sprzed zmiany.
7. `Lines` ukrywa klucz PEM tylko wtedy, gdy linia `BEGIN … PRIVATE KEY` przyszła w tym samym strumieniu.
8. `without_secrets`: `$ref` tylko lokalny (`#/…`), bez `patternProperties`, `if/then/else` i `dependentSchemas`;
   sesje `agent serve` (`Agent::Attach`) zapisują odpowiedź po stronie serwera CLI i tej funkcji nie używają.
9. Ścieżki z nazwą użytkownika (`/Users/<nazwa>/…`) zostają w logu: są potrzebne do diagnozy i `triage_prompt` podaje
   ścieżkę logu agentowi. Zmienne środowiska nie są nigdzie zapisywane przez ten kod.
10. Zrzuty ekranu i raporty poza `ade-core` nie są objęte; wołający musi przepuścić tekst przez `log::redact`.
