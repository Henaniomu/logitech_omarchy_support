#!/usr/bin/env python3
"""Read-only HID++ 2.0 probe: ping + feature table. Writes only query reports."""
import os, select, sys, glob, time

SW = 0x0A

def rd_uevent(n):
    d = {}
    try:
        for l in open(f"/sys/class/hidraw/{n}/device/uevent"):
            k, _, v = l.strip().partition("=")
            d[k] = v
    except OSError:
        pass
    return d

def req(fd, idx, feat, func, params=b"", timeout=0.4):
    pkt = bytearray(20)
    pkt[0] = 0x11; pkt[1] = idx; pkt[2] = feat; pkt[3] = (func << 4) | SW
    pkt[4:4 + len(params)] = params
    os.write(fd, bytes(pkt))
    end = time.time() + timeout
    while time.time() < end:
        r, _, _ = select.select([fd], [], [], max(0, end - time.time()))
        if not r:
            break
        data = os.read(fd, 64)
        if len(data) < 7 or data[0] not in (0x10, 0x11, 0x12):
            continue
        if data[1] != idx:
            continue
        if data[2] == 0xFF and data[3] == feat:   # HID++ 2.0 error
            return ("err", data[5])
        if data[2] == 0x8F:                         # HID++ 1.0 error
            return ("err10", data[5])
        if data[2] == feat and data[3] == ((func << 4) | SW):
            return ("ok", data[4:])
    return None

def feature_index(fd, idx, fid):
    r = req(fd, idx, 0x00, 0, bytes([fid >> 8, fid & 0xFF]))
    if r and r[0] == "ok" and r[1][0] != 0:
        return r[1][0]
    return None

def probe(path):
    n = os.path.basename(path)
    info = rd_uevent(n)
    print(f"\n=== {path}  {info.get('HID_NAME')}  {info.get('HID_ID')}")
    try:
        fd = os.open(path, os.O_RDWR | os.O_NONBLOCK)
    except OSError as e:
        print("  open failed:", e); return
    try:
        for idx in (0xFF, 1, 2, 3, 4, 5, 6):
            try:
                r = req(fd, idx, 0x00, 1, b"\x00\x00\x5A")
            except OSError as e:
                print(f"  idx {idx:#04x}: write failed ({e.strerror})")
                if idx == 0xFF:
                    break
                continue
            if r is None:
                continue
            if r[0] != "ok":
                print(f"  idx {idx:#04x}: {r}")
                continue
            print(f"  idx {idx:#04x}: HID++ {r[1][0]}.{r[1][1]} ping ok")
            fs = feature_index(fd, idx, 0x0001)
            if fs is None:
                continue
            cnt = req(fd, idx, fs, 0)
            count = cnt[1][0] if cnt and cnt[0] == "ok" else 0
            print(f"    feature count: {count}")
            for i in range(count + 1):
                f = req(fd, idx, fs, 1, bytes([i]))
                if f and f[0] == "ok":
                    fid = (f[1][0] << 8) | f[1][1]
                    print(f"      [{i:2d}] {fid:#06x} type={f[1][2]:#04x} ver={f[1][3]}")
            # device name (0x0005)
            ni = feature_index(fd, idx, 0x0005)
            if ni:
                c = req(fd, idx, ni, 0)
                ln = c[1][0] if c and c[0] == "ok" else 0
                name = b""
                while len(name) < ln:
                    p = req(fd, idx, ni, 1, bytes([len(name)]))
                    if not p or p[0] != "ok":
                        break
                    name += bytes(p[1]).split(b"\0")[0] or b""
                    if len(bytes(p[1]).split(b"\0")[0]) == 0:
                        break
                print("    name:", name.decode(errors="replace"))
    finally:
        os.close(fd)

if __name__ == "__main__":
    for p in sorted(glob.glob("/dev/hidraw*")):
        if rd_uevent(os.path.basename(p)).get("HID_ID", "").upper().startswith("0003:0000046D"):
            probe(p)
