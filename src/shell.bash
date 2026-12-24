# BashMac for bash (through BASH_ENV) and, from shell.zsh, for zsh.
# Prints nothing, sets no options. Does nothing while the app is switched off.
# Owner repair escape: BASHMAC_OFF=1 in the environment.
# Open windows keep working after the app is deleted: then the real command runs.
_bashmac_run() {
  local _bm_name=$1 _bm_real=$2
  shift 2
  if [[ -x "$_BASHMAC_ENV_DIR/$_bm_name" ]]; then
    "$_BASHMAC_ENV_DIR/$_bm_name" "$@"
  else
    command "$_bm_real" "$@"
  fi
}
if [[ -z "${ZSH_VERSION-}" ]]; then _BASHMAC_RES=${BASH_ENV%/*}; fi
if [[ "${BASHMAC_OFF-}" == "1" || ! -e "${BASHMAC_ON:-$HOME/Library/Application Support/BashMac/on}" ]]; then
  :
elif [[ "${BASHMAC_PILOT_SHIMS-}" == "$_BASHMAC_RES/bin" ]]; then
  # Guarded process: a full system path reaches the same check as the bare name.
  _BASHMAC_ENV_DIR=$BASHMAC_PILOT_SHIMS
  if [[ -d "$_BASHMAC_ENV_DIR" ]]; then
    function /usr/bin/brctl { _bashmac_run brctl /usr/bin/brctl "$@"; }
    function /usr/bin/fileproviderctl { _bashmac_run fileproviderctl /usr/bin/fileproviderctl "$@"; }
    function /usr/bin/sqlite3 { _bashmac_run sqlite3 /usr/bin/sqlite3 "$@"; }
    function /bin/rm { _bashmac_run rm /bin/rm "$@"; }
    function /usr/bin/trash { _bashmac_run trash /usr/bin/trash "$@"; }
    function /bin/cat { _bashmac_run cat /bin/cat "$@"; }
    function /usr/bin/tail { _bashmac_run tail /usr/bin/tail "$@"; }
    function /usr/bin/head { _bashmac_run head /usr/bin/head "$@"; }
    function /usr/bin/grep { _bashmac_run grep /usr/bin/grep "$@"; }
    function /usr/bin/find { _bashmac_run find /usr/bin/find "$@"; }
    # A login shell runs path_helper later, which moves /usr/bin in front of the
    # guard folder. Functions keep the bare names on the guard in that case.
    _BASHMAC_ENV_LOGIN=
    if [[ -n "${ZSH_VERSION-}" ]]; then
      if [[ -o login ]]; then _BASHMAC_ENV_LOGIN=1; fi
    elif shopt -q login_shell; then
      _BASHMAC_ENV_LOGIN=1
    fi
    if [[ -n "$_BASHMAC_ENV_LOGIN" ]]; then
      function brctl { _bashmac_run brctl brctl "$@"; }
      function fileproviderctl { _bashmac_run fileproviderctl fileproviderctl "$@"; }
      function sqlite3 { _bashmac_run sqlite3 sqlite3 "$@"; }
      function rm { _bashmac_run rm rm "$@"; }
      function trash { _bashmac_run trash trash "$@"; }
      function cat { _bashmac_run cat cat "$@"; }
      function tail { _bashmac_run tail tail "$@"; }
      function head { _bashmac_run head head "$@"; }
      function grep { _bashmac_run grep grep "$@"; }
      function find { _bashmac_run find find "$@"; }
      function ls { _bashmac_run ls ls "$@"; }
      function wc { _bashmac_run wc wc "$@"; }
      function stat { _bashmac_run stat stat "$@"; }
      function df { _bashmac_run df df "$@"; }
      function uname { _bashmac_run uname uname "$@"; }
    fi
  fi
else
  # Any other process: only the commands that lock iCloud are checked. Bare names
  # are functions too, because PATH may lack the icloud/ folder.
  unset BASHMAC_PILOT_SHIMS
  _BASHMAC_ENV_DIR="$_BASHMAC_RES/icloud"
  if [[ -x "$_BASHMAC_ENV_DIR/brctl" ]]; then
    function /usr/bin/brctl { _bashmac_run brctl /usr/bin/brctl "$@"; }
    function /usr/bin/fileproviderctl { _bashmac_run fileproviderctl /usr/bin/fileproviderctl "$@"; }
    function /usr/bin/sqlite3 { _bashmac_run sqlite3 /usr/bin/sqlite3 "$@"; }
    function brctl { _bashmac_run brctl brctl "$@"; }
    function fileproviderctl { _bashmac_run fileproviderctl fileproviderctl "$@"; }
    function sqlite3 { _bashmac_run sqlite3 sqlite3 "$@"; }
  fi
  if [[ -n "${BASH_EXECUTION_STRING-}" && "${BASHMAC_ENV_REEXEC-}" != "$_BASHMAC_RES" ]]; then
    _BASHMAC_ENV_AGENT="$_BASHMAC_RES/bin/bashmac-agent"
    # The alarm survives exec: a hanging guard is stopped after 3 seconds and
    # the command then runs without it.
    if [[ -x "$_BASHMAC_ENV_AGENT" && -x /usr/bin/perl ]] &&
      /usr/bin/perl -e 'alarm 3; exec @ARGV; exit 1' "$_BASHMAC_ENV_AGENT" /usr/bin/true </dev/null >/dev/null 2>&1; then
      # While bash reads this file it hides its own options and arguments, so the
      # exact argument array comes from the system. Without it, go on unguarded.
      _BASHMAC_ENV_ARGV=()
      while IFS= read -r -d '' _BASHMAC_ENV_ITEM; do
        _BASHMAC_ENV_ARGV[${#_BASHMAC_ENV_ARGV[@]}]=$_BASHMAC_ENV_ITEM
      done < <("$_BASHMAC_RES/bin/bashmac" pilot argv $$ 2>/dev/null)
      if (( ${#_BASHMAC_ENV_ARGV[@]} > 2 )); then
        case "${_BASHMAC_ENV_ARGV[0]}" in
          -*) _BASHMAC_ENV_ARGV[0]=-l ;;
          *) unset '_BASHMAC_ENV_ARGV[0]' ;;
        esac
        BASHMAC_ENV_REEXEC=$_BASHMAC_RES
        export BASHMAC_ENV_REEXEC
        exec "$_BASHMAC_ENV_AGENT" "$BASH" "${_BASHMAC_ENV_ARGV[@]}"
      fi
    fi
  fi
fi
