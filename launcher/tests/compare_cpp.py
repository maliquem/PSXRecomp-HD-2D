r"""Plan section 4: runs each --selftest on the old C++ launcher and on this one
(fresh folders) and diffs the output, the exit code and the files left behind.
usage: python -I compare_cpp.py WORK_DIR RUST_BOF4_EXE RUST_WA2_EXE
Expected differences: file dates and paths holding the folder name (userdata),
BoF4's C++ naming a disc booting from a subfolder "EXE\SCPS-10089", and the
WA2 C++ having no restamp selftests."""
import os, shutil, subprocess, sys, struct, time

S = sys.argv[1]
RS = {"bof4": sys.argv[2], "wa2": sys.argv[3]}
EXES = {
    "bof4": {"cpp": r"K:\src\BreathOfFire4Recomp\build-dev\WyrmbreathIV_Launcher.exe", "rs": RS["bof4"]},
    "wa2": {"cpp": r"K:\src\WildARMs2Recomp\build-launcher\SavageArms2_Launcher.exe", "rs": RS["wa2"]},
}
CUES = {
    "bof4": r"K:\src\Breath of Fire IV (USA)\Breath of Fire IV (USA).cue",
    "wa2": r"K:\src\WildARMs2Recomp\Wild Arms - 2nd Ignition (Japan) (Disc 1) (Rev 1).cue",
}


def run(exe, args):
    p = subprocess.run([exe] + args, capture_output=True, timeout=300)
    return p.returncode, p.stdout.decode("utf-8", "replace").replace("\r\n", "\n")


def tree(d):
    out = {}
    for root, dirs, files in os.walk(d):
        for f in files:
            p = os.path.join(root, f)
            out[os.path.relpath(p, d)] = (open(p, "rb").read(), int(os.stat(p).st_mtime))
        for x in dirs:
            out[os.path.relpath(os.path.join(root, x), d) + "\\"] = (b"<dir>", 0)
    return out


def fresh(name):
    d = os.path.join(S, "st", name)
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    return d


def pst(path, h, mtime):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    b = bytearray(b"\x5a" * 64)
    b[:4] = b"BXSP"
    b[16:20] = struct.pack("<I", h)
    open(path, "wb").write(b)
    os.utime(path, (mtime, mtime))


def saves(d):
    t = int(time.time()) - 86400
    pst(os.path.join(d, "Saves", "a.pst"), 0x11111111, t)
    pst(os.path.join(d, "Saves", "SCPH1001", "b.pst"), 0x22222222, t)
    pst(os.path.join(d, "Saves", "c.pst"), 0x99999999, t)
    pst(os.path.join(d, "Saves", "d.pst"), 0xABCDEF01, t)
    open(os.path.join(d, "update_manifest.txt"), "w").write("codegen_hash=ABCDEF01\nrestamp_from=11111111,22222222\n")


bad = 0
for game, exes in EXES.items():
    cases = [
        ("disc", lambda d: [CUES[game]]),
        ("disc-other", lambda d: [CUES["wa2" if game == "bof4" else "bof4"]]),
        ("disc-missing", lambda d: [d + r"\none.cue"]),
        ("userdata", lambda d: ["--game-dir", d]),
        ("restamp", lambda d: [d]),
        ("restamp-dir", lambda d: (saves(d), [d + r"\Saves", "--game-dir", d])[1]),
    ]
    for name, args in cases:
        res = {}
        for side, exe in exes.items():
            d = fresh(f"{game}-{name}-{side}")
            what = name.split("-")[0] if name.startswith("disc") else name
            rc, out = run(exe, ["--selftest", what] + args(d))
            out = out.replace(d, "<D>")
            res[side] = (rc, out, tree(d))
        (rc1, o1, t1), (rc2, o2, t2) = res["cpp"], res["rs"]
        same = rc1 == rc2 and o1 == o2 and t1 == t2
        print(f"{'same' if same else 'DIFF'} {game} {name} rc={rc1}/{rc2}")
        if not same:
            bad += 1
            if o1 != o2:
                print("  cpp:", o1.strip().replace("\n", "\n       "))
                print("  rs: ", o2.strip().replace("\n", "\n       "))
            for k in sorted(set(t1) | set(t2)):
                if t1.get(k) != t2.get(k):
                    a, b = t1.get(k), t2.get(k)
                    print(f"  file {k}: cpp={a[0][:120] if a else None}{' mtime ' + str(a[1]) if a else ''} rs={b[0][:120] if b else None}{' mtime ' + str(b[1]) if b else ''}")
print("differences:", bad)
