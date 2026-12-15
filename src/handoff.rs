//! Validate a complete, local LK-to-XNU memory handoff capture.
//!
//! This checks internal range consistency. It cannot prove that a loader's
//! ownership labels match live hardware and never chooses a placement.
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::Path,
    process::ExitCode,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Span {
    start: u64,
    end: u64,
}

#[derive(Clone, Debug)]
struct Claim {
    name: String,
    role: String,
    span: Span,
}

fn field<'a>(v: &'a Value, key: &str, path: &str) -> Result<&'a Value, String> {
    v.get(key).ok_or_else(|| format!("{path}.{key}: missing"))
}

fn text(v: &Value, path: &str) -> Result<String, String> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("{path}: expected non-empty string"))
}

fn number(v: &Value, path: &str) -> Result<u64, String> {
    v.as_u64()
        .ok_or_else(|| format!("{path}: expected unsigned integer"))
}

fn span(v: &Value, path: &str) -> Result<Span, String> {
    let base = number(field(v, "base", path)?, &format!("{path}.base"))?;
    let size = number(field(v, "size", path)?, &format!("{path}.size"))?;
    if size == 0 {
        return Err(format!("{path}: zero-sized range"));
    }
    let end = base
        .checked_add(size)
        .ok_or_else(|| format!("{path}: range overflow"))?;
    Ok(Span { start: base, end })
}

fn contains(outer: Span, inner: Span) -> bool {
    outer.start <= inner.start && inner.end <= outer.end
}

fn contains_address(range: Span, address: u64, allow_top: bool) -> bool {
    range.start <= address && (address < range.end || (allow_top && address == range.end))
}

fn array<'a>(v: &'a Value, key: &str, path: &str) -> Result<&'a [Value], String> {
    field(v, key, path)?
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| format!("{path}.{key}: expected array"))
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|e| format!("cannot open sanitized capture {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|e| format!("cannot read sanitized capture {}: {e}", path.display()))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

fn read_report(doc: &Value, capture_path: &Path) -> Result<(), String> {
    if field(doc, "schema", "report")? != "cannong.lk-handoff.v2" {
        return Err("report.schema: expected cannong.lk-handoff.v2".into());
    }

    let device = field(doc, "device", "report")?;
    for (key, expected) in [
        ("model_number", "M2007J22G"),
        ("codename", "cannong"),
        ("soc", "MT6853"),
    ] {
        if field(device, key, "device")? != expected {
            return Err(format!("device.{key}: expected {expected}"));
        }
    }

    let capture = field(doc, "capture", "report")?;
    if field(capture, "complete", "capture")? != true {
        return Err("capture.complete must be true".into());
    }
    text(field(capture, "method", "capture")?, "capture.method")?;
    let digest = text(field(capture, "sha256", "capture")?, "capture.sha256")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("capture.sha256: expected 64 hexadecimal characters".into());
    }
    let actual_digest = sha256_file(capture_path)?;
    if !digest.eq_ignore_ascii_case(&actual_digest) {
        return Err("capture.sha256: does not match the supplied sanitized capture".into());
    }

    let memory = field(doc, "memory", "report")?;
    let mut dram = Vec::new();
    for (i, item) in array(memory, "dram", "memory")?.iter().enumerate() {
        let p = format!("memory.dram[{i}]");
        text(field(item, "name", &p)?, &format!("{p}.name"))?;
        dram.push(span(item, &p)?);
    }
    if dram.is_empty() {
        return Err("memory.dram: at least one live DRAM extent is required".into());
    }
    dram.sort_by_key(|r| r.start);
    if dram.windows(2).any(|w| w[0].end > w[1].start) {
        return Err("memory.dram: extents overlap".into());
    }

    let mut claims = Vec::new();
    let mut claim_names = BTreeSet::new();
    for (i, item) in array(memory, "ownership", "memory")?.iter().enumerate() {
        let p = format!("memory.ownership[{i}]");
        let name = text(field(item, "name", &p)?, &format!("{p}.name"))?;
        let role = text(field(item, "role", &p)?, &format!("{p}.role"))?;
        if !matches!(
            role.as_str(),
            "firmware"
                | "reserved"
                | "android"
                | "loader"
                | "initrd"
                | "fdt"
                | "xnu"
                | "free-to-xnu"
        ) {
            return Err(format!(
                "{p}: unsupported or unresolved ownership role {role}"
            ));
        }
        text(field(item, "evidence", &p)?, &format!("{p}.evidence"))?;
        if !claim_names.insert(name.clone()) {
            return Err(format!("{p}: duplicate range name {name}"));
        }
        claims.push(Claim {
            name,
            role,
            span: span(item, &p)?,
        });
    }
    claims.sort_by_key(|c| c.span.start);

    // Require a disjoint ownership partition for every live DRAM byte. Any
    // omitted interval is unknown and therefore cannot be treated as free.
    let mut ci = 0;
    for (di, extent) in dram.iter().copied().enumerate() {
        let mut cursor = extent.start;
        while ci < claims.len() && claims[ci].span.start < extent.end {
            let claim = &claims[ci];
            if claim.span.start < extent.start
                || claim.span.start != cursor
                || claim.span.end > extent.end
            {
                return Err(format!(
                    "memory.ownership[{}]: overlap, gap, or range outside DRAM extent {di}",
                    ci
                ));
            }
            cursor = claim.span.end;
            ci += 1;
        }
        if cursor != extent.end {
            return Err(format!(
                "memory.ownership: DRAM extent {di} has an unclassified tail"
            ));
        }
    }
    if ci != claims.len() {
        return Err("memory.ownership: claim lies outside all DRAM extents".into());
    }

    let mut requests = BTreeSet::new();
    for (i, item) in array(memory, "dynamic_requests", "memory")?
        .iter()
        .enumerate()
    {
        let p = format!("memory.dynamic_requests[{i}]");
        let name = text(field(item, "name", &p)?, &format!("{p}.name"))?;
        if !requests.insert(name.clone()) {
            return Err(format!("{p}: duplicate dynamic request {name}"));
        }
        if field(item, "resolved", &p)? != true {
            return Err(format!("{p}: dynamic request remains unresolved"));
        }
        let role = text(field(item, "role", &p)?, &format!("{p}.role"))?;
        let allocation = span(item, &p)?;
        if !claims
            .iter()
            .any(|c| c.name == name && c.role == role && c.span == allocation)
        {
            return Err(format!(
                "{p}: assigned range has no matching ownership claim"
            ));
        }
    }

    let mut objects = BTreeMap::new();
    for (i, item) in array(doc, "objects", "report")?.iter().enumerate() {
        let p = format!("objects[{i}]");
        let name = text(field(item, "name", &p)?, &format!("{p}.name"))?;
        let role = text(field(item, "role", &p)?, &format!("{p}.role"))?;
        let range = span(item, &p)?;
        if objects
            .insert(name.clone(), (role.clone(), range))
            .is_some()
        {
            return Err(format!("{p}: duplicate object {name}"));
        }
        if !claims
            .iter()
            .any(|c| c.role == role && contains(c.span, range))
        {
            return Err(format!(
                "{p}: range is not contained by a matching ownership claim"
            ));
        }
    }
    for name in [
        "loader.image",
        "loader.stack",
        "loader.heap",
        "initrd",
        "fdt",
        "xnu.adt",
        "xnu.boot_args",
        "xnu.stack",
        "display.framebuffer",
    ] {
        if !objects.contains_key(name) {
            return Err(format!("objects: missing required range {name}"));
        }
    }
    for (name, role) in [
        ("loader.image", "loader"),
        ("loader.stack", "loader"),
        ("loader.heap", "loader"),
        ("initrd", "initrd"),
        ("fdt", "fdt"),
        ("xnu.adt", "xnu"),
        ("xnu.boot_args", "xnu"),
        ("xnu.stack", "xnu"),
        ("display.framebuffer", "xnu"),
    ] {
        if objects[name].0 != role {
            return Err(format!("objects.{name}: expected role {role}"));
        }
    }
    let loader_ranges = [
        objects["loader.image"].1,
        objects["loader.stack"].1,
        objects["loader.heap"].1,
    ];
    if loader_ranges.iter().enumerate().any(|(i, a)| {
        loader_ranges
            .iter()
            .skip(i + 1)
            .any(|b| a.start < b.end && b.start < a.end)
    }) {
        return Err("loader image, stack, and heap ranges overlap".into());
    }

    let mut segments = Vec::new();
    let mut segment_names = BTreeSet::new();
    for (i, item) in array(doc, "kernel_segments", "report")?.iter().enumerate() {
        let p = format!("kernel_segments[{i}]");
        let name = text(field(item, "name", &p)?, &format!("{p}.name"))?;
        if !segment_names.insert(name.clone()) {
            return Err(format!("{p}: duplicate segment {name}"));
        }
        let range = span(item, &p)?;
        let executable = field(item, "executable", &p)?
            .as_bool()
            .ok_or_else(|| format!("{p}.executable: expected boolean"))?;
        if !claims
            .iter()
            .any(|c| c.role == "xnu" && contains(c.span, range))
        {
            return Err(format!(
                "{p}: destination is not in memory reserved for XNU"
            ));
        }
        segments.push((range, executable));
    }
    if segments.is_empty()
        || segments
            .iter()
            .filter(|(_, executable)| *executable)
            .count()
            == 0
    {
        return Err("kernel_segments: require at least one executable segment".into());
    }
    segments.sort_by_key(|(r, _)| r.start);
    if segments.windows(2).any(|w| w[0].0.end > w[1].0.start) {
        return Err("kernel_segments: destinations overlap".into());
    }
    let xnu_objects = [
        "xnu.adt",
        "xnu.boot_args",
        "xnu.stack",
        "display.framebuffer",
    ];
    for (i, a) in xnu_objects.iter().enumerate() {
        let a_range = objects[*a].1;
        for b in xnu_objects.iter().skip(i + 1) {
            let b_range = objects[*b].1;
            if a_range.start < b_range.end && b_range.start < a_range.end {
                return Err(format!("objects.{a} and objects.{b} overlap"));
            }
        }
        if segments
            .iter()
            .any(|(segment, _)| segment.start < a_range.end && a_range.start < segment.end)
        {
            return Err(format!("objects.{a}: overlaps a kernel segment"));
        }
    }

    let display = field(doc, "display", "report")?;
    text(field(display, "evidence", "display")?, "display.evidence")?;
    let video = field(display, "boot_video", "display")?;
    let video_base = number(
        field(video, "base", "display.boot_video")?,
        "display.boot_video.base",
    )?;
    let width = number(
        field(video, "width", "display.boot_video")?,
        "display.boot_video.width",
    )?;
    let height = number(
        field(video, "height", "display.boot_video")?,
        "display.boot_video.height",
    )?;
    let stride = number(
        field(video, "stride", "display.boot_video")?,
        "display.boot_video.stride",
    )?;
    let depth = number(
        field(video, "depth", "display.boot_video")?,
        "display.boot_video.depth",
    )?;
    let offset = number(
        field(video, "offset", "display.boot_video")?,
        "display.boot_video.offset",
    )?;
    let rotation = number(
        field(video, "rotation", "display.boot_video")?,
        "display.boot_video.rotation",
    )?;
    let active_base = number(
        field(display, "active_scanout_base", "display")?,
        "display.active_scanout_base",
    )?;
    if width != 1080
        || height != 2340
        || depth != 32
        || stride < width * 4
        || stride > 8192
        || (stride & 3) != 0
        || offset != 0
        || rotation != 0
    {
        return Err("display.boot_video: unsupported geometry, stride, offset, or rotation".into());
    }
    let frame_bytes = stride
        .checked_mul(height)
        .ok_or_else(|| "display.boot_video: frame size overflow".to_string())?;
    let rounded_frame_bytes = frame_bytes
        .checked_add(0x3fff)
        .ok_or_else(|| "display.boot_video: rounded frame size overflow".to_string())?
        & !0x3fff;
    if framebuffer.start != video_base
        || active_base != video_base
        || (framebuffer.start & 0x3fff) != 0
        || framebuffer.end - framebuffer.start != rounded_frame_bytes
    {
        return Err(
            "display: ADT frame, boot-video tag, and active scanout must agree on one rounded frame"
                .into(),
        );
    }

    let handoff = field(doc, "handoff", "report")?;
    let lk = field(handoff, "lk_entry", "handoff")?;
    let lk_pc = number(field(lk, "pc", "handoff.lk_entry")?, "handoff.lk_entry.pc")?;
    let lk_sp = number(field(lk, "sp", "handoff.lk_entry")?, "handoff.lk_entry.sp")?;
    number(field(lk, "x0", "handoff.lk_entry")?, "handoff.lk_entry.x0")?;
    let lk_el = number(
        field(lk, "exception_level", "handoff.lk_entry")?,
        "handoff.lk_entry.exception_level",
    )?;
    if !(1..=3).contains(&lk_el) {
        return Err("handoff.lk_entry.exception_level: expected EL1, EL2, or EL3".into());
    }
    number(
        field(lk, "sctlr", "handoff.lk_entry")?,
        "handoff.lk_entry.sctlr",
    )?;
    if lk_pc & 0x3 != 0 || lk_sp & 0xf != 0 {
        return Err("handoff.lk_entry: PC or SP is not ARM64-aligned".into());
    }
    if !contains_address(objects["loader.image"].1, lk_pc, false)
        || !contains_address(objects["loader.stack"].1, lk_sp, true)
    {
        return Err("handoff.lk_entry: PC or SP is outside the captured loader range".into());
    }

    let xnu = field(handoff, "xnu_entry", "handoff")?;
    let pc = number(
        field(xnu, "pc", "handoff.xnu_entry")?,
        "handoff.xnu_entry.pc",
    )?;
    let sp = number(
        field(xnu, "sp", "handoff.xnu_entry")?,
        "handoff.xnu_entry.sp",
    )?;
    let x0 = number(
        field(xnu, "x0", "handoff.xnu_entry")?,
        "handoff.xnu_entry.x0",
    )?;
    let dtb = number(
        field(xnu, "dtb_pa", "handoff.xnu_entry")?,
        "handoff.xnu_entry.dtb_pa",
    )?;
    let xnu_el = number(
        field(xnu, "exception_level", "handoff.xnu_entry")?,
        "handoff.xnu_entry.exception_level",
    )?;
    let xnu_sctlr = number(
        field(xnu, "sctlr", "handoff.xnu_entry")?,
        "handoff.xnu_entry.sctlr",
    )?;
    if xnu_el != 1 || xnu_sctlr & 0b101 != 0 {
        return Err(
            "handoff.xnu_entry: XNU must enter at EL1 with MMU and data cache disabled".into(),
        );
    }
    if pc & 0x3 != 0 || sp & 0xf != 0 {
        return Err("handoff.xnu_entry: PC or SP is not ARM64-aligned".into());
    }
    let boot_args_base = objects["xnu.boot_args"].1.start;
    let fdt_base = objects["fdt"].1.start;
    if x0 != boot_args_base {
        return Err("handoff.xnu_entry.x0: must equal the boot-args base".into());
    }
    if dtb != fdt_base {
        return Err("handoff.xnu_entry.dtb_pa: must equal the FDT base".into());
    }
    if !segments
        .iter()
        .any(|(r, executable)| *executable && contains_address(*r, pc, false))
        || !contains_address(objects["xnu.stack"].1, sp, true)
    {
        return Err(
            "handoff.xnu_entry: PC or SP disagrees with captured ranges".into(),
        );
    }

    println!(
        "Internally consistent: {} DRAM extents, {} ownership ranges, {} resolved dynamic requests, {} kernel segments.",
        dram.len(), claims.len(), requests.len(), segments.len()
    );
    println!("This report does not prove live ownership and does not authorize or select a boot placement.");
    Ok(())
}

pub fn run(path: &Path, capture_path: &Path) -> ExitCode {
    let result = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()))
        .and_then(|doc| read_report(&doc, capture_path));
    if let Err(error) = result {
        eprintln!("Handoff report rejected: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
