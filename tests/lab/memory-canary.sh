#!/usr/bin/env bash
# Recherche d'un secret « canari » dans la mémoire de Younji après verrouillage (plan de tests
# adversariaux, lot 3). Linux, dans la VM `younji-desktop`. Voir ENVIRONNEMENT_DE_TEST.md §8.
#
# Les canaris sont des valeurs uniques, choisies pour ce test (jamais un vrai mot de passe),
# lues sur l'entrée standard, une par ligne (fin : ligne vide ou Ctrl+D). Ils ne passent ni en
# argument ni dans l'historique du shell.
#
# Le script fait un vidage mémoire (gcore) du processus Younji et de ses processus WebView,
# compte les occurrences de chaque canari en UTF-8 et en UTF-16LE, puis efface les vidages.
# Prérequis : gdb (gcore), python3, et le droit de s'attacher aux processus (sudo, ou
# kernel.yama.ptrace_scope = 0 pendant le test).
set -euo pipefail

pids=$(pgrep -x younji || true)
[ -n "$pids" ] || {
  echo "Younji n'est pas lancé." >&2
  exit 2
}
# Processus WebView (WebKitGTK) lancés par Younji, à toute profondeur (avec le bac à sable
# bubblewrap, WebKitWebProcess est un petit-enfant).
queue=$pids
while [ -n "$queue" ]; do
  next=""
  for pid in $queue; do
    next="$next $(pgrep -P "$pid" || true)"
  done
  queue=$(echo $next)
  pids="$pids $queue"
done

canaries=()
echo "Canaris (un par ligne, ligne vide pour finir) :" >&2
while IFS= read -r -s line && [ -n "$line" ]; do
  canaries+=("$line")
done
[ "${#canaries[@]}" -gt 0 ] || {
  echo "Aucun canari." >&2
  exit 2
}

work=$(mktemp -d)
chmod 700 "$work"
trap 'find "$work" -type f -exec shred -u {} + 2>/dev/null; rm -rf "$work"' EXIT
(umask 077 && printf '%s\n' "${canaries[@]}" >"$work/canaries")

found=0
for pid in $pids; do
  name=$(tr -d '\0' <"/proc/$pid/comm" 2>/dev/null || echo "?")
  if ! gcore -o "$work/core" "$pid" >/dev/null 2>&1; then
    echo "pid $pid ($name) : vidage impossible (droits ?)" >&2
    continue
  fi
  # Recherche en Python (fichier de canaris en 0600 dans un dossier 0700) : les canaris ne
  # passent jamais en argument d'un processus. Seul le numéro du canari est affiché.
  n=$(python3 -I - "$work/canaries" "$work/core.$pid" "$pid" "$name" <<'PY'
import mmap, sys
canaries = open(sys.argv[1], encoding="utf-8").read().split("\n")[:-1]
total = 0
with open(sys.argv[2], "rb") as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as m:
    for i, c in enumerate(canaries, 1):
        counts = []
        for enc in ("utf-8", "utf-16-le"):
            needle, n, pos = c.encode(enc), 0, m.find(c.encode(enc))
            while pos != -1:
                n, pos = n + 1, m.find(needle, pos + 1)
            counts.append(n)
            total += n
        print(f"pid {sys.argv[3]} ({sys.argv[4]}) : canari n°{i} : UTF-8 {counts[0]}, UTF-16 {counts[1]}", file=sys.stderr)
print(total)
PY
)
  found=$((found + n))
  shred -u "$work/core.$pid"
done

if [ "$found" -gt 0 ]; then
  echo "TROUVÉ : au moins un canari est encore en mémoire après verrouillage."
  exit 1
fi
echo "OK : aucun canari trouvé."
