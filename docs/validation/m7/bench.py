"""Run on a disposable, unlocked Windows desktop. See README.md."""
import subprocess, time, tempfile, concurrent.futures, sys
from pathlib import Path

out=Path(__file__).parent
with tempfile.TemporaryDirectory(prefix="anova-m7-bench-") as temp:
    base=Path(temp)
    root=base/"Entries"
    root.mkdir()
    start=0
    for count in (10000,100000,1000000):
        def create(worker):
            for i in range(start+worker,count,8):
                with (root/f"{i:07}{'hit' if i%25==0 else 'miss'}.txt").open("xb"):
                    pass
        before=time.monotonic()
        with concurrent.futures.ThreadPoolExecutor(8) as pool:
            list(pool.map(create,range(8)))
        print(count,"creation seconds",time.monotonic()-before,flush=True)
        start=count
        subprocess.run([sys.executable,str(out/"measure.py"),str(root),str(count)],check=True)
