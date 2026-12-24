# Safe look: every "forbidden" line below only prints help or a version if a rule fails.
import subprocess
def rc(*a):
    p = subprocess.run(a, env={}, capture_output=True, timeout=20, text=True)
    return p.returncode, (p.stdout + p.stderr).strip()[:60].replace("\n", " ")
D = "/nowhere/Library/Application Support/CloudDocs/none.db"
print("-- must be stopped (-9)")
for a in (["/usr/bin/brctl", "--help", "status"], ["/usr/bin/brctl", "--help", "dump"],
          ["/usr/bin/fileproviderctl", "--help", "dump"], ["/usr/bin/sqlite3", "-version", D]):
    print(a[1:], rc(*a))
print("-- must run")
for a in (["/usr/bin/brctl", "--help"], ["/usr/bin/fileproviderctl", "--help"], ["/usr/bin/sqlite3", ":memory:", "select 7"],
          ["/bin/zsh", "-c", "echo zsh"], ["/bin/bash", "-c", "echo bash"], ["/usr/bin/ssh", "-V"], ["/usr/bin/sudo", "-V"], ["/usr/bin/git", "--version"]):
    print(a, rc(*a))
