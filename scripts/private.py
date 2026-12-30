"""Looks for names, company, paths and devices inside .mpp files, before any of them is committed.

    python private.py <file.mpp>... [--word <another word>]...

The words come from this computer (user, computer, git name and address, folders), so none stands here.
Every stream is searched whole, also where the container scatters it, in both ways text is stored.
Prints what kind of thing was found and where, and ends with 1 if anything was.
"""
import os, re, struct, subprocess, sys

def streams(data):
    """The streams of a compound file (MS-CFB) as {path: bytes}."""
    if data[:8] != b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1": raise ValueError("not a compound file")
    size, mini = 1 << struct.unpack_from("<H", data, 30)[0], 1 << struct.unpack_from("<H", data, 32)[0]
    root, cutoff, mfat, _, dif, ndif = struct.unpack_from("<I4xIIIII", data, 48)
    sector = lambda n: data[(n + 1) * size:(n + 2) * size]
    fats = list(struct.unpack_from("<109I", data, 76))
    while dif < 0xFFFFFFFA and ndif:
        more = struct.unpack(f"<{size // 4}I", sector(dif)); fats += more[:-1]; dif = more[-1]; ndif -= 1
    fat = [x for n in fats if n < 0xFFFFFFFA for x in struct.unpack(f"<{size // 4}I", sector(n).ljust(size, b"\xff"))]
    def chain(n, table):
        out, seen = [], set()
        while n < 0xFFFFFFFA and n < len(table) and n not in seen: seen.add(n); out.append(n); n = table[n]
        return out
    join = lambda n: b"".join(sector(x) for x in chain(n, fat))
    entries = join(root); small = join(mfat); minifat = struct.unpack(f"<{len(small) // 4}I", small)
    items = [entries[i:i + 128] for i in range(0, len(entries), 128)]
    pool, out = join(struct.unpack_from("<I", items[0], 116)[0]), {}
    def walk(n, path):
        if n >= len(items): return
        e = items[n]; name = e[:max(struct.unpack_from("<H", e, 64)[0] - 2, 0)].decode("utf-16le", "replace")
        left, right, child = struct.unpack_from("<III", e, 68); start, length = struct.unpack_from("<IQ", e, 116)
        walk(left, path); walk(right, path)
        if e[66] == 1: walk(child, path + name + "/")
        elif e[66] == 2:
            out[path + name] = (b"".join(pool[x * mini:(x + 1) * mini] for x in chain(start, minifat)) if length < cutoff else join(start))[:length]
    walk(struct.unpack_from("<I", items[0], 76)[0], "")
    return out

# The folder our test plans were made in, a path every .mpp of ours holds, and the one in the blank file. They say nothing about anyone.
NEUTRAL = ("c:\\users\\public\\opx-test-plans\\", "c:\\users\\public\\documents\\")

def words(extra):
    git = lambda k: subprocess.run(["git", "config", k], capture_output=True, text=True).stdout.strip()
    found = {os.environ.get("USERNAME"), os.environ.get("COMPUTERNAME"), os.environ.get("USERDOMAIN"), git("user.name"), git("user.email"), *git("user.name").split(), git("user.email").split("@")[-1].split(".")[0]}
    found |= {p for p in os.getcwd().replace("\\", "/").split("/") if len(p) > 3 and p.lower() not in ("users", "documents")} | set(extra)
    return {w for w in found if w and len(w) > 2}

PATTERNS = {"a path": r"\b[A-Za-z]:\\(?:[\w .$-]+\\)+", "a network name": r"\\\\[\w.-]+\\[\w$-]+", "an address": r"[\w.+-]+@[\w-]+\.[a-z]{2,}", "a printer": r"(?i)winspool|onenote|\bHP \w+|canon|epson|brother|print to pdf"}

if __name__ == "__main__":
    args = sys.argv[1:]; extra = [args[i + 1] for i, a in enumerate(args) if a == "--word"]
    files = [a for i, a in enumerate(args) if a != "--word" and (i == 0 or args[i - 1] != "--word")]
    # Numbered: words that begin with the same letter must not take each other's place.
    kinds = {f"one of your words (number {i}, {w[0]}...)": re.escape(w) for i, w in enumerate(sorted(words(extra)))} | PATTERNS; bad = 0
    for f in files:
        data = open(f, "rb").read()
        # Anything but a compound file, the XML for one, is searched as it stands.
        for name, b in (streams(data) if data[:4] == b"\xd0\xcf\x11\xe0" else {"the file": data}).items():
            texts = [b.decode("latin-1"), b.decode("utf-16le", "ignore"), b[1:].decode("utf-16le", "ignore")]
            for kind, p in kinds.items():
                hits = [m for t in texts for m in re.finditer(p, t, re.I)]
                if kind == "a path": hits = [m for m in hits if m.group().lower() not in NEUTRAL]
                if kind == "an address": hits = [m for m in hits if not m.group().endswith(("@example.com",))]
                if hits: bad += 1; print(f"{os.path.basename(f)}: {kind} in {name!r}, {len(hits)}x")
    print("clean" if not bad else f"{bad} findings"); sys.exit(bool(bad))
