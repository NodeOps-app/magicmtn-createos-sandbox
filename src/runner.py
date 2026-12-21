"""Execute inside a CreateOS guest. Keep draining both pipes after reaching the cap."""
import json
import os
import pwd
import selectors
import signal
import subprocess
import sys
import time

timeout, limit, argv = json.loads(sys.argv[1])
user = pwd.getpwnam("sandbox")
if os.geteuid() == 0:
    os.initgroups(user.pw_name, user.pw_gid)
    os.setgid(user.pw_gid)
    os.setuid(user.pw_uid)
if os.geteuid() != user.pw_uid or not user.pw_uid:
    raise RuntimeError("expected non-root sandbox user")
os.environ.update(HOME=user.pw_dir, USER=user.pw_name, LOGNAME=user.pw_name)
os.chdir("/computer")
start = time.monotonic()
deadline = start + timeout / 1000
out = {"stdout": bytearray(), "stderr": bytearray()}
truncated = timed_out = False
with selectors.DefaultSelector() as poll:
    proc = subprocess.Popen(argv, start_new_session=True, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    try:
        poll.register(proc.stdout, selectors.EVENT_READ, "stdout")
        poll.register(proc.stderr, selectors.EVENT_READ, "stderr")
        while poll.get_map():
            left = deadline - time.monotonic()
            if left <= 0:
                raise subprocess.TimeoutExpired(argv[0], timeout)
            for key, _ in poll.select(left):
                data = os.read(key.fd, 65536)
                if not data:
                    poll.unregister(key.fd)
                    continue
                buf = out[key.data]
                room = limit - len(buf)
                truncated |= len(data) > room
                buf.extend(data[:room])
        proc.wait(timeout=max(0, deadline - time.monotonic()))
    except subprocess.TimeoutExpired:
        timed_out = True
        try:
            os.killpg(proc.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        proc.wait()
    finally:
        proc.stdout.close()
        proc.stderr.close()
for key, buf in out.items():
    data = buf.decode(errors="replace").encode()
    truncated |= len(data) > limit
    out[key] = data[:limit].decode(errors="ignore")
print(json.dumps(dict(out, timed_out=timed_out, truncated=truncated,
                      elapsed_ms=int((time.monotonic()-start)*1000),
                      exit_code=None if timed_out else proc.returncode)))
