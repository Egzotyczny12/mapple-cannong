"""Local integration test of the pinned MIT Open Mapple packer. No boot output."""
import json
import secrets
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
                "adt.py", "mkpayload.py", "mkadt.py"], check=True)
sys.path.insert(0, str(tools))
import mkpayload as pack

evidence = Path("out/evidence.json")
ctl = ["cargo", "run", "--quiet", "--locked", "--"]
audit = subprocess.run(ctl + ["memory", evidence], stdout=subprocess.DEVNULL)
assert audit.returncode == 2, "expected validated recovery evidence with placement blocked"
observation = json.loads(evidence.read_bytes())
hardware = observation["hardware"]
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


def check_fdt(shim):
    """Run the pinned shim parser only on dtc-generated, host-local fixtures."""
    import ctypes as c
    import mmap
    import shutil

    dtc = shutil.which("dtc") or "out/dtc/usr/bin/dtc"
    subprocess.run(["cc", "-shared", "-fPIC", "fdt.c", "holes.c", "-o", "parser.so"],
                   cwd=shim, check=True)
    lib = c.CDLL(str((shim / "parser.so").resolve()))
    word = c.c_uint64
    pair = word * 2
    spans = (pair * 48)()
    lib.fdt_chosen_u64.argtypes = [c.c_void_p, c.c_char_p, c.POINTER(word)]
    lib.fdt_reserved.argtypes = [c.c_void_p, c.POINTER(pair), c.c_int]
    lib.mem_holes.argtypes = [c.c_void_p, word, word, word, word, c.POINTER(pair)]
    initrd = hardware["recovery_initrd"]
    start, stop = initrd["start"], initrd["end_exclusive"]
    fixed = hardware["fixed_reservations"]
    expected = sorted((r["base"], r["base"] + r["size"]) for r in fixed)
    nodes = [f'block@{a:x} {{ reg = /bits/ 64 <{a} {b-a}>; }};' for a, b in expected]
    nodes += [f'dynamic{i} {{ size = /bits/ 64 <{r["size"]}>; }};'
              for i, r in enumerate(hardware["dynamic_reservations"])]

    def fixture(width, a, b):
        source = f"""/dts-v1/;
        / {{
            #address-cells = <2>;
            #size-cells = <2>;
            chosen {{
                linux,initrd-start = /bits/ {width} <{a}>;
                linux,initrd-end = /bits/ {width} <{b}>;
            }};
            reserved-memory {{
                #address-cells = <2>;
                #size-cells = <2>;
                ranges;
                {' '.join(nodes)}
            }};
        }};"""
        raw = subprocess.check_output([dtc, "-I", "dts", "-O", "dtb"], input=source.encode())
        storage = mmap.mmap(-1, len(raw))
        storage[:] = raw
        return (c.c_char * len(raw)).from_buffer(storage)

    for width, a, b in [(64, start + 2**32, stop + 2**32), (16, 1, 2),
                        (initrd["property_bytes"] * 8, start, stop)]:
        tree = fixture(width, a, b)
        for key, value in [(b"linux,initrd-start", a), (b"linux,initrd-end", b)]:
            out = word()
            ok = lib.fdt_chosen_u64(tree, key, c.byref(out))
            assert ok == (width in (32, 64))
            if ok:
                assert out.value == value
    assert lib.fdt_reserved(tree, spans, len(expected)-1) == -1
    n = lib.fdt_reserved(tree, spans, len(spans))
    assert n == len(expected) and sorted(map(tuple, spans[:n])) == expected
    # The host pointer is outside simulated DRAM. No physical DTB is modeled.
    limit = base + dram["size"]
    assert c.addressof(tree) > limit
    n = lib.mem_holes(tree, start, stop, base, limit, spans)
    assert 0 < n <= len(spans)
    holes = list(map(tuple, spans[:n]))
    assert all(base <= a < b <= limit and (a | b) % 16384 == 0 for a,b in holes)
    assert all(x[1] < y[0] for x,y in zip(holes, holes[1:]))
    for lo_addr, hi_addr in expected + [(start, stop)]:
        assert any(a <= lo_addr and b >= hi_addr for a,b in holes)
    print(f"Shim FDT: {len(expected)} fixed ranges and initrd covered by {n} merged holes")


def measure_reference(tmp):
    """Link the SPACED reference for sizing only. Never run or emit a raw Image."""
    repo = Path("../port-references/mapple_loader").resolve()
    pinned = "c716e66bb5f742caed897a6b8751cd95e1b1fb00"
    # Compile only tracked input from the pinned tree, excluding local overrides.
    shim = tmp / "shim"
    shim.mkdir()
    files = subprocess.check_output(
        ["git", "-C", repo, "ls-tree", "--name-only", pinned + ":shim"], text=True)
    for name in files.splitlines():
        if name.endswith((".h", ".c", ".S", ".ld")):
            (shim / name).write_bytes(subprocess.check_output(
                ["git", "-C", repo, "show", f"{pinned}:shim/{name}"]))
    check_fdt(shim)
    loader = subprocess.check_output(
        ["git", "-C", repo, "show", pinned + ":mtk/loader/mtkloader.c"], text=True)
    kernel_pa = next(int(line.split()[2].removesuffix("ULL"), 0)
                     for line in loader.splitlines() if line.startswith("#define KERNEL_PA "))
    assert kernel_pa == lo
    # Match build-spaced.sh object order and ABI, stop at the ELF link.
    objects = []
    for src in "start.S mt6781.c console.c fdt.c holes.c identity.c loader.c bootrec.c".split():
        obj = Path(src).with_suffix(".o")
        subprocess.run(["clang", "--target=aarch64-none-elf", "-O2", "-ffreestanding",
                        "-nostdlib", "-fno-pic", "-mgeneral-regs-only", "-mstrict-align",
                        "-fno-stack-protector", "-DMT6781_SHIM", "-DSPACED",
                        "-c", src, "-o", obj], cwd=shim, check=True)
        objects.append(obj)
    subprocess.run(["ld.lld", "-T", "shim.ld", "--build-id=none", "-N", *objects,
                    "-o", "shim.elf"], cwd=shim, check=True)
    symbols = subprocess.check_output(["llvm-nm", "--defined-only", "shim.elf"],
                                      cwd=shim, text=True)
    addr = {name: int(value, 16) for value, _, name in
            (line.split() for line in symbols.splitlines())}
    assert addr["_head"] == 0
    assert addr["_stack_top"] - addr["_bss_end"] == 0x8000
    assert addr["_end"] - addr["_sec_stacks"] == 8 * 4096
    assert addr["_stack_top"] <= addr["_sec_stacks"]
    assert kernel_pa + addr["_end"] <= hi
    return kernel_pa + addr["_end"]


def check(kernel, tree, resident_end):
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
    first = min(s["vmaddr"] for s in segments) - virt + base
    top = ((base + end - virt + length + 0x3fff) & ~0x3fff) + 0x4000
    print(f"Reference shim end {resident_end:#x}, first segment {first:#x}, "
          f"fixture top including boot args {top:#x}")
    assert resident_end <= first < top <= hi
    fixed = hardware["fixed_reservations"]
    assert all(r["base"] >= top or r["base"] + r["size"] <= base for r in fixed)
    # loader.c checks the whole managed window when phys_base is unchanged.
    # Even though the fixture leaves the payload intact, this guard rejects it.
    rd = hardware["recovery_mblocks"]["ramdisk_addr_mb"]
    assert top <= rd["base"] and len(data) <= rd["size"]
    assert rd["base"] + len(data) > phys and rd["base"] < phys + size
    print("Full-DRAM fixture would fail upstream ramdisk overlap guard")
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


def board_fixture(start, limit):
    """Host-only MT6853 board subset using the pinned MIT mkadt primitives."""
    from mkadt import node, u32, u64, cstr, SOC_BASE, PANIC_LOG_SIZE
    panic = limit - PANIC_LOG_SIZE
    assert start < panic and panic % 16384 == 0
    chosen_node = node("chosen", [
        ("random-seed", secrets.token_bytes(64)),
        ("dram-base", u64(start)), ("dram-size", u64(panic-start)),
        ("embedded-panic-log-size", u32(PANIC_LOG_SIZE))], [node("memory-map")])
    pram = node("pram", [("reg", u64(panic, PANIC_LOG_SIZE))])
    hz = hardware["timer_frequency_fdt"]
    assert hz == 13000000 and hardware["boot_cpuid_phys_header"] == 0
    cores = hardware["cpus"]
    assert len(cores) == 8
    cpu_nodes = []
    for i, cpu in enumerate(cores):
        assert cpu["affinity"] == i << 8
        assert cpu["compatible"] == ("arm,cortex-a55" if i < 6 else "arm,cortex-a76")
        cpu_nodes.append(node(f"cpu{i}", [
            ("device_type", cstr("cpu")), ("compatible", cstr(cpu["compatible"])),
            ("reg", u32(cpu["affinity"])), ("cpu-id", u32(i)),
            ("cluster-id", u32(0)), ("cluster-type", u32(0)),
            ("die-cluster-id", u32(0)), ("cluster-core-id", u32(i)),
            ("state", cstr("stopped" if i else "running")),
            ("timebase-frequency", u32(hz)), ("fixed-frequency", u32(hz))]))
    cpus = node("cpus", [("#address-cells", u32(1)), ("#size-cells", u32(0))], cpu_nodes)
    dist, redist = hardware["gic_reg"][:2]
    regs = (dist["base"], dist["size"], redist["base"], redist["size"])
    assert regs == (0xc000000, 0x40000, 0xc040000, 0x200000)
    timer = hardware["timer_interrupts"][6:9]
    assert timer == [1, 11, 4]
    gic = node("gic", [
        ("AAPL,phandle", u32(1)), ("compatible", cstr("arm,gic-v3")),
        ("interrupt-controller", b""), ("#interrupt-cells", u32(2)),
        ("virtual-timer-intid", u32(16 + timer[1])),
        ("reg", u64(regs[0]-SOC_BASE, regs[1], regs[2]-SOC_BASE, regs[3]))])
    io = node("arm-io", [
        ("device_type", cstr("mt6853")), ("compatible", cstr("mediatek,mt6853") + cstr("arm-io")),
        ("#address-cells", u32(2)), ("#size-cells", u32(2)),
        ("ranges", u64(0, SOC_BASE, 2**32-SOC_BASE))], [gic])
    board = node("device-tree", [
        ("compatible", cstr("xiaomi,cannong") + cstr("mediatek,mt6853")),
        ("#address-cells", u32(2)), ("#size-cells", u32(2))],
        [chosen_node, node("defaults"), cpus, io, pram])
    return pack.adt.serialize(board)


def check_board(blob, phys, size, limit):
    decoded, consumed = pack.adt.parse(blob)
    assert consumed == len(blob)
    parts = {child.name: child for child in decoded.children}
    assert set(parts) == {"chosen", "defaults", "cpus", "arm-io", "pram"}
    log_size, = struct.unpack("<I", parts["chosen"].prop("embedded-panic-log-size"))
    assert struct.unpack("<QQ", parts["pram"].prop("reg")) == (phys+size, log_size)
    assert phys + size + log_size == limit and log_size == 1 << 20
    io = parts["arm-io"]
    gic, = io.children
    assert gic.name == "gic"
    _, bus, _ = struct.unpack("<3Q", io.prop("ranges"))
    d, ds, r, rs = struct.unpack("<4Q", gic.prop("reg"))
    assert (bus+d, ds, bus+r, rs) == (0xc000000, 0x40000, 0xc040000, 0x200000)
    assert struct.unpack("<I", gic.prop("virtual-timer-intid")) == (27,)
    cpus = parts["cpus"].children
    assert [struct.unpack("<I", n.prop("reg"))[0] for n in cpus] == list(range(0,2048,256))
    assert [n.name for n in cpus if n.prop("state") == b"running\0"] == ["cpu0"]


def emulate(kernel, shim, data, tree, rd, dtb, cpu_count):
    """Run the headless loader and a bounded XNU startup path in isolated ARM64 RAM."""
    import shutil
    sys.path.insert(0, str(Path("out/host-deps").resolve()))
    from unicorn import Uc, UC_ARCH_ARM64, UC_MODE_ARM, UC_PROT_READ
    from unicorn.arm64_const import UC_ARM64_REG_X0, UC_ARM64_REG_SP, UC_ARM64_REG_PC
    elf = shim / "headless.elf"
    if not elf.exists():
        subprocess.run(["git", "apply", str(Path("loader/headless.patch").resolve())],
                       cwd=shim, check=True)
        for src in ("loader.c", "identity.c", "fdt.c"):
            subprocess.run(["clang", "--target=aarch64-none-elf", "-O2", "-ffreestanding",
                            "-fno-pic", "-mgeneral-regs-only", "-mstrict-align",
                            "-fno-stack-protector", "-DCANNONG_HEADLESS", "-c", src],
                           cwd=shim, check=True)
        subprocess.run(["ld.lld", "-T", "shim.ld", "-e", "loader_boot", "--build-id=none",
                        "loader.o", "identity.o", "fdt.o", "-o", elf], cwd=shim, check=True)
        subprocess.run(["llvm-objcopy", "-O", "binary", elf, shim / "headless.raw"], check=True)
    symbols = subprocess.check_output(["llvm-nm", "--defined-only", elf], text=True)
    addr = {name: int(value, 16) for value, _, name in
            (line.split() for line in symbols.splitlines())}
    code = (shim / "headless.raw").read_bytes()
    virt, pc, off, length, end, phys, size = struct.unpack_from("<7Q", data, 16)
    entry, adt_pa = phys + pc - virt, phys + end - virt
    args = (adt_pa + length + 16383) & ~16383
    assert args + 16384 <= phys + size
    machine = Uc(UC_ARCH_ARM64, UC_MODE_ARM)
    from unicorn.arm64_const import UC_CPU_ARM64_MAX
    machine.ctl_set_cpu_model(UC_CPU_ARM64_MAX)
    machine.mem_map(lo, addr["_end"])
    machine.mem_write(lo, code)
    source = f"""/dts-v1/; / {{ chosen {{
        linux,initrd-start = <{rd}>;
        linux,initrd-end = <{rd+len(data)}>;
    }}; }};"""
    raw = subprocess.check_output([shutil.which("dtc") or "out/dtc/usr/bin/dtc",
                                   "-I", "dts", "-O", "dtb"], input=source.encode())
    for where, content in [(dtb,raw),(rd,data)]:
        machine.mem_map(where, (len(content)+4095)&~4095, UC_PROT_READ)
        machine.mem_write(where, content)
    # Minimal GICv3 model for the boot CPU. DT ranges place GICD at 0x0c000000
    # and GICR at 0x0c040000. TYPER affinity zero and LAST identify CPU0.
    machine.mem_map(0x0c000000, 0x40000)
    machine.mem_map(0x0c040000, 0x200000)
    machine.mem_write(0x0c040008, struct.pack("<Q", 1 << 4))
    machine.mem_map(phys, size)
    machine.mem_map(phys + size, 1 << 20)
    machine.mem_write(phys + size, bytes(1 << 20))
    # Poison the destination so skipped BSS and boot_args clearing are observable.
    machine.mem_write(phys, b"\xa5" * (args + 16384 - phys))
    machine.reg_write(UC_ARM64_REG_SP, lo + addr["_stack_top"])
    machine.reg_write(UC_ARM64_REG_X0, dtb)
    machine.emu_start(lo + addr["loader_boot"], entry, timeout=10000000)
    assert machine.reg_read(UC_ARM64_REG_PC) == entry
    assert machine.reg_read(UC_ARM64_REG_X0) == args
    ba = machine.mem_read(args, 736)
    assert struct.unpack_from("<HH",ba) == (2,2)
    assert struct.unpack_from("<4Q",ba,8) == (virt,phys,size,args+16384)
    assert ba[40:88] == bytes(48)
    assert struct.unpack_from("<QI",ba,96) == (end,length)
    assert ba[108:716] == data[72:680]
    assert struct.unpack_from("<Q",ba,728) == (size,)
    original = tree.read_bytes()
    seed = pack.adt.parse(original)[0].children[0].prop("random-seed")
    assert len(seed) == 64 and original.count(seed) == 1
    updated = bytes(machine.mem_read(adt_pa, length))
    mixed = pack.adt.parse(updated)[0].children[0].prop("random-seed")
    assert len(mixed) == 64 and mixed != seed and any(mixed)
    assert updated == original.replace(seed, mixed)
    for i in range(struct.unpack_from("<I",data,12)[0]):
        va, span, pos, n = struct.unpack_from("<4Q", data, 0x2a8 + 32*i)
        assert machine.mem_read(phys+va-virt,span) == data[pos:pos+n]+bytes(span-n)
    print("ARM64 loader reached XNU entry with verified x0, segments, ADT and headless boot args")
    syms = subprocess.check_output(["llvm-nm", "--defined-only", kernel], text=True)
    wanted = {"_segTEXTB","_cpu_tte","_cpu_ttep","_gVirtBase","_segLOWEST","_arm_init", "_start_first_cpu", "_bootstrap_pagetables",
              "_panic", "_pe_init_fiq", "_pe_identify_machine", "_serial_init", "_arm_vm_init", "_early_console_mark", "_cannong_trace", "_topology_info", "_master_cpu",
              "_gPESoCBasePhys", "_gPESoCDeviceTypeBuffer"}
    symbols = {parts[2]: int(parts[0], 16) for parts in map(str.split, syms.splitlines())
               if len(parts) == 3 and parts[2] in wanted}
    first_cpu = phys + symbols["_start_first_cpu"] - virt
    machine.emu_start(entry, first_cpu, count=2)
    assert machine.reg_read(UC_ARM64_REG_PC) == first_cpu
    import unicorn.arm64_const as arm
    from unicorn import UC_HOOK_TLB_FILL, UC_TLB_VIRTUAL, UC_PROT_ALL
    # Stop on the unique MSR SCTLR_EL1,x0 in the primary startup path.
    startup = bytes(machine.mem_read(first_cpu, 1024))
    msr = struct.pack("<I", 0xd5181000)
    assert startup.count(msr) == 1
    switch = first_cpu + startup.index(msr)
    machine.emu_start(first_cpu, switch, count=200000)
    assert machine.reg_read(UC_ARM64_REG_PC) == switch
    root_pa = phys + symbols["_bootstrap_pagetables"] - virt
    assert machine.reg_read(arm.UC_ARM64_REG_TTBR0_EL1) == root_pa
    assert machine.reg_read(arm.UC_ARM64_REG_TTBR1_EL1) == root_pa + 16384
    tcr = machine.cpr_read(3, 0, 2, 0, 2)
    assert (tcr & 63, (tcr >> 16) & 63) == (17, 17)
    assert ((tcr >> 14) & 3, (tcr >> 30) & 3) == (2, 1)

    def translate(va):
        # Read the current translation roots, including the final kernel tables.
        assert va >> 47 in (0, 0x1ffff)
        reg = arm.UC_ARM64_REG_TTBR1_EL1 if va >> 63 else arm.UC_ARM64_REG_TTBR0_EL1
        root = machine.reg_read(reg) & 0x0000ffffffffc000
        def descriptor(table, shift):
            assert phys <= table <= phys + size - 16384
            where = table + ((va >> shift) & 2047) * 8
            return struct.unpack("<Q", machine.mem_read(where, 8))[0]
        l1 = descriptor(root, 36)
        assert l1 & 3 == 3
        table = l1 & 0x0000ffffffffc000

        block = descriptor(table, 25)
        if block & 3 == 3:
            page = descriptor(block & 0x0000ffffffffc000, 14)
            assert page & 0x403 == 0x403
            return (page & 0x0000ffffffffc000) | (va & 16383)
        assert block & 0x403 == 0x401
        return (block & 0x0000fffffe000000) | (va & 0x1ffffff)

    target = symbols["_arm_init"]
    assert translate(switch) == switch
    assert translate(target) == phys + target - virt
    assert translate(end) == adt_pa
    assert translate(virt + args - phys) == args

    def fill(uc, va, access, tlb, user):
        tlb.paddr = translate(va)
        tlb.perms = UC_PROT_ALL
        return True

    machine.ctl_set_tlb_mode(UC_TLB_VIRTUAL)
    machine.hook_add(UC_HOOK_TLB_FILL, fill)
    machine.emu_start(switch, target, count=512)
    assert machine.reg_read(UC_ARM64_REG_PC) == target
    assert machine.reg_read(UC_ARM64_REG_X0) == virt + args - phys
    assert machine.cpr_read(3, 0, 1, 0, 0) & 1
    print("XNU reached virtual arm_init with translated boot_args using software TLB")
    vm_init = symbols["_arm_vm_init"]
    machine.emu_start(target, vm_init, count=2000000)
    assert machine.reg_read(UC_ARM64_REG_PC) == vm_init

    def read_symbol(name, size):
        return machine.mem_read(translate(symbols[name]), size)

    trace = read_symbol("_cannong_trace", 2056)
    used, stopped = struct.unpack_from("<II", trace)
    expected = (b"01 arm_init entered (MMU on)\n02 PE_init_platform done\n"
                b"03 ml_parse_cpu_topology done\n04 cpu_bootstrap done\n"
                b"05 kernel_startup_bootstrap done\n06 cpu_init done\n"
                b"07 entering arm_vm_init\n")
    print(trace[9:8+used].decode())
    assert not stopped and trace[9:8+used] == expected
    assert read_symbol("_gPESoCDeviceTypeBuffer", 7) == b"mt6853\0"
    assert struct.unpack("<Q", read_symbol("_gPESoCBasePhys", 8)) == (0x1000000,)
    topology = struct.unpack("<5I", read_symbol("_topology_info", 20))
    print("Topology:", topology)
    assert topology == (1, cpu_count, cpu_count - 1, 1, 0)
    assert struct.unpack("<I", read_symbol("_master_cpu", 4)) == (0,)
    from unicorn import UC_HOOK_INSN
    # Implement the architectural address translation instruction in software
    # and model only the boot-CPU GIC state reached in pe_init_fiq.
    def sys_instruction(uc, reg, insn, user):
        key = (insn.op0, insn.op1, insn.crn, insn.crm, insn.op2)
        if key == (1, 0, 7, 8, 0):
            pa = translate(uc.reg_read(reg))
            uc.reg_write(arm.UC_ARM64_REG_PAR_EL1, pa & ~4095)
            return 1
        return 0
    machine.hook_add(UC_HOOK_INSN, sys_instruction, None, 1, 0, arm.UC_ARM64_INS_SYS)
    machine.hook_add(UC_HOOK_INSN, sys_instruction, None, 1, 0, arm.UC_ARM64_INS_SYSL)

    gic_start = symbols["_pe_init_fiq"]
    gic_end = symbols["_pe_identify_machine"]
    # This initialization path only reads ICC_SRE/ICC_CTLR and writes those
    # values plus BPR1, PMR, and IGRPEN1. Unicorn cannot execute those MRS/MSR
    # instructions. They do not control this path's branches, so replace only
    # these CPU-interface operations with NOPs in the emulated RAM copy.
    nopped_icc = 0
    for address in range(gic_start, gic_end, 4):
        where = phys + address - virt
        instruction, = struct.unpack("<I", machine.mem_read(where, 4))
        opcode = instruction & 0xFFF00000
        key = ((instruction >> 19) & 3, (instruction >> 16) & 7,
               (instruction >> 12) & 15, (instruction >> 8) & 15,
               (instruction >> 5) & 7)
        if opcode in (0xD5100000, 0xD5300000) and key[:2] == (3, 0) and key[2] in (4, 12):
            machine.mem_write(where, struct.pack("<I", 0xD503201F))
            nopped_icc += 1
    assert nopped_icc >= 7
    # Unicorn's `until` address is unreliable with this virtual TLB setup, so
    # bound the run and use the kernel's trace buffer as the completion check.
    mark = symbols["_early_console_mark"]
    machine.emu_start(vm_init, mark, count=1000000)
    trace = read_symbol("_cannong_trace", 2056)
    used, stopped = struct.unpack_from("<II", trace)
    expected += (b"10 TTBR0 off; TLB flushed\n11 physmap table pointers rebound\n"
                 b"12 calling pmap_bootstrap\n13 pmap_bootstrap done\n"
                 b"14 early I/O page tables ready\n15 arm_vm_init returned\n"
                 b"16 calling serial_init\n19 serial_init returned\n"
                 b"20 kprintf startup complete\n")
    assert not stopped and trace[9:8+used] == expected
    assert machine.reg_read(arm.UC_ARM64_REG_TTBR1_EL1) != root_pa + 16384
    # The final kernel tables translate executable and data symbols into the
    # loaded image, while the copied ADT and boot arguments retain identity maps.
    assert translate(symbols["_arm_init"]) == phys + symbols["_arm_init"] - virt
    assert translate(symbols["_cannong_trace"]) == phys + symbols["_cannong_trace"] - virt
    print(f"XNU returned from VM and serial startup with {cpu_count} CPUs discovered")
    print(trace[9:8+used].decode().strip())
    print(f"Emulated boot-CPU GIC register discovery; skipped {nopped_icc} ICC CPU-interface instructions")



def check_high_window(kernel, tree):
    # Realme 8i adt.py at 24708959dce68bd823aa645d5a5d2395a887e506.
    spaced_start, limit = 0xc0000000, 0x13e000000
    blocks = hardware["recovery_mblocks"]
    dpm = blocks["DPM-reserved"]
    assert spaced_start < dpm["base"] < limit
    assert any(r["name"].endswith("-DPM-reserved") and r["base"] == dpm["base"]
               for r in hardware["fixed_reservations"])
    # Model the fallback layout only, with expansion disabled in this fixture.
    granule = 32 << 20
    start = (dpm["base"] + dpm["size"] + granule - 1) & -granule
    assert start >= 1 << 32 and start < limit <= base + dram["size"]

    def intersects(r):
        return r["base"] < limit and r["base"] + r["size"] > start

    assert not any(map(intersects, blocks.values()))
    assert not any(map(intersects, observation["unexplained_iomem_gaps"]))
    pending = [r["name"] for r in hardware["dynamic_reservations"]
               if any(map(intersects, r["alloc_ranges"]))]
    assert pending == ["/reserved-memory/zone-movable-cma-memory"]
    fixture = board_fixture(start, limit)
    tree.write_bytes(fixture)
    config = Path("device/xiaomi/cannong/device.conf").read_text().splitlines()
    command, = [line.split(None, 1)[1] for line in config if line.split()[:1] == ["cmdline"]]
    assert command.split().count("cpus=1") == 1
    command += " mp_mem4g=0"
    data, _ = pack.build(kernel, tree, command)
    virt, pc, off, length, end, phys, size = struct.unpack_from("<7Q", data, 16)
    assert phys == start
    check_board(data[off:off+length], phys, size, limit)
    assert data[off:off+length] == fixture
    rd = blocks["ramdisk_addr_mb"]
    assert len(data) <= rd["size"] and rd["base"] + rd["size"] <= phys
    top = ((phys + end - virt + length + 0x3fff) & ~0x3fff) + 0x4000
    assert phys <= phys + pc - virt < top <= phys + size
    count, = struct.unpack_from("<I", data, 12)
    assert count > 0
    for i in range(count):
        va, span = struct.unpack_from("<2Q", data, 0x2a8 + 32*i)
        assert virt <= va < va + span <= end
    if "--emulate" in sys.argv:
        dtb = blocks["dtb_kernel_addr_mb"]["base"]
        emulate(kernel, tree.parent / "shim", data, tree, rd["base"], dtb, 1)
        # Compare discovery without the development cap. No secondary is started.
        uncapped = " ".join(arg for arg in command.split() if arg != "cpus=1")
        other, _ = pack.build(kernel, tree, uncapped)
        assert len(other) == len(data)
        emulate(kernel, tree.parent / "shim", other, tree, rd["base"], dtb, 8)
    print(f"{kernel}: {(limit-start) >> 20} MiB ({size >> 20} managed + 1 panic) avoids fixed blocks "
          "and ramdisk but overlaps possible CMA allocation. Placement blocked.")


with tempfile.TemporaryDirectory() as tmp:
    resident_end = measure_reference(Path(tmp))
    tree = Path(tmp) / "fixture.adt"
    tree.write_bytes(blob)
    for name in ("cannong-kernel", "cannong-kernel.unstripped"):
        check(Path("out") / name, tree, resident_end)
    for name in ("cannong-kernel", "cannong-kernel.unstripped"):
        check_high_window(Path("out") / name, tree)
