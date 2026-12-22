#!/usr/bin/env bash
# Coupure de courant pendant une sauvegarde du coffre (plan de tests adversariaux, lot 2).
#
# À lancer sur l'hôte Proxmox. À chaque tour : démarre la VM, lance l'exemple `power_cut write`
# dans la VM, attend un délai aléatoire, **coupe la VM brutalement** (`qm stop` = arrêt
# électrique, pas un arrêt propre), la redémarre et lance `power_cut check`. Le script
# s'arrête au premier échec.
#
# Préparation (une fois) :
#   - VM de test seulement (jamais une machine avec un vrai coffre), avec un snapshot propre ;
#   - binaire `power_cut` compilé dans la VM : `cargo build --release -p core-vault --example
#     power_cut` (Linux : target/release/examples/power_cut ; Windows : power_cut.exe) ;
#   - connexion SSH par clé de l'hôte Proxmox vers la VM, pour un compte de test.
#
# Variables (aucune valeur par défaut pour la cible, rien en dur) :
#   YOUNJI_LAB_VMID        identifiant Proxmox de la VM (ex. 120)
#   YOUNJI_LAB_SSH         destination SSH (ex. testpwd@192.168.50.20)
#   YOUNJI_LAB_BIN         chemin du binaire power_cut dans la VM
#   YOUNJI_LAB_DIR         dossier de test dans la VM (ex. /tmp/younji-power-cut ou C:/younji-pc)
#   YOUNJI_LAB_SHELL       « sh » (Linux, défaut) ou « powershell » (VM Windows)
#   YOUNJI_LAB_ROUNDS      nombre de tours (défaut 50)
#   YOUNJI_TEST_VAULT_PASSWORD  mot de passe du coffre de test (dédié au lab)
set -euo pipefail

: "${YOUNJI_LAB_VMID:?}" "${YOUNJI_LAB_SSH:?}" "${YOUNJI_LAB_BIN:?}" "${YOUNJI_LAB_DIR:?}"
: "${YOUNJI_TEST_VAULT_PASSWORD:?}"
ROUNDS="${YOUNJI_LAB_ROUNDS:-50}"
SHELL_KIND="${YOUNJI_LAB_SHELL:-sh}"
SSH=(ssh -o BatchMode=yes -o ConnectTimeout=5 "$YOUNJI_LAB_SSH")

# Le mot de passe passe par l'entrée standard de la session SSH, jamais en argument (il serait
# visible dans la liste des processus de l'hôte comme de la VM).
remote() { # remote <write|check>
  if [ "$SHELL_KIND" = powershell ]; then
    printf '%s\n' "$YOUNJI_TEST_VAULT_PASSWORD" | "${SSH[@]}" powershell -NoProfile -Command \
      "\$env:YOUNJI_TEST_VAULT_PASSWORD = [Console]::In.ReadLine(); & '$YOUNJI_LAB_BIN' $1 '$YOUNJI_LAB_DIR'"
  else
    printf '%s\n' "$YOUNJI_TEST_VAULT_PASSWORD" | "${SSH[@]}" \
      "IFS= read -r YOUNJI_TEST_VAULT_PASSWORD; export YOUNJI_TEST_VAULT_PASSWORD; exec '$YOUNJI_LAB_BIN' $1 '$YOUNJI_LAB_DIR'"
  fi
}

wait_ssh() {
  for _ in $(seq 1 60); do
    "${SSH[@]}" true 2>/dev/null && return 0
    sleep 2
  done
  echo "VM injoignable en SSH" >&2
  return 1
}

for round in $(seq 1 "$ROUNDS"); do
  qm status "$YOUNJI_LAB_VMID" | grep -q running || qm start "$YOUNJI_LAB_VMID"
  wait_ssh
  remote write >/dev/null 2>&1 &
  writer=$!
  delay=$((2 + RANDOM % 9))
  sleep "$delay"
  qm stop "$YOUNJI_LAB_VMID" --skiplock 1 >/dev/null # coupure électrique
  wait "$writer" 2>/dev/null || true
  qm start "$YOUNJI_LAB_VMID"
  wait_ssh
  if ! result=$(remote check 2>&1); then
    echo "tour $round (coupure après ${delay} s) : $result" >&2
    exit 1
  fi
  echo "tour $round (coupure après ${delay} s) : $result"
done
echo "OK : $ROUNDS coupures sans perte."
