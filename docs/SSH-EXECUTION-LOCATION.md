# Outbound SSH: apply the policy where a command runs

`bashmac pilot remote` is an **opt-in client for one explicitly enrolled direct SSH destination** in this source build. It does not redefine `ssh`, change terminal apps or installed software, discover hosts on a network, install remote software or modify SSH servers. No production or new remote host was contacted to build or test it. The inbound `bashmac-ssh` adapter is a different program entry point.

## What to run

Build with `cargo build --release --offline`. Use the resulting local binary:

```sh
tmp/target/release/bashmac pilot remote /absolute/local/enrolled.profile probe
tmp/target/release/bashmac pilot remote /absolute/local/enrolled.profile run -- 'uname -s'
tmp/target/release/bashmac pilot remote /absolute/local/enrolled.profile shell
```

`run` takes **one** remote-command string, matching OpenSSH's wire interface (not an argv stream). Quote the string in the calling shell so its expansions happen on the desired host. The client does not evaluate it locally. Linux gets that exact string, or an ordinary no-command session for `shell`. On an enrolled Darwin host the fixed remote launcher receives the string as **one** argument to supervised `/bin/zsh -f -c`; a shell session starts supervised zsh. It is not the user's existing remote login startup environment. With no terminal on stdin, `shell` defaults to a pipe. Use `shell --tty` or `run --tty -- '...'` when deliberately requesting a PTY. Without a PTY stdin, stdout, stderr and exit status stay separate; as with native SSH, PTY allocation changes stream behavior.

Redirections, local expansions and local pipeline stages still execute in the **calling** process. Use a covered local launcher for those. OpenSSH's local process also inherits BashMac's no-materialization policy here; that OS setting does **not** cross a network. VNC and RDP do not move code execution to the viewer's OS.

## Enrollment contract  -  not a command to enroll a real machine

The two full, non-secret example records are in [tests/examples/ssh-profiles](../tests/examples/ssh-profiles). Make an enrollment only for an account and endpoint that has already been authorized. The record is a private, ordinary, local file (mode 0600). Supply its absolute path; do not put it in iCloud. A valid record contains the expected OS, destination, user, port, dedicated exact **already-validated** host public key pin in native known_hosts format, and the path to the already-authorized SSH identity or identity selector. Both referenced files must be owned by the current user and not writable by group/others. BashMac never opens the identity file to inspect its contents. The native SSH client performs key authentication; a specific public identity can select an already-unlocked agent identity where supported. No credential copying, host-key acquisition or automatic trust occurs.

For port 22 the dedicated known_hosts file names exactly the enrolled host; otherwise it names `[host]:port`. One exact pin only, no wildcard, alternate identities, DNS trust or TOFU. Bind the expected target/account and pin through an independent, trusted enrollment process; do not accept an unexpected key reported by an endpoint. This limited implementation permits a direct IPv4 address or simple DNS name; no IPv6 literal, host aliases with expansions, custom ProxyJump/ProxyCommand, port forwarding, certificates-as-host-pins or password prompt. It does not import arbitrary `~/.ssh/config` or invoke arbitrary commands from an enrollment file. Simple absolute paths without whitespace or SSH substitution characters are required in this first adapter. Existing SSH profiles that need other capabilities remain unchanged and **unverified**.

For an already installed **remote** macOS BashMac, the administrator additionally specifies the fixed, materialized remote package directory, expected version and locally approved binary SHA-256. Do not learn the *expected* hash from the endpoint during the check: it must represent the separately approved artifact. Child launch links must have been staged for this same binary. This preview supports a non-root Darwin account and its own package, not a remote root deployment. Linux root accounts do not acquire any macOS translation or new privilege.

On each operation the client performs independent fixed, noninteractive, bounded probes. Each SSH connection, including final dispatch, uses the same enrolled host/account/port and strict pin verification. There is no reusable "trusted OS" cache:

1. Query only `/usr/bin/uname -s`. A single label must exactly match the local enrollment: neither an OS label nor a host name gives authorization.
2. Expected Linux: dispatch original text, no macOS translation.
3. Expected Darwin: check UID and native stat of the fixed root, executable and private staged entry directory. Reject wrong file types, inappropriate modes/owners or a root account. Compare the approved digest **before running the target executable**. Check its exact version and then ask a separate child of the remote launcher for its actual Darwin I/O policy. The target launcher internally verifies its complete link set.
4. Only after all checks does the final native SSH invocation start the requested target operation. A changed pin, timeout, unexpected OS, failed hash, missing package or failed canary never triggers an unguarded fallback, installation or root escalation. Operational/authentication failure before an OS is known means capability unknown. A known Darwin installation failing verification is explicitly **not protected**.

The account/endpoint and remote OS must already be trusted for their normal work. The check is cooperative integrity/version/capability verification, not attestation against an actively dishonest server, another administrator with authority to replace files, or changes between connections. Planned host-key rotation or version upgrades require explicit reenrollment. No real profile was created or used in testing.

## Evidence, not global coverage

A temporary loopback harness (with its own server, credentials, single-pin files and guard package, discarded afterwards) was used with the native OpenSSH client. In the tested run:

- A simulated Linux endpoint got the original remote command bytes, stdin, stderr and nonzero exit code; ordinary shell dispatch sent no substitute command.
- The Darwin fixture actually used the built native binary and checked its owner/type/mode, SHA-256, version and a new child's no-hydration setting. Nested quotes and a literal dollar sign survived transport, a native command translated correctly, a Linux-only command was refused by the **remote** guard, and a piped session preserved stdin, and an explicit PTY worked without a terminal GUI.
- A different host key, unexpected/unknown OS, missing package, differing target package digest/version and a deliberately unsatisfied child-policy contract never dispatched the requested command.

The Linux OS response is synthetic, not a test against a live Linux machine. The Darwin guard, OpenSSH transport, host-key checking, client and child process are real. No live inbound sshd or remote profile changed. A different Mac is **not covered** until its administrator authorizes and prepares its guard and the actual account/route passes acceptance.

Native reference: OpenSSH [ssh(1)](https://man.openbsd.org/ssh.1) and [ssh_config(5)](https://man.openbsd.org/ssh_config.5).
