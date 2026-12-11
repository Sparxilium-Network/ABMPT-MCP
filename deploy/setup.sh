#!/usr/bin/env bash
# Interactive setup for this deploy directory:
#   Minecraft EULA consent (every instance this service creates accepts the EULA automatically)
#   .env (created from .env.example, upgraded to the current ABMPT_CONFIG_VERSION)
#   network: published host address, HTTPS or plain HTTP, accepted host names
#   Docker started at boot, ownership and permissions of data/ (the container runs as uid 10001)
#   host users allowed to read or write instances/, jars/ and backups/ without root (POSIX ACLs)
#   desktop GUI access over SSH: admin keys picked from the host's authorized_keys (off by default)
#   starts the service, waits for /healthz, copies the CA certificate, optionally creates tokens
#
# Usage, in the deploy directory:  sudo ./setup.sh
#                                   sudo ./setup.sh upgrade   (after git pull: no questions)
# Safe to re-run: existing values are offered as defaults (also fixes permissions).
# On an existing installation the first question offers "Upgrade": keep every setting, fix
# permissions and rebuild/restart the service. It does not run git pull.
#
# In a terminal the prompts use gum (arrow keys, Space to tick, Enter to confirm, Ctrl+C to
# cancel), installed on first run when missing: from the system's repositories, else (asked)
# Charm's APT repository or the SHA-256 pinned GitHub release. With ABMPT_SETUP_PLAIN=1, when
# gum cannot be installed, or without a terminal: plain text prompts.
set -euo pipefail

SERVICE_UID=10001
DEFAULT_MCP_PORT=3301   # ABMPT_MCP_PORT in .env; PORT is set from it after .env is read
DEFAULT_SSH_PORT=3302   # ABMPT_SSH_PORT
GAME_PORTS=65000-65100  # published 1:1 by docker-compose.yml
SERVICE=abmpt
PROJECT=abmpt   # must match `name:` in docker-compose.yml
SSH_KEYS=data/ssh/admin_keys
SCRIPT=$(readlink -f "$0")
cd "$(dirname "$SCRIPT")"

if [ "$(id -u)" -ne 0 ]; then
  echo "setup.sh needs root to set file ownership; re-running with sudo..."
  exec sudo -- bash "$SCRIPT" "$@"
fi

ENV_FILE=.env
ENV_EXAMPLE=.env.example
# .env format version this script writes
CONFIG_VERSION=5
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

# ---- Screens: gum or plain text ---------------------------------------------------
# gum (https://github.com/charmbracelet/gum) draws the prompts in place, git-status style:
# arrow keys move, Space/x ticks, Enter confirms, Ctrl+C cancels. Installed on first run.
GUM_VERSION=2.0.2   # GitHub release used when no APT package is wanted
GUM_SHA256_x86_64=d842e06d93dbed90af48cb8dd10698db6f22e331fc40346bb37bbc753109edc2
GUM_SHA256_arm64=8ebf8b54ec1e8c81f2bb58b59ff9b70998186a4d11375f0cf357b80e0ccfa1d5

# apt_quiet ARGS...: apt-get without prompts or progress output
apt_quiet() { DEBIAN_FRONTEND=noninteractive apt-get -qq "$@" >/dev/null 2>&1; }

# gum_from_github: install the pinned gum release to /usr/local/bin after checking its SHA-256
gum_from_github() {
  local arch sum tmp name
  case $(uname -m) in
    x86_64|amd64) arch=x86_64; sum=$GUM_SHA256_x86_64 ;;
    aarch64|arm64) arch=arm64; sum=$GUM_SHA256_arm64 ;;
    *) warn "No pinned gum build for $(uname -m)."; return 1 ;;
  esac
  command -v curl >/dev/null || { warn "curl is needed to download gum."; return 1; }
  name=gum_${GUM_VERSION}_Linux_$arch
  tmp=$(mktemp -d)
  echo "  downloading $name.tar.gz from github.com/charmbracelet/gum ..."
  if curl -fsSL --proto '=https' -o "$tmp/gum.tar.gz" \
       "https://github.com/charmbracelet/gum/releases/download/v$GUM_VERSION/$name.tar.gz" \
     && printf '%s  %s\n' "$sum" "$tmp/gum.tar.gz" | sha256sum -c --quiet - \
     && tar -xzf "$tmp/gum.tar.gz" -C "$tmp" "$name/gum" \
     && install -m 0755 "$tmp/$name/gum" /usr/local/bin/gum; then
    rm -rf -- "$tmp"
    ok "gum $GUM_VERSION installed to /usr/local/bin/gum (SHA-256 verified)"
  else
    rm -rf -- "$tmp"
    warn "Download or SHA-256 check of gum failed; nothing was installed."
    return 1
  fi
}

# gum_from_charm_apt: add Charm's signed APT repository (as in gum's README) and install gum
gum_from_charm_apt() {
  local need=()
  command -v curl >/dev/null || need+=(curl)
  command -v gpg >/dev/null || need+=(gnupg)
  [ -e /etc/ssl/certs/ca-certificates.crt ] || need+=(ca-certificates)
  if [ ${#need[@]} -gt 0 ]; then
    apt_quiet install -y "${need[@]}" || return 1
  fi
  mkdir -p /etc/apt/keyrings
  curl -fsSL --proto '=https' https://repo.charm.sh/apt/gpg.key \
    | gpg --dearmor --yes -o /etc/apt/keyrings/charm.gpg || return 1
  echo "deb [signed-by=/etc/apt/keyrings/charm.gpg] https://repo.charm.sh/apt/ * *" \
    > /etc/apt/sources.list.d/charm.list
  apt_quiet update && apt_quiet install -y gum
}

# ensure_gum: install gum when it is missing -> exit status 0 when gum can be used.
# When the system's repositories have it (Debian 13 and later), apt installs it; elsewhere the
# user picks Charm's APT repository or the SHA-256 pinned GitHub release.
ensure_gum() {
  local answer
  command -v gum >/dev/null && return 0
  bold "Installing gum (draws the setup screens)"
  if command -v apt-get >/dev/null; then
    apt_quiet update || true
    # grep without -q reads all input: with pipefail an early exit would fail apt-cache (SIGPIPE)
    if LC_ALL=C apt-cache policy gum 2>/dev/null | grep 'Candidate: [0-9]' >/dev/null; then
      apt_quiet install -y gum && { ok "gum installed from this system's repositories"; return 0; }
      warn "apt-get install gum failed."
      return 1
    else
      echo "  gum is not in this system's package repositories."
      echo "  Answer n to download gum $GUM_VERSION from GitHub instead (checked against a pinned SHA-256)."
      read -rp "  Add Charm's APT repository (repo.charm.sh, signed) and install gum from it? [Y/n] " answer || answer=
      if [[ ${answer:-Y} =~ ^[Yy] ]]; then
        gum_from_charm_apt && { ok "gum installed from repo.charm.sh"; return 0; }
        warn "Installing gum from repo.charm.sh failed."
        return 1
      fi
    fi
  fi
  gum_from_github
}

TUI=
if [ -z "${ABMPT_SETUP_PLAIN:-}" ] && [ "$MODE" != upgrade ] && [ -t 0 ] && [ -t 1 ]; then
  if ensure_gum; then TUI=1; else warn "Continuing with plain text prompts."; fi
fi

# say TEXT: details above a prompt, on stderr so $(choose ...) captures only the answer
say() { [ -n "$1" ] && printf '%s\n\n' "$1" | sed 's/^./  &/' >&2; return 0; }
# answered "Question" ANSWER: gum clears its prompt; keep the answer on screen (stderr)
answered() { printf '  %s \033[36m%s\033[0m\n' "$1" "$2" >&2; }

# Ctrl+C in a gum prompt (or a gum failure) cancels setup
cancelled() {
  fail "Setup cancelled; nothing after this point was changed."
}

# ask_yes "Question" Y|N ["Details" ["Title"]] -> exit status 0 for yes
ask_yes() {
  local answer hint="[y/N]" rc=0
  if [ -n "$TUI" ]; then
    if [ -n "${3:-}" ]; then say "$3"; else echo >&2; fi
    gum confirm --default="$([ "$2" = Y ] && echo true || echo false)" "$1" || rc=$?
    [ "$rc" -le 1 ] || cancelled
    answered "$1" "$([ "$rc" -eq 0 ] && echo yes || echo no)"
    return "$rc"
  fi
  [ -n "${3:-}" ] && printf '%s\n' "$3" | sed 's/^/  /'
  [ "$2" = Y ] && hint="[Y/n]"
  read -rp "  $1 $hint " answer || answer=
  answer=${answer:-$2}
  [[ $answer =~ ^[Yy] ]]
}

# ask_text "Prompt" DEFAULT ["Details" ["Title"]] -> prints the answer (DEFAULT on Enter)
ask_text() {
  local answer
  if [ -n "$TUI" ]; then
    say "${3:-}"
    answer=$(gum input --char-limit 0 --header "$1" --value "$2") || cancelled
    printf '%s' "$answer"
    return
  fi
  [ -n "${3:-}" ] && printf '%s\n' "$3" | sed 's/^/  /' >&2
  if [ -n "$2" ]; then
    read -rp "  $1 [$2]: " answer || answer=
  else
    read -rp "  $1: " answer || answer=
  fi
  printf '%s' "${answer:-$2}"
}

# gum_items DESCS_VAR OUT_VAR: list lines for gum choose. gum splits --selected at commas, so
# commas are shown as a look-alike (U+201A); answers are mapped back by position.
gum_items() {
  local -n _gi=$1 _go=$2
  local d
  _go=()
  for d in "${_gi[@]}"; do _go+=("${d//,/‚}"); done
}

# choose "Title" "Text" DEFAULT_TAG TAG DESC [TAG DESC ...] -> prints the chosen tag
choose() {
  local title=$1 text=$2 def=$3 answer i
  shift 3
  local -a tags=() descs=()
  while [ $# -gt 0 ]; do tags+=("$1"); descs+=("$2"); shift 2; done
  if [ -n "$TUI" ]; then
    local -a shown=()
    local pre=
    gum_items descs shown
    for i in "${!tags[@]}"; do [ "${tags[$i]}" = "$def" ] && pre=${shown[$i]}; done
    say "$text"
    local -a selarg=()
    [ -n "$pre" ] && selarg=(--selected "$pre")
    answer=$(gum choose --header "$title" ${selarg[@]+"${selarg[@]}"} "${shown[@]}") || cancelled
    for i in "${!shown[@]}"; do
      [ "${shown[$i]}" = "$answer" ] && { printf '%s' "${tags[$i]}"; return; }
    done
    cancelled
  fi
  printf '%s\n' "$text" | sed 's/^/  /' >&2
  local defn=1
  for i in "${!tags[@]}"; do
    printf '    %d) %s\n' $((i + 1)) "${descs[$i]}" >&2
    [ "${tags[$i]}" = "$def" ] && defn=$((i + 1))
  done
  while true; do
    read -rp "  Choose [$defn]: " answer || answer=
    answer=${answer:-$defn}
    if [[ $answer =~ ^[0-9]+$ ]] && [ "$answer" -ge 1 ] && [ "$answer" -le ${#tags[@]} ]; then
      printf '%s' "${tags[$((answer - 1))]}"
      return
    fi
    warn "Enter a number from 1 to ${#tags[@]}." >&2
  done
}

# checklist "Title" "Text" TAGS_VAR DESCS_VAR SELECTED_VAR [ADD_FUNC]
# TAGS_VAR/DESCS_VAR: arrays; SELECTED_VAR: associative array tag -> 1, updated in place.
# Plain mode: numbers toggle, * = all, - = none; other words go to ADD_FUNC WORD, which may
# append to the arrays and select the new tag (return 1 to reject).
checklist() {
  local title=$1 text=$2 add=${6:-}
  local -n _tags=$3 _descs=$4 _sel=$5
  local i line tok answer
  if [ -n "$TUI" ]; then
    local -a shown=() pre=() selarg=()
    [ ${#_tags[@]} -eq 0 ] && return 0
    gum_items _descs shown
    for i in "${!_tags[@]}"; do [ -n "${_sel[${_tags[$i]}]:-}" ] && pre+=("${shown[$i]}"); done
    # one --selected argument holding the comma-joined lines (built as an array: an unquoted
    # ${x+--selected ...} would be split by IFS, and IFS=, would keep the flag and value as one word)
    [ ${#pre[@]} -gt 0 ] && selarg=(--selected "$(IFS=,; printf '%s' "${pre[*]}")")
    say "$text"
    answer=$(gum choose --no-limit --header "$title" ${selarg[@]+"${selarg[@]}"} "${shown[@]}") || cancelled
    _sel=()
    local -a picked=()
    while IFS= read -r tok; do
      for i in "${!shown[@]}"; do
        [ "${shown[$i]}" = "$tok" ] && { _sel[${_tags[$i]}]=1; picked+=("${_descs[$i]}"); }
      done
    done <<< "$answer"
    answered "$title:" "$([ ${#picked[@]} -gt 0 ] && printf '%s; ' "${picked[@]}" | sed 's/; $//' || echo '(none)')"
    return 0
  fi
  while true; do
    printf '%s\n' "$text" | sed 's/^/  /'
    [ ${#_tags[@]} -eq 0 ] && echo "    (nothing to list)"
    for i in "${!_tags[@]}"; do
      printf '    %2d) [%s] %s\n' $((i + 1)) "$([ -n "${_sel[${_tags[$i]}]:-}" ] && echo '*' || echo ' ')" "${_descs[$i]}"
    done
    if [ -n "$add" ]; then
      read -rp "  Numbers to toggle, * = all, - = none, or names to add (Enter = done): " line || line=
    else
      read -rp "  Numbers to toggle, * = all, - = none (Enter = done): " line || line=
    fi
    [ -z "$line" ] && break
    # read -a splits without pathname expansion, so a bare * stays literal
    IFS=', ' read -ra toks <<< "$line"
    for tok in "${toks[@]}"; do
      if [ "$tok" = '*' ]; then
        for i in "${_tags[@]}"; do _sel[$i]=1; done
      elif [ "$tok" = - ]; then
        _sel=()
      elif [[ $tok =~ ^[0-9]+$ ]]; then
        if [ "$tok" -ge 1 ] && [ "$tok" -le ${#_tags[@]} ]; then
          i=${_tags[$((tok - 1))]}
          if [ -n "${_sel[$i]:-}" ]; then unset "_sel[$i]"; else _sel[$i]=1; fi
        else
          warn "No entry $tok."
        fi
      elif [ -n "$add" ]; then
        "$add" "$tok" || true
      else
        warn "Enter numbers from the list."
      fi
    done
  done
}

# show "Title" "Text": an informational message (printed in both modes)
show() {
  printf '%s\n' "$2" | sed 's/^/  /'
}

# ---- .env helpers ---------------------------------------------------------------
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

# Label of the service image (Dockerfile); old ABMPT images are pruned by it, nothing else.
IMAGE_LABEL=io.abmpt.app=abmpt

# prune_old_images: after a successful rebuild the previous ABMPT image is left untagged;
# remove untagged images that carry IMAGE_LABEL. Images of other projects are not touched.
prune_old_images() {
  local freed
  if freed=$(docker image prune -f --filter "label=$IMAGE_LABEL" 2>/dev/null | awk '/Total reclaimed space/ {print $NF}'); then
    ok "Old ABMPT images removed (${freed:-0B} freed)"
  else
    warn "Could not remove old ABMPT images; try: docker image prune -f --filter label=$IMAGE_LABEL"
  fi
}

# disk_report: sizes of the ABMPT image, data/ and Docker's build cache, then offer to clear
# the build cache. The build cache cannot be filtered by label, so it is the whole host's; it
# is cleared only when the user types y (never in non-interactive upgrade).
disk_report() {
  local image data cache saved=$TUI
  image=$(docker image ls --filter "label=$IMAGE_LABEL" --filter dangling=false --format '{{.Repository}}:{{.Tag}} {{.Size}}' 2>/dev/null | head -n 1) || true
  data=$(du -sh data 2>/dev/null | awk '{print $1}') || true
  cache=$(docker system df --format '{{.Type}}|{{.Size}}|{{.Reclaimable}}' 2>/dev/null | awk -F'|' '$1 == "Build Cache" {print $2 " (" $3 " reclaimable)"}') || true
  bold "Disk usage"
  echo "  ABMPT image:         ${image:-unknown}"
  echo "  data/ folder:        ${data:-unknown}  ($PWD/data)"
  echo "  Docker build cache:  ${cache:-unknown}, all projects on this host"
  TUI=   # a typed y/N here, not a gum prompt
  if ask_yes "Clear Docker's build cache now (docker builder prune -f)? Other projects on this host lose their cache too; the next build of each starts from scratch." N; then
    local freed
    freed=$(docker builder prune -f 2>/dev/null | awk '/Total/ {print $NF}') || true
    ok "Build cache cleared (${freed:-0B} freed)"
  else
    echo "  Build cache kept. Clear it later with: docker builder prune -f"
  fi
  TUI=$saved
}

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
    3) set_env ABMPT_SSH off; set_env ABMPT_SSH_PORT "$DEFAULT_SSH_PORT"
       set_env COMPOSE_PATH_SEPARATOR :; set_env COMPOSE_FILE docker-compose.yml ;;   # version 4: GUI over SSH, off
    4) # version 5: MCP port configurable; the defaults moved from 3307/3308 to 3301/3302
       set_env ABMPT_MCP_PORT "$DEFAULT_MCP_PORT"
       warn "The MCP port is now $DEFAULT_MCP_PORT (was 3307): change the URL in every AI client to :$DEFAULT_MCP_PORT."
       if [ "$(get_env ABMPT_SSH_PORT)" = 3308 ]; then
         set_env ABMPT_SSH_PORT "$DEFAULT_SSH_PORT"
         warn "The GUI's SSH port is now $DEFAULT_SSH_PORT (was 3308): change the port in the GUI's connection settings."
       fi ;;
    *) fail "No upgrade step from ABMPT_CONFIG_VERSION=$config_version." ;;
  esac
  config_version=$((config_version + 1))
  set_env ABMPT_CONFIG_VERSION "$config_version"
  ok "Upgraded $ENV_FILE to format version $config_version"
done

tls_on() { [ "$(get_env ABMPT_TLS)" != off ]; }
PORT=$(get_env ABMPT_MCP_PORT); PORT=${PORT:-$DEFAULT_MCP_PORT}
ssh_on() { [ "$(get_env ABMPT_SSH)" = on ]; }

# installed -> exit status 0 when EULA consent and network settings are in place
installed() {
  [ "$(get_env ABMPT_EULA_ACCEPTED)" = true ] && [ -n "$(get_env ABMPT_TLS_SANS)" ] && [ -d data/tls ]
}

# admin_key_count: supported keys in the admin key file
admin_key_count() {
  if [ -f "$SSH_KEYS" ]; then
    grep -cE '^(ssh-ed25519|ecdsa-sha2-nistp384|ecdsa-sha2-nistp521) ' "$SSH_KEYS" || true
  else
    echo 0
  fi
}

# port_holder LO HI BIND -> prints "PORT PROGRAM" for the first listener on a port in LO-HI
# that would stop Docker from publishing it on BIND; exit status 1 when there is none. Ports
# the abmpt container publishes now do not count: it is recreated and frees them first.
port_holder() {
  local lo=$1 hi=$2 bind=$3 ours line
  ours=" $(docker port "$SERVICE" 2>/dev/null | sed -n 's/.*:\([0-9][0-9]*\)$/\1/p' | sort -u | tr '\n' ' ') "
  if [ "$lo" = "$hi" ] && [[ $ours != *" $lo "* ]]; then
    # other containers (also catches Docker without its userland proxy, where ss shows nothing)
    line=$(docker ps --format '{{.Names}} {{.Ports}}' 2>/dev/null \
      | awk -v p=":$lo->" -v me="$SERVICE" '$1 != me && index($0, p) {print "container " $1; exit}') || true
    [ -n "$line" ] && { printf '%s %s' "$lo" "$line"; return 0; }
  fi
  command -v ss >/dev/null || return 1
  line=$({ ss -ltnpH 2>/dev/null || true; } | awk -v lo="$lo" -v hi="$hi" -v bind="$bind" -v ours="$ours" '
    { n = split($4, a, ":"); port = a[n] + 0; host = substr($4, 1, length($4) - length(a[n]) - 1)
      if (port < lo || port > hi || index(ours, " " port " ")) next
      if (bind != "0.0.0.0" && host != bind && host != "0.0.0.0" && host != "*" && host != "[::]") next
      who = $0; sub(/.*users:\(\("/, "", who); sub(/".*/, "", who); if (who == $0) who = "unknown program"
      print port, who; exit }') || true
  [ -n "$line" ] && { printf '%s' "$line"; return 0; }
  return 1
}

# ask_port "Prompt" DEFAULT OTHER_PORT -> a port that is free on $bind, is not OTHER_PORT and is
# outside the game ports
ask_port() {
  local p who
  while true; do
    p=$(ask_text "$1" "$2")
    if ! [[ $p =~ ^[0-9]+$ ]] || [ "$p" -lt 1 ] || [ "$p" -gt 65535 ] || [ "$p" = "${3:-}" ] \
       || { [ "$p" -ge "${GAME_PORTS%-*}" ] && [ "$p" -le "${GAME_PORTS#*-}" ]; }; then
      warn "Enter a port from 1 to 65535${3:+, not $3,} and not in $GAME_PORTS." >&2
    elif who=$(port_holder "$p" "$p" "$bind"); then
      warn "Port $p is already in use on $bind by ${who#* }; pick another." >&2
    else
      printf '%s' "$p"
      return
    fi
  done
}

ssh_summary() {
  if ssh_on; then
    echo "on, port $(get_env ABMPT_SSH_PORT), $(admin_key_count) admin key(s)"
  else
    echo "off"
  fi
}

# ---- Upgrade or setup --------------------------------------------------------
if installed; then
  if [ -z "$MODE" ]; then
    summary="Bind address: $(get_env ABMPT_BIND_IP)
MCP port:     $PORT
Protocol:     $(tls_on && echo 'HTTPS (self-signed CA)' || echo 'plain HTTP (unencrypted)')
Host names:   $(get_env ABMPT_TLS_SANS)
EULA:         accepted $(get_env ABMPT_EULA_ACCEPTED_AT)
Host readers: $(get_env ABMPT_HOST_READERS | sed 's/^$/(none)/')
Host writers: $(get_env ABMPT_HOST_WRITERS | sed 's/^$/(none)/')
GUI (SSH):    $(ssh_summary)

Upgrade keeps all settings, fixes permissions, rebuilds and restarts (git pull first).
Running servers are saved and stopped; autostart instances boot again."
    [ -z "$TUI" ] && bold "Existing installation found"
    MODE=$(choose "Existing installation found" "$summary" upgrade \
      upgrade "Upgrade: keep all settings, rebuild and restart" \
      setup "Setup: review or change settings, and create tokens")
  fi
elif [ "$MODE" = upgrade ]; then
  fail "Not installed yet (EULA not accepted or network not set up), nothing to upgrade. Run sudo ./setup.sh without arguments."
else
  MODE=setup
fi

if [ "$MODE" = setup ]; then
# ---- 1. Minecraft EULA -------------------------------------------------------
bold "1/6  Minecraft EULA"
if [ "$(get_env ABMPT_EULA_ACCEPTED)" = true ]; then
  ok "EULA accepted $(get_env ABMPT_EULA_ACCEPTED_AT)"
else
  eula_text="This service lets AI agents create and start Minecraft (Paper/Folia) servers.
Every server instance it creates AUTOMATICALLY ACCEPTS the
Minecraft End User License Agreement (EULA):

    https://aka.ms/MinecraftEULA

You will not be asked again when an agent creates an instance. By continuing you
confirm that you have read and agree to the Minecraft EULA, and that this program
accepts it on your behalf for every instance it creates."
  if [ -n "$TUI" ]; then
    say "$eula_text"
    gum confirm --default=false --affirmative "I agree" --negative "Cancel" \
      "Do you agree to the Minecraft EULA?" || fail "EULA not accepted; setup aborted."
  else
    printf '%s\n\n' "$eula_text" | sed 's/^/  /'
    read -rp "  Type yes to agree: " answer || answer=
    [ "$answer" = yes ] || fail "EULA not accepted; setup aborted."
  fi
  set_env ABMPT_EULA_ACCEPTED true
  set_env ABMPT_EULA_ACCEPTED_AT "$(date -u +%Y-%m-%dT%H:%M:%SZ)/${SUDO_USER:-root}@$(hostname)"
  ok "Consent recorded in $ENV_FILE"
fi

# ---- 2. Network ---------------------------------------------------------------
bold "2/6  Network"
mapfile -t ips < <(lan_ips)
default_ip=${ips[0]:-}
cur_bind=$(get_env ABMPT_BIND_IP)
[ "$cur_bind" = 0.0.0.0 ] && [ -n "$default_ip" ] && cur_bind=$default_ip
bind_text="Host address to publish the MCP port and the game ports $GAME_PORTS on
(and the GUI's SSH port, if enabled later).
Ports published by Docker bypass ufw/firewalld: prefer the LAN IP over 0.0.0.0."
if [ -n "$TUI" ]; then
  bind_items=()
  for ip in "${ips[@]}"; do bind_items+=("$ip" "$(printf '%-16s IP address of this host' "$ip")"); done
  bind_items+=(0.0.0.0 "0.0.0.0          every interface" other "another address...")
  case " ${ips[*]} 0.0.0.0 " in
    *" $cur_bind "*) bind_def=$cur_bind ;;
    *) bind_def=other ;;
  esac
  bind=$(choose "2/6  Network: bind address" "$bind_text" "$bind_def" "${bind_items[@]}")
  if [ "$bind" = other ]; then
    while true; do
      bind=$(ask_text "IPv4 address" "${cur_bind:-}" "" "2/6  Network: bind address")
      if [[ $bind =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]; then break; fi
      warn "Enter an IPv4 address, e.g. 192.168.75.206."
    done
  fi
else
  printf '%s\n' "$bind_text" | sed 's/^/  /'
  echo "  IP addresses of this host: ${ips[*]:-(none detected)}"
  while true; do
    read -rp "  Bind address [${cur_bind:-0.0.0.0}]: " bind || bind=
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
fi
if [ "$bind" != 0.0.0.0 ] && [ -n "$TUI" ] && ! printf '%s\n' "${ips[@]}" | grep -qx "$bind"; then
  ask_yes "Use it anyway?" N "$bind is not an IP address of this host." "2/6  Network" || cancelled
fi
set_env ABMPT_BIND_IP "$bind"
ok "Bind address: $bind"
PORT=$(ask_port "MCP port (AI clients connect to it)" "$PORT" "$(ssh_on && get_env ABMPT_SSH_PORT || true)")
set_env ABMPT_MCP_PORT "$PORT"
ok "MCP port: $PORT"

proto_text="HTTPS (recommended): the service creates its own CA; every AI client machine must
                     install and trust ca.crt.
Plain HTTP: no certificates, but tokens, uploaded jars and config file contents
            (including passwords written by the AI) travel unencrypted; anyone on the
            network can capture a token and take control of the servers."
if [ -n "$TUI" ]; then
  proto=$(choose "2/6  Network: protocol" "$proto_text" "$(tls_on && echo https || echo http)" \
    https "HTTPS with a self-signed CA (recommended)" \
    http "Plain HTTP (unencrypted)")
else
  echo
  printf '%s\n' "Protocol:" "$proto_text" | sed 's/^/  /'
  if ask_yes "Use HTTPS?" "$(tls_on && echo Y || echo N)"; then proto=https; else proto=http; fi
fi
if [ "$proto" = http ] && ! ask_yes "Really use unencrypted plain HTTP? Only on a trusted development network." N \
     "" "2/6  Network: protocol"; then
  proto=https
fi
if [ "$proto" = https ]; then
  set_env ABMPT_TLS on
  ok "Protocol: HTTPS (self-signed CA)"
else
  set_env ABMPT_TLS off
  warn "Protocol: plain HTTP (unencrypted)"
fi

sans_text="Host names: every IP address or host name AI clients use to connect, comma separated.
Connections using any other name are rejected (with HTTPS these are also the certificate
names). localhost and 127.0.0.1 are added automatically."
cur_sans=$(get_env ABMPT_TLS_SANS)
if [ "$cur_sans" = "localhost,127.0.0.1" ] || [ -z "$cur_sans" ]; then
  suggest=$bind
  [ "$suggest" = 0.0.0.0 ] && suggest=$default_ip
  cur_sans=${suggest:+$suggest,}localhost,127.0.0.1
fi
[ -z "$TUI" ] && echo
sans=$(ask_text "Host names" "$cur_sans" "$sans_text" "2/6  Network: host names")
sans=$(printf '%s' "${sans:-$cur_sans}" | tr -d ' ')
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
bold "3/6  Start at boot"
if command -v systemctl >/dev/null && systemctl list-unit-files docker.service >/dev/null 2>&1; then
  if systemctl is-enabled --quiet docker; then
    ok "Docker starts at boot; the container (restart: always) starts with it"
  elif ask_yes "Docker does not start at boot. Enable it now?" Y "" "3/6  Start at boot"; then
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
# so they can open those folders without root. On data/ itself they get list and traverse (r-x),
# so file browsers (e.g. over Samba) can open it; they see the names there, but tokens.json,
# tls/, ssh/, meta/, uploads/, audit/ and the rest stay owner-only (mode 600/700).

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

# add_user NAME: checklist callback; lists and selects another host user
add_user() {
  check_host_user "$1" || return 1
  [[ " ${unames[*]} " == *" $1 "* ]] || { unames+=("$1"); udescs+=("$1"); }
  usel[$1]=1
}

# ask_users KEY "Title": checklist of host users, saved comma separated into .env.
ask_users() {
  unames=(); udescs=()
  declare -gA usel=()
  local u extra list=
  for u in $(host_login_users) $(clean_users "$(get_env "$1")" | tr ',' ' '); do
    [[ " ${unames[*]} " == *" $u "* ]] || { unames+=("$u"); udescs+=("$u"); }
  done
  for u in $(clean_users "$(get_env "$1")" | tr ',' ' '); do usel[$u]=1; done
  if [ -n "$TUI" ]; then
    checklist "$2: tick the users to allow" "" unames udescs usel
    extra=$(ask_text "Other host users for $2 (comma separated, empty = none)" "")
    for u in $(clean_users "$extra" | tr ',' ' '); do add_user "$u" || warn "Skipped '$u'."; done
  else
    checklist "$2" "$2:" unames udescs usel add_user
  fi
  for u in "${unames[@]}"; do
    if [ -n "${usel[$u]:-}" ]; then
      check_host_user "$u" || continue
      list=${list:+$list,}$u
    fi
  done
  set_env "$1" "$list"
  ok "$2: ${list:-(none)}"
}

host_access_text="data/ is readable only by the container user. Host users listed here can open
data/instances, data/jars and data/backups without root (other files in data/ stay private).
  Readers: browse and copy files.
  Writers: also change, add and delete files. This bypasses the service's locks and audit
           log: editing a running server's files can be overwritten or corrupt its world.
Both can read every secret in those folders in clear text: rcon.password in
server.properties, and passwords in plugin configs. A user in both lists is a writer."

if [ "$MODE" = setup ]; then
  bold "4/6  Host access"
  printf '%s\n' "$host_access_text" | sed 's/^/  /'
  [ -z "$TUI" ] && echo "  Pick users from the list ([*] = selected) or type other host user names."
  ask_users ABMPT_HOST_READERS "Readers"
  ask_users ABMPT_HOST_WRITERS "Writers"
fi

# ---- 5. Desktop GUI over SSH ---------------------------------------------------
# The GUI (abmpt-gui) manages the service over SSH with an admin key. Off by default: without
# admin keys the service does not open the SSH port at all. Keys come from the authorized_keys
# files of this host's users (or are pasted); options in front of a key (from=, command=, ...)
# are not applied by ABMPT and are dropped.
KEY_RE='(ssh-ed25519|ecdsa-sha2-nistp(256|384|521)|ssh-rsa|ssh-dss|sk-[a-z0-9@.-]+) [A-Za-z0-9+/]+=*( .*)?$'

key_supported() { case $1 in ssh-ed25519|ecdsa-sha2-nistp384|ecdsa-sha2-nistp521) return 0 ;; esac; return 1; }

# key_fp "type blob [comment]" -> SHA256 fingerprint (empty without ssh-keygen)
key_fp() {
  command -v ssh-keygen >/dev/null || return 0
  printf '%s\n' "$1" | ssh-keygen -lf - 2>/dev/null | awk '{print $2}' || true
}

# collect_keys: fills kblobs/klines/kdescs (supported keys, deduplicated by key) and kskipped
collect_keys() {
  kblobs=(); klines=(); kdescs=(); kskipped=()
  declare -gA ksel=()
  local u home f raw key type blob comment fp opts src
  add_key() {   # add_key SOURCE KEYLINE OPTIONS
    type=${2%% *}; blob=${2#* }; blob=${blob%% *}
    comment=${2#"$type $blob"}; comment=${comment# }
    if ! key_supported "$type"; then
      kskipped+=("$1: $type ${comment:-(no comment)}")
      return 0
    fi
    [[ " ${kblobs[*]} " == *" $blob "* ]] && return 0
    fp=$(key_fp "$2")
    kblobs+=("$blob"); klines+=("$type $blob${comment:+ $comment}")
    kdescs+=("$1: ${type#ecdsa-sha2-} ${comment:-(no comment)} ${fp:0:20}")
    [ -n "$3" ] && kskipped+=("$1: options before the key are not applied by ABMPT: $3")
    return 0
  }
  # Keys already allowed come first and stay selected.
  if [ -f "$SSH_KEYS" ]; then
    while IFS= read -r raw; do
      key=$(printf '%s' "$raw" | grep -oE "$KEY_RE" || true)
      [ -n "$key" ] || continue
      add_key "current" "$key" ""
      ksel[${kblobs[-1]}]=1
    done < "$SSH_KEYS"
  fi
  for u in root $(host_login_users); do
    home=$(getent passwd "$u" | cut -d: -f6)
    for f in "$home/.ssh/authorized_keys" "$home/.ssh/authorized_keys2"; do
      [ -r "$f" ] || continue
      while IFS= read -r raw || [ -n "$raw" ]; do
        case $raw in ''|'#'*) continue ;; esac
        key=$(printf '%s' "$raw" | grep -oE "$KEY_RE" || true)
        [ -n "$key" ] || continue
        opts=${raw%"$key"}; opts=${opts%% }
        src=$u; [ "$f" != "$home/.ssh/authorized_keys" ] && src="$u (authorized_keys2)"
        add_key "$src" "$key" "$opts"
      done < "$f"
    done
  done
  return 0
}

write_admin_keys() {
  local b i
  mkdir -p data/ssh
  {
    echo "# Admin keys for the ABMPT desktop GUI (SSH). Managed by setup.sh; re-run it to change."
    for i in "${!kblobs[@]}"; do
      b=${kblobs[$i]}
      [ -n "${ksel[$b]:-}" ] && printf '%s\n' "${klines[$i]}"
    done
  } > "$SSH_KEYS.tmp"
  chmod 600 "$SSH_KEYS.tmp"
  mv "$SSH_KEYS.tmp" "$SSH_KEYS"
}

if [ "$MODE" = setup ]; then
  bold "5/6  Desktop GUI (SSH)"
  gui_text="The desktop GUI (abmpt-gui) shows every instance, runs console commands and manages
AI tokens. It connects over SSH with an admin key; whoever holds such a key has full control
of the service, like a token, and can also create and revoke tokens.
Without admin keys the SSH port stays closed. Admin keys can only be changed here.
SSH uses ML-KEM key exchange; supported keys: Ed25519, ECDSA P-384 and P-521."
  if ask_yes "Allow the desktop GUI to connect over SSH?" "$(ssh_on && echo Y || echo N)" "$gui_text" "5/6  Desktop GUI (SSH)"; then
    cur_port=$(get_env ABMPT_SSH_PORT); cur_port=${cur_port:-$DEFAULT_SSH_PORT}
    bind=$(get_env ABMPT_BIND_IP)
    ssh_port=$(ask_port "SSH port for the GUI" "$cur_port" "$PORT")
    collect_keys
    keys_text="Admin keys: public keys allowed to manage the service from the GUI.
Listed: keys in the authorized_keys files of this host's users, and keys already allowed."
    if [ ${#kskipped[@]} -gt 0 ]; then
      keys_text+=$'\n\nNot listed or not applied:\n'$(printf '  %s\n' "${kskipped[@]}")
    fi
    if [ ${#kblobs[@]} -eq 0 ]; then
      show "5/6  Admin keys" "$keys_text

No supported key was found in authorized_keys."
    else
      checklist "Admin keys" "$keys_text" kblobs kdescs ksel
    fi
    while ask_yes "Add another public key by pasting it?" N "" "5/6  Admin keys"; do
      pasted=$(ask_text "Public key (one line, e.g. ssh-ed25519 AAAA... name@pc)" "" "" "5/6  Admin keys")
      key=$(printf '%s' "$pasted" | grep -oE "$KEY_RE" || true)
      ptype=${key%% *}
      if [ -z "$key" ]; then
        warn "That is not a public key line."
      elif ! key_supported "$ptype"; then
        warn "$ptype is not supported. Use Ed25519, ECDSA P-384 or P-521."
      else
        n=${#kblobs[@]}
        add_key "pasted" "$key" ""
        if [ ${#kblobs[@]} -gt "$n" ]; then ksel[${kblobs[-1]}]=1; else
          pblob=${key#* }; ksel[${pblob%% *}]=1; fi
        ok "Added: ${kdescs[-1]}"
      fi
    done
    write_admin_keys
    nkeys=$(admin_key_count)
    if [ "$nkeys" -gt 0 ]; then
      set_env ABMPT_SSH on
      set_env ABMPT_SSH_PORT "$ssh_port"
      set_env COMPOSE_FILE docker-compose.yml:docker-compose.ssh.yml
      ok "GUI over SSH: on, port $ssh_port, $nkeys admin key(s)"
    else
      set_env ABMPT_SSH off
      set_env COMPOSE_FILE docker-compose.yml
      warn "No admin key selected: GUI over SSH stays off and the port stays closed"
    fi
  else
    set_env ABMPT_SSH off
    set_env COMPOSE_FILE docker-compose.yml
    ok "GUI over SSH: off (the SSH port is not opened)"
  fi
fi
if ssh_on && [ "$(admin_key_count)" -eq 0 ]; then
  warn "ABMPT_SSH is on but $SSH_KEYS has no admin key: the SSH port stays closed (run sudo ./setup.sh)"
fi

# ---- 6. Ownership and permissions ------------------------------------------
if [ "$MODE" = setup ]; then
  bold "6/6  Ownership and permissions (container user uid $SERVICE_UID)"
else
  bold "Ownership and permissions (container user uid $SERVICE_UID)"
fi
SHARED_DIRS=(data/instances data/jars data/backups)
mkdir -p "${SHARED_DIRS[@]}"
chown -R "$SERVICE_UID:$SERVICE_UID" data
chmod 700 data
# Host users granted access below can list and traverse data/; everything except the shared folders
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
    traverse+=("u:$u:rx"); access+=("u:$u:rX"); defaults+=("d:u:$u:r-x")
  done
  for u in ${writers//,/ }; do
    id -u "$u" >/dev/null 2>&1 || { warn "Host user '$u' no longer exists; skipped"; continue; }
    traverse+=("u:$u:rx"); access+=("u:$u:rwX"); defaults+=("d:u:$u:rwx")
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
# check_ports: before anything is stopped, make sure Docker can publish every port; otherwise
# compose up would fail after the old container is gone and the service would stay down
check_ports() {
  local bind who p
  bind=$(get_env ABMPT_BIND_IP)
  for p in "$PORT" $(ssh_on && get_env ABMPT_SSH_PORT || true); do
    if who=$(port_holder "$p" "$p" "$bind"); then
      fail "Port $p is already in use on $bind by ${who#* }. The service was not touched. Free the port, or pick another one with sudo ./setup.sh (Setup: step 2 for the MCP port, step 5 for SSH)."
    fi
  done
  if who=$(port_holder "${GAME_PORTS%-*}" "${GAME_PORTS#*-}" "$bind"); then
    fail "Game port ${who%% *} ($GAME_PORTS) is already in use on $bind by ${who#* }. The service was not touched. Free the port and run again."
  fi
  return 0
}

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

if [ "$MODE" = setup ] && ! ask_yes "Start (or restart) the service now?" Y "" "Start"; then
  echo
  echo "  Later, run: sudo ./setup.sh upgrade"
  exit 0
fi
echo
check_ports
migrate_project
compose up -d --build --force-recreate --remove-orphans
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
prune_old_images
if tls_on; then
  install -m 644 data/tls/ca.crt ca.crt
  ok "CA certificate copied to $PWD/ca.crt (public; give it to the AI clients)"
else
  rm -f ca.crt
  warn "Plain HTTP: tokens and file contents are unencrypted; use only on a trusted development network"
fi
gui_fp=
if ssh_on && [ "$(admin_key_count)" -gt 0 ] && [ -f data/ssh/host_ed25519 ] && command -v ssh-keygen >/dev/null; then
  gui_fp=$(ssh-keygen -lf data/ssh/host_ed25519 2>/dev/null | awk '{print $2}' || true)
  ok "GUI over SSH: port $(get_env ABMPT_SSH_PORT), server fingerprint ${gui_fp:-unknown}"
fi
if [ "$MODE" != setup ]; then
  disk_report
  exit 0
fi

# ---- Tokens ------------------------------------------------------------------
# Tokens are printed as plain text (not in a dialog) so they can be copied.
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
saved_tui=$TUI
TUI=   # plain prompts from here on: names and the token are typed and shown line by line
while ask_yes "Create a token for an AI agent now?" "$([ -z "$existing" ] && echo Y || echo N)"; do
  read -rp "  Name (e.g. claude, codex, gemini): " name || name=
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
    read -rp "  Press Enter once you have saved it... " _ || true
  else
    warn "Failed (the name may already exist; to replace it, first run docker exec $SERVICE abmpt token revoke $name)."
  fi
  existing=1
  echo
done
TUI=$saved_tui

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
if ssh_on && [ "$(admin_key_count)" -gt 0 ]; then
  echo "    - Desktop GUI: connect to ${server} port $(get_env ABMPT_SSH_PORT) with an admin key;"
  echo "      check that it shows the server fingerprint ${gui_fp:-(see: sudo ssh-keygen -lf $PWD/data/ssh/host_ed25519)}"
  echo "      (the GUI can also create and revoke tokens). See ../docs/GUI.md"
else
  echo "    - Desktop GUI: enable it with sudo ./setup.sh (step 5). See ../docs/GUI.md"
fi
disk_report
