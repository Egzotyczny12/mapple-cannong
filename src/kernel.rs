//! Check the development executable before calling it a kernel build.
use object::{
    macho::{CPU_SUBTYPE_ARM64_ALL, CPU_SUBTYPE_MASK, MH_EXECUTE},
    read::macho::{MachHeader, MachOFile64},
    Architecture, Object, ObjectSection, ObjectSegment, ObjectSymbol, SegmentFlags,
};
use std::process::ExitCode;

fn inspect(data: &[u8]) -> Result<u64, &'static str> {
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
    Ok(text.address())
}
pub fn run(path: &std::path::Path) -> ExitCode {
    match std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|b| inspect(&b).map_err(str::to_owned))
    {
        Ok(addr) => {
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
