"""Local integration test of the pinned MIT Open Mapple packer. No boot output."""
import json
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

tools = Path("../port-references/mapple_build/tools").resolve()
rev = "33366bc83038e7c2edb37cd669444f9345259cbd"
if not __debug__:
    sys.exit("Run without Python optimization")
if subprocess.check_output(["git", "-C", tools, "rev-parse", "HEAD"], text=True).strip() != rev:
    sys.exit("Unexpected mapple_build revision")
subprocess.run(["git", "-C", tools, "diff", "--exit-code", rev, "--",
                "adt.py", "mkpayload.py"], check=True)
sys.path.insert(0, str(tools))
import mkpayload as pack

evidence = Path("out/evidence.json")
ctl = ["cargo", "run", "--quiet", "--locked", "--"]
audit = subprocess.run(ctl + ["memory", evidence], stdout=subprocess.DEVNULL)
assert audit.returncode == 2, "expected validated recovery evidence with placement blocked"
hardware = json.loads(evidence.read_bytes())["hardware"]
dram, = hardware["memory"]
base = dram["base"]
block = hardware["recovery_mblocks"]["kernel_addr_mb"]
lo, hi = block["base"], block["base"] + block["size"]

# Exercise only the upstream DRAM_BASE hypothesis, never emit an image.
root = pack.adt.Node()
root.props = [("name", 0, b"device-tree\0")]
chosen = pack.adt.Node()
chosen.props = [("name", 0, b"chosen\0"),
                ("dram-base", 0, struct.pack("<Q", base)),
                ("dram-size", 0, struct.pack("<Q", dram["size"]))]
root.children = [chosen]
blob = pack.adt.serialize(root)


def check(kernel, tree):
    subprocess.run(ctl + ["kernel-check", kernel], check=True)
    data, info = pack.build(kernel, tree, "host-test-only")
    magic, version, count = struct.unpack_from("<8sII", data)
    assert (magic, version) == (b"MAPPLEPL", 1)
    virt, pc, off, length, end, phys, size = struct.unpack_from("<7Q", data, 16)
    assert (phys, size) == (base, dram["size"])
    assert data[off:off+length] == blob
    source = bytearray(kernel.read_bytes())
    image = pack.parse_macho(source)
    pack.apply_chained_fixups(source, image)
    segments = [s for s in image["segs"] if s["vmsize"]]
    assert count == len(segments) and pc == image["entry"]
    assert end == max(s["vmaddr"] + s["vmsize"] for s in segments)
    collisions = []
    for i, seg in enumerate(segments):
        va, span, pos, n = struct.unpack_from("<4Q", data, 0x2a8 + 32*i)
        assert (va, span, n) == (seg["vmaddr"], seg["vmsize"], seg["filesize"])
        assert pos + n <= off and n <= span and va >= virt
        start = seg["fileoff"]
        assert data[pos:pos+n] == source[start:start+n]
        dest = base + (va - virt)
        if dest < hi and lo < dest + span:
            collisions.append(seg["name"])
    print(f"{kernel}: {count} segments, {info['fixups']} fixups, "
          f"entry offset {pc-virt:#x}, kernel_addr_mb overlaps {collisions}")
    assert "__TEXT_EXEC" in collisions, "reassess changed recovery collision"
    assert lo <= base + (pc - virt) < hi


with tempfile.TemporaryDirectory() as tmp:
    tree = Path(tmp) / "fixture.adt"
    tree.write_bytes(blob)
    for name in ("cannong-kernel", "cannong-kernel.unstripped"):
        check(Path("out") / name, tree)
