# BashMac for zsh. ~/.zshenv sources this file while the app is switched on.
# The shell opens as usual when BashMac is switched off, missing, damaged or
# hanging. Owner repair escape: BASHMAC_OFF=1 in the environment.
# Its arguments are $0 and the arguments of the shell itself.
_bm_res=${${(%):-%x}:A:h}
_bm_agent="$_bm_res/bin/bashmac-agent"

# True only if the guard starts a program within 3 seconds. The alarm survives
# exec, so a hanging guard is stopped and the shell goes on without it.
_bm_works() {
  [[ -x "$_bm_agent" && -x /usr/bin/perl ]] &&
    /usr/bin/perl -e 'alarm 3; exec @ARGV; exit 1' "$_bm_agent" /usr/bin/true </dev/null >/dev/null 2>&1
}

if [[ "${BASHMAC_OFF-}" == "1" || ! -e "${BASHMAC_ON:-$HOME/Library/Application Support/BashMac/on}" ]]; then
  :
elif [[ "${BASHMAC_PILOT_SHIMS-}" == "$_bm_res/bin" ]]; then
  # Already guarded: only source the environment, never start again.
  _BASHMAC_RES=$_bm_res
  source "$_bm_res/shell.bash"
  # bash skips BASH_ENV when its stdin is a socket and it looks like the first
  # shell of an SSH session (SHLVL below 2). It never is the first one here.
  (( SHLVL < 3 )) && SHLVL=3
  # path_helper and ~/.zshrc put other folders in front; the guard folder goes
  # first again before every prompt.
  if [[ -o interactive ]]; then
    _bm_first() { path=("$BASHMAC_PILOT_SHIMS" "${(@)path:#$BASHMAC_PILOT_SHIMS}"); }
    precmd_functions+=(_bm_first)
  fi
else
  # Not guarded yet, or guarded by a copy that is no longer in use.
  unset BASHMAC_PILOT_SHIMS
  # Homebrew and user-local tools are reachable in SSH sessions too.
  path=("$_bm_res/icloud" "${(@)path:#$_bm_res/icloud}" /opt/homebrew/bin "${HOME}/.local/bin")
  typeset -U path
  export PATH BASH_ENV="$_bm_res/shell.bash"

  # sshd starts /usr/libexec/sftp-server and old scp through the login shell;
  # those transfer commands pass untouched.
  _bm_wrap=0
  case "${ZSH_EXECUTION_STRING-}" in
    /usr/libexec/sftp-server|"/usr/libexec/sftp-server "*|scp\ -t*|scp\ -f*|/usr/bin/scp\ -t*|/usr/bin/scp\ -f*) ;;
    ?*) _bm_wrap=1 ;;
    # A terminal window or an SSH login. An app that brings its own zsh startup
    # folder (ZDOTDIR) would lose it, so its windows get only the iCloud checks.
    *) [[ -o interactive && -z "${ZDOTDIR-}" ]] && _bm_wrap=1 ;;
  esac

  if (( _bm_wrap )) && [[ "${BASHMAC_ENV_REEXEC-}" != "$_bm_res" ]] && _bm_works; then
    export BASHMAC_ENV_REEXEC=$_bm_res
    # Some terminal apps start zsh with their own ZDOTDIR. The
    # .zshenv there takes ZDOTDIR away, reads ~/.zshenv (we are here) and only
    # then sets up the history of the tab. The shell starts anew below, so it
    # gets that folder back; otherwise the tab never saves its history.
    _bm_from=${${funcfiletrace[2]-}%:*}
    if [[ -o interactive && "$_bm_from" == /*/.zshenv && "$_bm_from" != "$HOME/.zshenv" && -r "$_bm_from" ]]; then
      export ZDOTDIR=${_bm_from:h}
    fi
    # Keep every option that changes how the command text runs.
    _bm_opts=()
    [[ -o login ]] && _bm_opts+=(-l)
    [[ -o interactive ]] && _bm_opts+=(-i)
    if [[ -n "${ZSH_EXECUTION_STRING-}" ]]; then
      [[ -o errexit ]] && _bm_opts+=(-e)
      [[ -o nounset ]] && _bm_opts+=(-u)
      [[ -o xtrace ]] && _bm_opts+=(-x)
      [[ -o verbose ]] && _bm_opts+=(-v)
      [[ -o pipefail ]] && _bm_opts+=(-o pipefail)
      [[ -o extendedglob ]] && _bm_opts+=(-o extendedglob)
      _bm_text=$ZSH_EXECUTION_STRING
      # The same path_helper order, put right before the command text starts.
      [[ -o login ]] && _bm_text='path=("$BASHMAC_PILOT_SHIMS" $path); '$_bm_text
      exec "$_bm_agent" /bin/zsh "${_bm_opts[@]}" -c "$_bm_text" "$@"
    fi
    exec "$_bm_agent" /bin/zsh "${_bm_opts[@]}"
  fi

  # Scripts, file transfers and shells that opened without the guard: only the
  # commands that lock iCloud are checked.
  _BASHMAC_RES=$_bm_res
  source "$_bm_res/shell.bash"
fi
