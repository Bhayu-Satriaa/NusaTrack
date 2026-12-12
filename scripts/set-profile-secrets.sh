#!/usr/bin/env bash
# Isi secret Discord untuk satu profil Hermes, tanpa menampilkan nilainya
# di layar maupun menyimpannya di shell history.
#
# Pakai:
#   bash scripts/set-profile-secrets.sh ~/.hermes/profiles/mahakam/.env
#
# Yang ditanyakan: token bot, channel id free-response, user id yang boleh memakai bot.
# Nilai lama dipakai sebagai default kalau kamu tekan Enter.
set -euo pipefail

TARGET="${1:-$HOME/.hermes/profiles/mahakam/.env}"

[ -f "$TARGET" ] || { echo "file tidak ada: $TARGET"; exit 1; }

ambil() { grep -E "^$1=" "$TARGET" 2>/dev/null | head -1 | cut -d= -f2- || true; }
tulis() {
  local key="$1" val="$2"
  KEY="$key" VAL="$val" python3 - "$TARGET" <<'PY'
import os, sys
path = sys.argv[1]
key, val = os.environ["KEY"], os.environ["VAL"]
lines = open(path, encoding="utf-8").read().splitlines()
found = False
for i, l in enumerate(lines):
    if l.startswith(key + "="):
        lines[i] = f"{key}={val}"; found = True; break
if not found:
    lines.append(f"{key}={val}")
open(path, "w", encoding="utf-8").write("\n".join(lines) + "\n")
PY
}

echo "Target: $TARGET"
echo

CUR_TOK="$(ambil DISCORD_BOT_TOKEN)"
if [ -n "$CUR_TOK" ]; then
  echo "Token bot: sudah terisi (${#CUR_TOK} karakter). Enter = biarkan."
else
  echo "Token bot: belum ada."
fi
read -rsp "  Token bot  : " TOK; echo
[ -n "$TOK" ] && tulis DISCORD_BOT_TOKEN "$TOK"

CUR_CH="$(ambil DISCORD_FREE_RESPONSE_CHANNELS)"
read -rp "  Channel ID (boleh tanpa @mention) [${CUR_CH:-kosong}] : " CH
[ -n "${CH:-}" ] && tulis DISCORD_FREE_RESPONSE_CHANNELS "$CH"

CUR_USR="$(ambil DISCORD_ALLOWED_USERS)"
read -rp "  User ID yang boleh memakai bot [${CUR_USR:-kosong}] : " USR
[ -n "${USR:-}" ] && tulis DISCORD_ALLOWED_USERS "$USR"

chmod 600 "$TARGET"
echo
python3 - "$TARGET" <<'PY'
import sys
path = sys.argv[1]
wajib = ["DISCORD_BOT_TOKEN", "DISCORD_ALLOWED_USERS"]
vals = {}
for l in open(path, encoding="utf-8"):
    l = l.strip()
    if l and not l.startswith("#") and "=" in l:
        k, v = l.split("=", 1)
        vals[k.strip()] = v.strip()
for k in wajib:
    print(f"  {k:30s} {'OK' if vals.get(k) else 'MASIH KOSONG'}")
PY
echo
echo "Selesai. Lanjutkan dengan:  hermes gateway restart && hermes gateway list"
