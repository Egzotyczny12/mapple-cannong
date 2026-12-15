//! Check the development executable before calling it a kernel build.
use object::{
    macho::{CPU_SUBTYPE_ARM64_ALL, CPU_SUBTYPE_MASK, MH_EXECUTE},
    read::macho::{MachHeader, MachOFile64},
    Architecture, Object, ObjectSection, ObjectSegment, ObjectSymbol, SegmentFlags,
};
use std::process::ExitCode;

fn inspect(data: &[u8]) -> Result<(u64, u64, u64), &'static str> {
    let image = MachOFile64::<object::Endianness>::parse(data).map_err(|e| {
        eprintln!("{e}");
        "invalid 64-bit Mach-O"
    })?;
    let header = image.macho_header();
    if header.filetype(image.endian()) != MH_EXECUTE {
        return Err("expected MH_EXECUTE, reject object files and dSYM companions");
    }
    if image.architecture() != Architecture::Aarch64
        || !image.is_little_endian()
        || header.cpusubtype(image.endian()) & !CPU_SUBTYPE_MASK != CPU_SUBTYPE_ARM64_ALL
    {
        return Err("expected plain little-endian ARM64");
    }
    let text = image
        .segments()
        .find(|s| s.name() == Ok(Some("__TEXT")))
        .ok_or("missing __TEXT segment")?;
    if text
        .data()
        .map_err(|_| "invalid __TEXT file range")?
        .is_empty()
    {
        return Err("empty __TEXT");
    }
    let code = image
        .segments()
        .find(|s| s.name() == Ok(Some("__TEXT_EXEC")))
        .ok_or("missing executable kernel segment")?;
    if !matches!(code.flags(),SegmentFlags::MachO{initprot,..} if initprot & object::macho::VM_PROT_EXECUTE != 0)
    {
        return Err("kernel code segment is not executable");
    }
    for name in [
        "_arm_init",
        "_early_console_mark",
        "_cannong_console_replay",
        "_cannong_panic_char",
        "_cannong_mtu3_last",
        "_cannong_mtu3_snapshot",
        "_cannong_mtu3_mapped",
        "_cannong_mtu3_probe",
        "_cannong_mtu3_dma_reserve",
        "_cannong_mtu3_dma_get",
        "_cannong_mtu3_dma_sync",
        "_cannong_mtu3_dma_cache_sync",
        "_cannong_mtu3_qmu_prepare_gpd",
        "_cannong_mtu3_qmu_publish_gpd",
        "_cannong_mtu3_qmu_ring_init",
        "_cannong_mtu3_qmu_ring_base",
        "_cannong_mtu3_qmu_ring_enqueue",
        "_cannong_mtu3_qmu_ring_reap",
        "_cannong_usb_device_descriptor",
        "_cannong_usb_ecm_config_descriptor",
        "_cannong_usb_ep0_handle",
        "_cannong_usb_ep0_commit",
        "_cannong_usb_ep0_transfer_begin",
        "_cannong_usb_ep0_next",
        "_cannong_usb_ep0_tx_complete",
        "_cannong_usb_ep0_dataend_complete",
        "_cannong_scanout_valid",
    ] {
        let sym = image
            .symbol_by_name(name)
            .ok_or("missing MT6853 development symbols")?;
        let section = image
            .section_by_index(sym.section_index().ok_or("symbol has no section")?)
            .map_err(|_| "invalid kernel section")?;
        if !sym.is_definition()
            || section.segment_name() != Ok(Some("__TEXT_EXEC"))
            || section.name() != Ok("__text")
            || sym.address() % 4 != 0
            || !matches!(section.data_range(sym.address(), 4), Ok(Some(_)))
            || !matches!(code.data_range(sym.address(), 4), Ok(Some(_)))
        {
            return Err("expected a defined kernel function");
        }
    }
    // Account for zero-fill and gaps, including the final partial file page.
    let base = text.address();
    let mut spans = Vec::new();
    for segment in image.segments() {
        let start = segment.address();
        let size = segment.size();
        let (_, bytes) = segment.file_range();
        if size == 0 && bytes == 0 {
            continue;
        }
        if start < base || (start | size) % 16384 != 0 || bytes > size || segment.data().is_err() {
            return Err("invalid segment for 16 KiB loader");
        }
        spans.push((start, start.checked_add(size).ok_or("segment overflow")?));
    }
    spans.sort_unstable();
    if spans.windows(2).any(|w| w[0].1 > w[1].0) {
        return Err("overlapping VM segments");
    }
    let end = spans.last().ok_or("empty kernel")?.1;
    let mut pc = None;
    for cmd in image
        .macho_load_commands()
        .map_err(|_| "invalid commands")?
    {
        let cmd = cmd.map_err(|_| "invalid load command")?;
        match cmd.cmd() {
            object::macho::LC_MAIN | object::macho::LC_THREAD => {
                return Err("unexpected entry command")
            }
            object::macho::LC_UNIXTHREAD => {
                let raw = cmd.raw_data();
                // ARM_THREAD_STATE64 flavor 6, 68 words. PC follows x0..28, fp, lr and sp.
                if pc.is_some() || raw.len() != 288 || raw[8..16] != [6, 0, 0, 0, 68, 0, 0, 0] {
                    return Err("ambiguous or invalid ARM64 thread state");
                }
                pc = Some(u64::from_le_bytes(raw[272..280].try_into().unwrap()));
            }
            _ => {}
        }
    }
    let entry = pc.ok_or("missing LC_UNIXTHREAD")?;
    if entry % 4 != 0
        || !matches!(code.data_range(entry, 4), Ok(Some(_)))
        || !image
            .symbol_by_name("__start")
            .is_some_and(|s| s.is_definition() && s.address() == entry)
    {
        return Err("thread PC disagrees with executable __start");
    }
    Ok((base, end - base, entry - base))
}
pub fn run(path: &std::path::Path) -> ExitCode {
    match std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|b| inspect(&b).map_err(str::to_owned))
    {
        Ok((addr, span, offset)) => {
            println!("Kernel VM span {span:#x}, entry offset {offset:#x} relative to __TEXT (no physical placement)");
            println!("ARM64 MH_EXECUTE, __TEXT at {addr:#x}, cannong startup symbols present");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("Kernel check failed: {e}");
            ExitCode::FAILURE
        }
    }
}
#[test]
fn rejects_truncated_header() {
    assert!(inspect(&[0xcf, 0xfa, 0xed, 0xfe]).is_err());
}

#[test]
#[ignore = "requires a linked cannong development kernel"]
fn validate_linked_kernel() {
    let source = std::fs::read("out/cannong-kernel").unwrap();
    let image = MachOFile64::<object::Endianness>::parse(&*source).unwrap();
    assert!(inspect(&source).is_ok());
    let code = image
        .segments()
        .find(|s| s.name() == Ok(Some("__TEXT_EXEC")))
        .unwrap();
    let mut bad = source.clone();
    // In a 64-bit Mach header the subtype and file type start at 8 and 12.
    for (offset, value) in [
        (8, object::macho::CPU_SUBTYPE_ARM64E),
        (12, object::macho::MH_DSYM),
    ] {
        bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(inspect(&bad).is_err());
        bad.copy_from_slice(&source);
    }
    for cmd in image.macho_load_commands().unwrap() {
        let cmd = cmd.unwrap();
        let pos = cmd.raw_data().as_ptr() as usize - source.as_ptr() as usize;
        let delta = match cmd.cmd() {
            object::macho::LC_UNIXTHREAD => 272,
            object::macho::LC_SEGMENT_64 if cmd.raw_data()[8..19] == *b"__TEXT_EXEC" => 32,
            _ => continue,
        };
        bad[pos + delta] ^= 4;
        assert!(inspect(&bad).is_err());
        bad.copy_from_slice(&source);
    }
    let marker = b"_cannong_console_replay";
    for (pos, _) in source
        .windows(marker.len())
        .enumerate()
        .filter(|(_, w)| *w == marker)
    {
        bad[pos] = b'!';
    }
    assert!(inspect(&bad).is_err());
    let (offset, len) = code.file_range();
    assert!(inspect(&source[..(offset + len - 1) as usize]).is_err());
}
