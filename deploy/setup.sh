#!/usr/bin/env bash
# Interactive setup for this deploy directory:
#   Minecraft EULA consent (every instance this service creates accepts the EULA automatically)
#   .env (created from .env.example, upgraded to the current ABMPT_CONFIG_VERSION)
#   network: published host address, HTTPS or plain HTTP, accepted host names
#   Docker started at boot, ownership and permissions of data/ (the container runs as uid 10001)
#   host users allowed to read or write instances/, jars/ and backups/ without root (POSIX ACLs)
#   starts the service, waits for /healthz, copies the CA certificate, optionally creates tokens
#
# Usage, in the deploy directory:  sudo ./setup.sh
#                                   sudo ./setup.sh upgrade   (after git pull: no questions)
# Safe to re-run: press Enter to keep existing values (also fixes permissions).
# On an existing installation the first question offers "Upgrade": keep every setting, fix
# permissions and rebuild/restart the service. It does not run git pull.
set -euo pipefail

SERVICE_UID=10001
PORT=3307
SERVICE=abmpt
PROJECT=abmpt   # must match `name:` in docker-compose.yml
SCRIPT=$(readlink -f "$0")
cd "$(dirname "$SCRIPT")"

if [ "$(id -u)" -ne 0 ]; then
  echo "setup.sh needs root to set file ownership; re-running with sudo..."
  exec sudo -- bash "$SCRIPT" "$@"
fi

ENV_FILE=.env
ENV_EXAMPLE=.env.example
# .env format version this script writes
CONFIG_VERSION=3
MODE=
case ${1:-} in
  "") ;;
  upgrade) MODE=upgrade ;;
  *) echo "Usage: sudo ./setup.sh [upgrade]" >&2; exit 2 ;;
esac

bold() { printf '\n\033[1m%s\033[0m\n' "$*"; }
ok()   { printf '  \033[32mOK\033[0m  %s\n' "$*"; }
warn() { printf '  \033[33m!!\033[0m  %s\n' "$*"; }
fail() { printf '  \033[31mERROR\033[0m  %s\n' "$*" >&2; exit 1; }

# ask_yes "Question" Y|N  -> exit status 0 for yes
ask_yes() {
  local answer hint="[y/N]"
  [ "$2" = Y ] && hint="[Y/n]"
  read -rp "  $1 $hint " answer
  answer=${answer:-$2}
  [[ $answer =~ ^[Yy] ]]
}

# get_env KEY -> value of KEY in .env (last definition, surrounding quotes removed)
get_env() {
  local v
  v=$(sed -n "s/^$1=//p" "$ENV_FILE" | tail -n 1)
  v=${v%\"}; v=${v#\"}
  printf '%s' "$v"
}

# set_env KEY VALUE: replaces KEY in .env, or appends it
set_env() {
  local esc
  if grep -q "^$1=" "$ENV_FILE"; then
    esc=$(printf '%s' "$2" | sed 's/[\\|&]/\\&/g')
    sed -i "s|^$1=.*|$1=$esc|" "$ENV_FILE"
  else
    printf '%s=%s\n' "$1" "$2" >> "$ENV_FILE"
  fi
}

lan_ips() {
  hostname -I 2>/dev/null | tr ' ' '\n' | grep -E '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$' || true
}

compose() { docker compose "$@"; }

command -v docker >/dev/null || fail "docker not found. Install Docker Engine with the Compose plugin first."
docker compose version >/dev/null 2>&1 || fail "The docker compose plugin is not installed."
[ -f "$ENV_EXAMPLE" ] || fail "$ENV_EXAMPLE not found. Run this script from the deploy directory of the project."
[ -f ../Dockerfile ] || fail "../Dockerfile not found. Run this script from the deploy directory of the project."
mkdir -p data

# ---- .env: create it, or upgrade it to CONFIG_VERSION -----------------------
# A release that adds or renames settings raises CONFIG_VERSION and adds a step below that
# edits existing files in place.
if [ -d "$ENV_FILE" ]; then
  fail "$ENV_FILE is a directory. Remove it and run again."
fi
if [ ! -f "$ENV_FILE" ]; then
  install -m 644 "$ENV_EXAMPLE" "$ENV_FILE"
  ok "Created $ENV_FILE from $ENV_EXAMPLE"
fi
config_version=$(get_env ABMPT_CONFIG_VERSION | tr -d '[:space:]')
if [ -z "$config_version" ]; then
  sed -i '1i # Format version of this file; setup.sh upgrades older files. Do not change it by hand.\nABMPT_CONFIG_VERSION=1\n' "$ENV_FILE"
  config_version=1
  ok "Added ABMPT_CONFIG_VERSION=1 to $ENV_FILE"
fi
[[ $config_version =~ ^[0-9]+$ ]] || fail "ABMPT_CONFIG_VERSION in $ENV_FILE is '$config_version', not a number."
if [ "$config_version" -gt "$CONFIG_VERSION" ]; then
  fail "$ENV_FILE is format version $config_version, newer than this setup.sh supports ($CONFIG_VERSION). Run git pull first."
fi
while [ "$config_version" -lt "$CONFIG_VERSION" ]; do
  case $config_version in
    1) set_env ABMPT_TLS on ;;   # version 2: optional plain HTTP mode, existing installs keep TLS
    2) set_env ABMPT_HOST_READERS ""; set_env ABMPT_HOST_WRITERS "" ;;   # version 3: host access
    *) fail "No upgrade step from ABMPT_CONFIG_VERSION=$config_version." ;;
  esac
  config_version=$((config_version + 1))
  set_env ABMPT_CONFIG_VERSION "$config_version"
  ok "Upgraded $ENV_FILE to format version $config_version"
done

tls_on() { [ "$(get_env ABMPT_TLS)" != off ]; }

# installed -> exit status 0 when EULA consent and network settings are in place
installed() {
  [ "$(get_env ABMPT_EULA_ACCEPTED)" = true ] && [ -n "$(get_env ABMPT_TLS_SANS)" ] && [ -d data/tls ]
}

# ---- Upgrade or setup --------------------------------------------------------
if installed; then
  if [ -z "$MODE" ]; then
    bold "Existing installation found"
    echo "  Bind address: $(get_env ABMPT_BIND_IP)"
    echo "  Protocol:     $(tls_on && echo 'HTTPS (self-signed CA)' || echo 'plain HTTP (unencrypted)')"
    echo "  Host names:   $(get_env ABMPT_TLS_SANS)"
    echo "  EULA:         accepted $(get_env ABMPT_EULA_ACCEPTED_AT)"
    echo "  Host readers: $(get_env ABMPT_HOST_READERS | sed 's/^$/(none)/')"
    echo "  Host writers: $(get_env ABMPT_HOST_WRITERS | sed 's/^$/(none)/')"
    cat <<'EOF'

    1) Upgrade  Keep all settings, fix permissions, rebuild and restart the service
                (run git pull yourself first; this script does not)
                Running servers are saved and stopped first; autostart instances boot again
    2) Setup    Review or change settings, and create tokens
EOF
    while [ -z "$MODE" ]; do
      read -rp "  Choose [1]: " choice
      case ${choice:-1} in
        1) MODE=upgrade ;;
        2) MODE=setup ;;
        *) warn "Enter 1 or 2." ;;
      esac
    done
  fi
elif [ "$MODE" = upgrade ]; then
  fail "Not installed yet (EULA not accepted or network not set up), nothing to upgrade. Run sudo ./setup.sh without arguments."
else
  MODE=setup
fi

if [ "$MODE" = setup ]; then
# ---- 1. Minecraft EULA -------------------------------------------------------
bold "1/5  Minecraft EULA"
if [ "$(get_env ABMPT_EULA_ACCEPTED)" = true ]; then
  ok "EULA accepted $(get_env ABMPT_EULA_ACCEPTED_AT)"
else
  cat <<'EOF'
  This service lets AI agents create and start Minecraft (Paper/Folia) servers.
  Every server instance it creates AUTOMATICALLY ACCEPTS the
  Minecraft End User License Agreement (EULA):

      https://aka.ms/MinecraftEULA

  You will not be asked again when an agent creates an instance. By continuing you
  confirm that you have read and agree to the Minecraft EULA, and that this program
  accepts it on your behalf for every instance it creates.
EOF
  echo
  read -rp "  Type yes to agree: " answer
  [ "$answer" = yes ] || fail "EULA not accepted; setup aborted."
  set_env ABMPT_EULA_ACCEPTED true
  set_env ABMPT_EULA_ACCEPTED_AT "$(date -u +%Y-%m-%dT%H:%M:%SZ)/${SUDO_USER:-root}@$(hostname)"
  ok "Consent recorded in $ENV_FILE"
fi

# ---- 2. Network ---------------------------------------------------------------
bold "2/5  Network"
mapfile -t ips < <(lan_ips)
default_ip=${ips[0]:-}
cat <<EOF
  Host address to publish the MCP port $PORT and the game ports 65000-65100 on.
  Note: ports published by Docker bypass ufw/firewalld; prefer the LAN IP over 0.0.0.0.
  IP addresses of this host: ${ips[*]:-(none detected)}
EOF
cur_bind=$(get_env ABMPT_BIND_IP)
[ "$cur_bind" = 0.0.0.0 ] && [ -n "$default_ip" ] && cur_bind=$default_ip
while true; do
  read -rp "  Bind address [${cur_bind:-0.0.0.0}]: " bind
  bind=${bind:-${cur_bind:-0.0.0.0}}
  if [[ ! $bind =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    warn "Enter an IPv4 address, e.g. 192.168.75.206 or 0.0.0.0."
  elif [ "$bind" != 0.0.0.0 ] && ! printf '%s\n' "${ips[@]}" | grep -qx "$bind"; then
    warn "$bind is not an IP address of this host."
    ask_yes "Use it anyway?" N && break
  else
    break
  fi
done
set_env ABMPT_BIND_IP "$bind"
ok "Bind address: $bind"

echo
cat <<'EOF'
  Protocol:
    HTTPS (recommended): the service creates its own CA; every AI client machine must
                         install and trust ca.crt.
    Plain HTTP: no certificates, but tokens, uploaded jars and config file contents
                (including passwords written by the AI) travel unencrypted; anyone on the
                network can capture a token and take control of the servers.
EOF
if ask_yes "Use HTTPS?" "$(tls_on && echo Y || echo N)"; then
  set_env ABMPT_TLS on
  ok "Protocol: HTTPS (self-signed CA)"
elif ask_yes "Really use unencrypted plain HTTP? Only on a trusted development network." N; then
  set_env ABMPT_TLS off
  warn "Protocol: plain HTTP (unencrypted)"
else
  set_env ABMPT_TLS on
  ok "Protocol: HTTPS (self-signed CA)"
fi

echo
cat <<'EOF'
  Host names: every IP address or host name AI clients use to connect, comma separated.
  Connections using any other name are rejected (with HTTPS these are also the certificate
  names). localhost and 127.0.0.1 are added automatically.
EOF
cur_sans=$(get_env ABMPT_TLS_SANS)
if [ "$cur_sans" = "localhost,127.0.0.1" ] || [ -z "$cur_sans" ]; then
  suggest=$bind
  [ "$suggest" = 0.0.0.0 ] && suggest=$default_ip
  cur_sans=${suggest:+$suggest,}localhost,127.0.0.1
fi
read -rp "  Host names [$cur_sans]: " sans
sans=${sans:-$cur_sans}
sans=$(printf '%s' "$sans" | tr -d ' ')
for must in localhost 127.0.0.1; do
  printf '%s' ",$sans," | grep -q ",$must," || sans="$sans,$must"
done
set_env ABMPT_TLS_SANS "$sans"
if tls_on; then
  ok "Host names: $sans (if changed, the server certificate is re-issued at next start; the CA stays)"
else
  ok "Host names: $sans"
fi

# ---- 3. Docker at boot ---------------------------------------------------------
bold "3/5  Start at boot"
if command -v systemctl >/dev/null && systemctl list-unit-files docker.service >/dev/null 2>&1; then
  if systemctl is-enabled --quiet docker; then
    ok "Docker starts at boot; the container (restart: always) starts with it"
  elif ask_yes "Docker does not start at boot. Enable it now?" Y; then
    systemctl enable docker >/dev/null 2>&1
    ok "Ran systemctl enable docker"
  else
    warn "The service will not come back after a host reboot"
  fi
else
  warn "No systemd docker.service found; make sure Docker starts at boot yourself"
fi
fi # MODE=setup

# ---- 4. Host access ----------------------------------------------------------
# Host users listed here get POSIX ACL entries on data/instances, data/jars and data/backups,
# so they can open those folders without root. data/ itself only gets traverse (x) for them:
# they cannot list it or read tokens.json, tls/, meta/, uploads/ or audit/.

# clean_users "a, b,,c" -> "a,b,c" (spaces and empty items removed)
clean_users() { printf '%s' "$1" | tr -d '[:space:]' | tr -s ',' | sed 's/^,//; s/,$//'; }

# host_login_users: regular host accounts that can log in (UID_MIN..UID_MAX, a real shell)
host_login_users() {
  local min max
  min=$(awk '$1 == "UID_MIN" {print $2}' /etc/login.defs 2>/dev/null); min=${min:-1000}
  max=$(awk '$1 == "UID_MAX" {print $2}' /etc/login.defs 2>/dev/null); max=${max:-60000}
  getent passwd | awk -F: -v min="$min" -v max="$max" -v svc="$SERVICE_UID" \
    '$3 >= min && $3 <= max && $3 != svc && $7 !~ /(nologin|false|sync)$/ {print $1}' | sort -u
}

# check_host_user NAME -> exit status 0 when NAME may be granted access (warns otherwise)
check_host_user() {
  if ! id -u "$1" >/dev/null 2>&1; then
    warn "No host user named '$1'."
    return 1
  elif [ "$(id -u "$1")" = 0 ]; then
    warn "root already has full access; leave it out."
    return 1
  fi
}

# ask_users KEY "Title": checkbox list of host users, saved comma separated into .env.
# Numbers toggle users, * selects all listed, - clears, other words add those user names.
ask_users() {
  local -a names=()
  local -A sel=()
  local -a toks=()
  local u i line tok
  for u in $(host_login_users) $(clean_users "$(get_env "$1")" | tr ',' ' '); do
    [[ " ${names[*]} " == *" $u "* ]] || names+=("$u")
  done
  for u in $(clean_users "$(get_env "$1")" | tr ',' ' '); do sel[$u]=1; done
  while true; do
    echo "  $2:"
    if [ ${#names[@]} -eq 0 ]; then
      echo "    (no login users found on this host; type user names)"
    fi
    for i in "${!names[@]}"; do
      printf '    %2d) [%s] %s\n' $((i + 1)) "$([ -n "${sel[${names[$i]}]:-}" ] && echo '*' || echo ' ')" "${names[$i]}"
    done
    read -rp "  Numbers to toggle, * = all, - = none, or user names to add (Enter = done): " line || line=
    [ -z "$line" ] && break
    # read -a splits without pathname expansion, so a bare * stays literal
    IFS=', ' read -ra toks <<< "$line"
    for tok in "${toks[@]}"; do
      if [ "$tok" = '*' ]; then
        for u in "${names[@]}"; do sel[$u]=1; done
      elif [ "$tok" = - ]; then
        sel=()
      elif [[ $tok =~ ^[0-9]+$ ]]; then
        if [ "$tok" -ge 1 ] && [ "$tok" -le ${#names[@]} ]; then
          u=${names[$((tok - 1))]}
          if [ -n "${sel[$u]:-}" ]; then unset "sel[$u]"; else sel[$u]=1; fi
        else
          warn "No entry $tok."
        fi
      elif check_host_user "$tok"; then
        [[ " ${names[*]} " == *" $tok "* ]] || names+=("$tok")
        sel[$tok]=1
      fi
    done
  done
  local list=
  for u in "${names[@]}"; do
    if [ -n "${sel[$u]:-}" ]; then
      check_host_user "$u" || continue
      list=${list:+$list,}$u
    fi
  done
  set_env "$1" "$list"
  ok "$2: ${list:-(none)}"
}

if [ "$MODE" = setup ]; then
  bold "4/5  Host access"
  cat <<'EOF'
  data/ is readable only by the container user. Host users listed here can open
  data/instances, data/jars and data/backups without root (other files in data/ stay private).
    Readers: browse and copy files.
    Writers: also change, add and delete files. This bypasses the service's locks and audit
             log: editing a running server's files can be overwritten or corrupt its world.
  Both can read every secret in those folders in clear text: rcon.password in
  server.properties, and passwords in plugin configs.
  Pick users from the list ([*] = selected) or type other host user names.
  A user in both lists is a writer.
EOF
  ask_users ABMPT_HOST_READERS "Readers"
  ask_users ABMPT_HOST_WRITERS "Writers"
fi

# ---- 5. Ownership and permissions ------------------------------------------
if [ "$MODE" = setup ]; then
  bold "5/5  Ownership and permissions (container user uid $SERVICE_UID)"
else
  bold "Ownership and permissions (container user uid $SERVICE_UID)"
fi
SHARED_DIRS=(data/instances data/jars data/backups)
mkdir -p "${SHARED_DIRS[@]}"
chown -R "$SERVICE_UID:$SERVICE_UID" data
chmod 700 data
# Host users granted access below can traverse data/; everything except the shared folders
# must then stay closed on its own (the service also re-applies this to its folders at start).
find data -mindepth 1 -maxdepth 1 ! -name instances ! -name jars ! -name backups   -exec chmod go-rwx {} +
chmod 644 "$ENV_FILE"
ok "data/ owned by uid $SERVICE_UID (mode 700), $ENV_FILE mode 644 (no secrets)"

writers=$(clean_users "$(get_env ABMPT_HOST_WRITERS)")
readers=
for u in $(clean_users "$(get_env ABMPT_HOST_READERS)" | tr ',' ' '); do
  printf '%s' ",$writers," | grep -q ",$u," || readers=${readers:+$readers,}$u
done
if [ -z "$readers$writers" ]; then
  if command -v setfacl >/dev/null; then
    # Drop entries left by an earlier setup that granted access.
    setfacl -b data
    setfacl -R -b "${SHARED_DIRS[@]}"
  fi
  ok "Host access: root only"
else
  command -v setfacl >/dev/null \
    || fail "setfacl not found. Install the acl package (Debian/Ubuntu: apt install acl; Fedora/RHEL: dnf install acl) and run again."
  traverse=() access=("u:$SERVICE_UID:rwX") defaults=("d:u:$SERVICE_UID:rwx")
  for u in ${readers//,/ }; do
    id -u "$u" >/dev/null 2>&1 || { warn "Host user '$u' no longer exists; skipped"; continue; }
    traverse+=("u:$u:x"); access+=("u:$u:rX"); defaults+=("d:u:$u:r-x")
  done
  for u in ${writers//,/ }; do
    id -u "$u" >/dev/null 2>&1 || { warn "Host user '$u' no longer exists; skipped"; continue; }
    traverse+=("u:$u:x"); access+=("u:$u:rwX"); defaults+=("d:u:$u:rwx")
  done
  join() { local IFS=,; printf '%s' "$*"; }
  # Rebuild from scratch, so users removed from the lists lose access.
  setfacl -b data
  setfacl -R -b "${SHARED_DIRS[@]}"
  if [ ${#traverse[@]} -gt 0 ]; then
    setfacl -m "$(join "${traverse[@]}")" data \
      || fail "setfacl failed on data/. The file system may not support ACLs."
    setfacl -R -m "$(join "${access[@]}")" "${SHARED_DIRS[@]}"
    # Default entries: files created later (by the servers or by a writer) inherit them. The
    # service uid is included so files a writer creates stay usable by the service.
    find "${SHARED_DIRS[@]}" -type d -exec setfacl -m "$(join "${defaults[@]}")" {} +
  fi
  ok "Host access: readers ${readers:-(none)}; writers ${writers:-(none)} (instances/, jars/, backups/)"
fi

# ---- Start -----------------------------------------------------------------
health_host=$(get_env ABMPT_BIND_IP)
[ "$health_host" = 0.0.0.0 ] && health_host=127.0.0.1
scheme=https
tls_on || scheme=http
health() {
  if tls_on && command -v curl >/dev/null; then
    [ -s data/tls/ca.crt ] || return 1
    curl -fsS --cacert data/tls/ca.crt --resolve "localhost:$PORT:$health_host" \
      "https://localhost:$PORT/healthz" 2>/dev/null | grep -q ok
  elif command -v curl >/dev/null; then
    curl -fsS -H "Host: localhost" "http://$health_host:$PORT/healthz" 2>/dev/null | grep -q ok
  else
    (exec 3<>"/dev/tcp/$health_host/$PORT") 2>/dev/null
  fi
}

# migrate_project: installs before the compose file set `name: abmpt` belong to the Compose
# project "deploy" (the directory name). Their container keeps the fixed name abmpt, so the
# renamed project cannot create its own until the old one is gone. Stop it gracefully (every
# server saves and shuts down; data/ is a bind mount and is kept) and remove it.
migrate_project() {
  local project dir
  project=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$SERVICE" 2>/dev/null) || return 0
  if [ -z "$project" ] || [ "$project" = "$PROJECT" ]; then return 0; fi
  dir=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$SERVICE" 2>/dev/null || true)
  if [ "$(readlink -f "${dir:-/nonexistent}" 2>/dev/null)" != "$(pwd -P)" ]; then
    fail "A container named $SERVICE from another Compose project ('$project' in ${dir:-unknown}) exists. Remove or rename it, then run again."
  fi
  echo "  Moving the service from Compose project '$project' to '$PROJECT':"
  echo "  stopping the old container (servers save and stop; this can take a few minutes)..."
  docker stop -t 180 "$SERVICE" >/dev/null
  docker rm "$SERVICE" >/dev/null
  ok "Old container removed (data/ is untouched)"
  # The old project's default network is removed only when nothing else uses it.
  docker network rm "${project}_default" >/dev/null 2>&1 || true
}

echo
if [ "$MODE" = setup ] && ! ask_yes "Start (or restart) the service now?" Y; then
  echo
  echo "  Later, run: sudo ./setup.sh upgrade"
  exit 0
fi
migrate_project
compose up -d --build --force-recreate
printf '  Waiting for %s://%s:%s/healthz ' "$scheme" "$health_host" "$PORT"
healthy=
for _ in $(seq 1 45); do
  if health; then
    healthy=1
    break
  fi
  printf '.'
  sleep 2
done
echo
if [ -z "$healthy" ]; then
  warn "The service did not become ready within 90 seconds. Recent log:"
  compose logs --tail=40 "$SERVICE"
  exit 1
fi
ok "Service is up"
if tls_on; then
  install -m 644 data/tls/ca.crt ca.crt
  ok "CA certificate copied to $PWD/ca.crt (public; give it to the AI clients)"
else
  rm -f ca.crt
  warn "Plain HTTP: tokens and file contents are unencrypted; use only on a trusted development network"
fi
[ "$MODE" = setup ] || exit 0

# ---- Tokens ------------------------------------------------------------------
bold "AI token"
cat <<'EOF'
  One token per AI agent; all have the same permissions and each can be revoked on its own.
  The token is shown only once, together with a ready-to-paste MCP client entry. Save it on
  the agent's machine (in its MCP config or the ABMPT_TOKEN environment variable). Do not
  paste it into a chat or commit it to git.
EOF
# mcp_url: the URL AI clients use. The host must be one of ABMPT_TLS_SANS (other Host headers
# are refused), so take the first name that is not localhost; fall back to the bind address.
mcp_url() {
  local h=
  for h in $(clean_users "$(get_env ABMPT_TLS_SANS)" | tr ',' ' '); do
    case $h in localhost|127.0.0.1|::1) h= ;; *) break ;; esac
  done
  if [ -z "$h" ]; then
    h=$(get_env ABMPT_BIND_IP)
    case $h in ''|0.0.0.0) h=localhost ;; esac
  fi
  printf '%s://%s:%s/mcp' "$scheme" "$h" "$PORT"
}

# mcp_entry TOKEN: ready-to-paste MCP server entry
mcp_entry() {
  cat <<EOF
"abmpt": {
  "type": "http",
  "url": "$(mcp_url)",
  "headers": {
    "Authorization": "Bearer $1"
  }
}
EOF
}

existing=$(compose exec -T "$SERVICE" abmpt token list 2>/dev/null || true)
if [ -n "$existing" ]; then
  echo
  echo "  Existing tokens:"
  printf '%s\n' "$existing" | sed 's/^/    /'
fi
echo
while ask_yes "Create a token for an AI agent now?" "$([ -z "$existing" ] && echo Y || echo N)"; do
  read -rp "  Name (e.g. claude, codex, gemini): " name
  if [[ ! $name =~ ^[a-z0-9][a-z0-9_-]{0,31}$ ]]; then
    warn "Use only a-z, 0-9, '_' and '-', at most 32 characters."
    continue
  fi
  if token=$(compose exec -T "$SERVICE" abmpt token create "$name" 2>/dev/null); then
    echo
    echo "  Token for $name (shown only once):"
    echo
    echo "      $token"
    echo
    echo "  MCP client entry (e.g. under \"mcpServers\" in Claude Code's .mcp.json):"
    echo
    mcp_entry "$token" | sed 's/^/    /'
    echo
    echo "  A file holding this entry contains the token: keep it out of git."
    tls_on && echo "  The client machine must trust ca.crt (see Next steps below)."
    echo
    unset token
    read -rp "  Press Enter once you have saved it... " _
  else
    warn "Failed (the name may already exist; to replace it, first run docker exec $SERVICE abmpt token revoke $name)."
  fi
  existing=1
  echo
done

server=${health_host/127.0.0.1/$(hostname)}
echo
echo "  Next steps:"
if tls_on; then
  echo "    - On every AI client machine, fetch the CA certificate and trust it:"
  echo "        scp ${SUDO_USER:-user}@${server}:$PWD/ca.crt ."
else
  echo "    - AI clients connect to: $(mcp_url) (or another of the host names above)"
fi
echo "    - Configure the AI clients: ../docs/CLIENT-SETUP.md"
echo "    - Add or revoke tokens later: docker exec $SERVICE abmpt token create|revoke <name>"
echo "    - Manage instances in a terminal UI: docker exec -it $SERVICE abmpt tui"
