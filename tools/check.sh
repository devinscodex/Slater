#!/bin/sh
# Enforces the size rules in RULES.md. Fails with a message on the first breach.
cd "$(dirname "$0")/.." || exit 1
fail=0

lines() { find "$1" -name '*.rs' -not -path '*/tests/*' -print0 2>/dev/null | xargs -0 cat 2>/dev/null | wc -l; }
cap() { n=$(lines "crates/$1/src"); [ "$n" -le "$2" ] || { echo "crates/$1: $n lines, cap $2"; fail=1; }; }
cap core 8000
cap app 10000
cap cli 2000

for f in $(find crates -name '*.rs' -not -path '*/tests/*'); do
  n=$(wc -l < "$f")
  [ "$n" -le 600 ] || { echo "$f: $n lines, cap 600"; fail=1; }
done

# Direct dependencies across the workspace (name lines under [dependencies]).
deps=$(cat crates/*/Cargo.toml | awk '/^\[dependencies\]/{d=1;next} /^\[/{d=0} d&&NF&&$1!~/^#/{print $1}' | sort -u | grep -vc '^slater')
[ "$deps" -le 15 ] || { echo "$deps direct dependencies, cap 15"; fail=1; }

grep -n 'git *=' crates/*/Cargo.toml Cargo.toml && { echo "git dependencies are not allowed"; fail=1; }

# Layers: core knows nothing of the app or the CLI.
grep -n 'slater-app\|slater =\|slater-cli' crates/core/Cargo.toml && { echo "core must not depend on app or cli"; fail=1; }
grep -rn 'slater_app\|eframe\|egui' crates/core/src crates/cli/src && { echo "core and cli must not use the app or egui"; fail=1; }

exit $fail
