#!/bin/bash
# Przygotowuje prywatne, izolowane dane wzorca T3 Code Nightly 6517 NA STUDIO.
# Uruchom: ssh studio bash -s < setup.sh   (tylko tworzy nowe pliki w reference-data)
set -euo pipefail
d=/tmp/ade-t3-6517.S7fUck
base=$d/reference-data
h=$base/home
[ "$(uname -s)" = Darwin ] || { echo "tylko Studio" >&2; exit 1; }

mkdir -p "$h/tmp" "$h/bin" "$h/.t3/userdata" "$h/Library/Application Support/t3code-v2" \
  "$base/tools" "$base/logs" "$base/shots" "$base/workspace"

# Test git: tożsamość tylko w prywatnym HOME, nigdy w globalnym ~/.gitconfig użytkownika.
cat > "$h/.gitconfig" <<'CFG'
[user]
	name = Reference Fixture
	email = fixture@example.invalid
[init]
	defaultBranch = main
[commit]
	gpgsign = false
CFG

# Atrapa `agy` (Antigravity CLI): T3 uruchamia ją jako agenta ACP. Nazwa pliku musi brzmieć agy.
# Tylko ten wariant T3 6517 łączy wybór wielokrotny z własnym tekstem w jednym pytaniu.
mkdir -p "$base/bin-agy"
cat > "$base/bin-agy/agy" <<WRAP
#!/bin/sh
for arg in "\$@"; do
  [ "\$arg" = usage ] && { echo 'Error: unexpected argument "usage".' >&2; exit 1; }
done
[ "\$1" = --version ] && { echo 1.5.12; exit 0; }
[ "\$1" = acp ] && [ "\$2" = --help ] && { echo "usage: agy acp"; exit 0; }
export REF_AGENT_LOG="$base/logs/agent.jsonl"
export REF_AGENT_GATE="$base/logs/stream.hold"
export REF_FLAVOR=antigravity
exec /opt/homebrew/bin/node "$base/tools/acp-agent.mjs"
WRAP
chmod 755 "$base/bin-agy/agy"

# Dostawca syntetyczny. Inni dostawcy nie są w PATH, więc nie dotykają żadnych kont.
# Klucz jest atrapą i trafia tylko do lokalnej atrapy agy.
cat > "$h/.t3/userdata/settings.json" <<JSON
{
  "providerInstances": {
    "antigravity": {
      "driver": "antigravity",
      "enabled": true,
      "config": {
        "enabled": true,
        "authMethod": "gemini-api-key",
        "apiKey": "synthetic-not-a-real-key",
        "binaryPath": "$base/bin-agy/agy"
      }
    }
  }
}
JSON

cat > "$h/.t3/userdata/client-settings.json" <<JSON
{"onboardingCompletedAt":"2026-12-20T00:00:00.000Z","language":"en","githubStarPromptDismissed":true}
JSON

# Testowe repozytorium. Agent edytuje tu prawdziwe pliki, a diff T3 pochodzi z gita.
repo=$base/workspace/colours-demo
if [ ! -d "$repo/.git" ]; then
  mkdir -p "$repo/src"
  cd "$repo"
  git init -q
  cat > package.json <<'J'
{ "name": "colours-demo", "version": "0.0.1", "private": true, "type": "module" }
J
  cat > README.md <<'M'
# colours-demo

A throwaway fixture for the 6517 reference scenarios. Synthetic data only.
M
  cat > src/palette.ts <<'T'
export type Colour = { name: string; hue: number };

export const palette: Colour[] = [
  { name: "Red", hue: 0 },
  { name: "Green", hue: 120 },
  { name: "Blue", hue: 240 },
];
T
  cat > src/palette.test.ts <<'T'
import { palette } from "./palette";
console.assert(palette.length === 3, "three colours");
T
  HOME=$h GIT_CONFIG_GLOBAL=$h/.gitconfig git add -A
  HOME=$h GIT_CONFIG_GLOBAL=$h/.gitconfig git commit -q -m "fixture: initial palette"
fi
echo "ok $base"
