//! Audit a local recovery observation. This is never an LK allocation map.
use serde_json::Value;
use std::{path::Path, process::ExitCode};
type Range = (u64, u64);
const DRAM: Range = (0x40000000, 0x140000000);
fn range(v: &Value) -> Result<Range, &'static str> {
    let lo = v["base"].as_u64().ok_or("missing base")?;
    let hi = lo
        .checked_add(v["size"].as_u64().ok_or("missing size")?)
        .ok_or("overflow")?;
    if lo < DRAM.0 || lo >= hi || hi > DRAM.1 {
        return Err("invalid DRAM range");
    }
    Ok((lo, hi))
}
fn union(mut spans: Vec<Range>) -> Vec<Range> {
    spans.sort_unstable();
    let mut result: Vec<Range> = Vec::new();
    for (lo, hi) in spans {
        if let Some(last) = result.last_mut() {
            if lo <= last.1 {
                last.1 = last.1.max(hi);
                continue;
            }
        }
        result.push((lo, hi));
    }
    result
}
// Count aligned placements independently. A count of one is conditional on
// the request being honored and all observed exclusions staying occupied.
fn candidates(request: &Value, excluded: &[Range]) -> Result<u64, &'static str> {
    let size = request["size"]
        .as_u64()
        .filter(|n| *n > 0)
        .ok_or("invalid dynamic size")?;
    let align = request["alignment"]
        .as_u64()
        .filter(|n| n.is_power_of_two())
        .ok_or("invalid alignment")?;
    let ranges = request["alloc_ranges"]
        .as_array()
        .filter(|v| !v.is_empty())
        .ok_or("missing allocation windows")?;
    let mut windows = Vec::new();
    for window in ranges {
        let start = window["base"].as_u64().ok_or("invalid window base")?;
        let length = window["size"]
            .as_u64()
            .filter(|n| *n > 0)
            .ok_or("invalid window size")?;
        let end = start
            .checked_add(length)
            .ok_or("allocation window overflow")?;
        // Never join adjacent DT windows before subtracting the request size.
        let mut cursor = start.max(DRAM.0);
        let limit = end.min(DRAM.1);
        for &(lo, hi) in excluded.iter().chain(std::iter::once(&DRAM_END)) {
            if cursor >= limit {
                break;
            }
            let stop = lo.min(limit);
            if stop.saturating_sub(cursor) >= size {
                windows.push((cursor, stop - size + 1));
            }
            cursor = cursor.max(hi);
        }
    }
    Ok(union(windows)
        .into_iter()
        .map(|(a, b)| b.div_ceil(align) - a.div_ceil(align))
        .sum())
}
const DRAM_END: Range = (DRAM.1, DRAM.1);
// Match the host-only high-memory payload fixture. This is not a loader default.
const HIGH_FIXTURE: Range = (0x1_0000_0000, 0x1_3e00_0000);
fn check_initrd(v: &Value, ramdisk: Range) -> Result<(), &'static str> {
    let start = v["start"].as_u64().ok_or("missing initrd start")?;
    let end = v["end_exclusive"].as_u64().ok_or("missing initrd end")?;
    if v["property_bytes"] != 4
        || end > u32::MAX as u64
        || start < ramdisk.0
        || start >= end
        || end > ramdisk.1
    {
        return Err("invalid recovery initrd extent or cell width");
    }
    Ok(())
}
fn audit(doc: &Value) -> Result<(), &'static str> {
    let h = &doc["hardware"];
    if doc["schema_version"] != 1
        || h["model"] != "MT6853T"
        || h["psci_method"] != "smc"
        || h["timer_interrupts"] != serde_json::json!([1, 13, 4, 1, 14, 4, 1, 11, 4, 1, 10, 4])
        || h["memory"].as_array().map(Vec::len) != Some(1)
        || range(&h["memory"][0])? != DRAM
    {
        return Err("unexpected board, timer, PSCI or DRAM");
    }
    let blocks = h["recovery_mblocks"].as_object().ok_or("missing mblocks")?;
    let fixed = h["fixed_reservations"]
        .as_array()
        .ok_or("missing fixed reservations")?;
    let gaps = doc["unexplained_iomem_gaps"]
        .as_array()
        .ok_or("missing gaps")?;
    let dynamic = h["dynamic_reservations"]
        .as_array()
        .ok_or("missing dynamic requests")?;
    if (blocks.len(), fixed.len(), gaps.len(), dynamic.len()) != (31, 21, 7, 11)
        || h["header_reservations"] != serde_json::json!([])
    {
        return Err("incomplete or different recovery snapshot");
    }
    let mut spans = blocks.values().map(range).collect::<Result<Vec<_>, _>>()?;
    for v in fixed {
        let name = v["name"]
            .as_str()
            .and_then(|s| s.strip_prefix("/reserved-memory/mblock-"))
            .and_then(|s| s.split_once('-'))
            .ok_or("invalid fixed name")?
            .1;
        if blocks.get(name).map(range).transpose()? != Some(range(v)?) {
            return Err("fixed reservation disagrees with mblock");
        }
    }
    for gap in gaps {
        spans.push(range(gap)?)
    }
    check_initrd(
        &h["recovery_initrd"],
        range(
            blocks
                .get("ramdisk_addr_mb")
                .ok_or("missing ramdisk block")?,
        )?,
    )?;
    let merged = union(spans);
    if merged
        .iter()
        .any(|&(lo, hi)| lo < HIGH_FIXTURE.1 && HIGH_FIXTURE.0 < hi)
    {
        return Err("high fixture overlaps recovery exclusions");
    }
    let mut with_fixture = merged.clone();
    with_fixture.push(HIGH_FIXTURE);
    let with_fixture = union(with_fixture);
    let mut names = std::collections::BTreeSet::new();
    for request in dynamic {
        let name = request["name"]
            .as_str()
            .and_then(|n| n.strip_prefix("/reserved-memory/"))
            .filter(|n| !n.is_empty())
            .ok_or("invalid request name")?;
        if !names.insert(name) {
            return Err("duplicate request");
        }
        let total = candidates(request, &merged)?;
        let outside = candidates(request, &with_fixture)?;
        let inside = total
            .checked_sub(outside)
            .ok_or("inconsistent placement counts")?;
        println!("{name}: {total} possible starts considered independently, {inside} allocations intersect high fixture");
    }
    for &(lo, hi) in &merged {
        println!("exclude [{lo:#x}, {hi:#x})")
    }
    println!(
        "{} merged exclusions ({} bytes), {} unresolved dynamic requests",
        merged.len(),
        merged.iter().map(|(a, b)| b - a).sum::<u64>(),
        dynamic.len()
    );
    Ok(())
}
pub fn run(path: &Path) -> ExitCode {
    let result = std::fs::read(path)
        .map_err(|e| e.to_string())
        .and_then(|b| serde_json::from_slice(&b).map_err(|e| e.to_string()))
        .and_then(|v| audit(&v).map_err(str::to_owned));
    if let Err(e) = result {
        eprintln!("Invalid evidence: {e}");
        return ExitCode::FAILURE;
    }
    eprintln!("Placement blocked: recovery snapshot only. Live LK ownership and dynamic allocations unknown.");
    ExitCode::from(2)
}
#[test]
fn overlapping_and_adjacent() {
    assert_eq!(
        union(vec![(30, 40), (2, 6), (5, 9), (3, 4), (9, 12)]),
        vec![(2, 12), (30, 40)]
    );
}
#[test]
fn invalid_ranges() {
    for (base, size) in [(0, 1), (DRAM.0, 0), (DRAM.1, 1), (DRAM.0, u64::MAX)] {
        assert!(range(&serde_json::json!({"base":base,"size":size})).is_err())
    }
}
#[test]
fn dynamic_windows() {
    let b = DRAM.0;
    let mut v = serde_json::json!({"size":8,"alignment":4,"alloc_ranges":[{"base":b,"size":12},{"base":b,"size":12},{"base":b+12,"size":8}]});
    assert_eq!(candidates(&v, &[]), Ok(3));
    assert_eq!(candidates(&v, &[(b + 7, b + 12)]), Ok(1));
    v["alloc_ranges"] = serde_json::json!([{"base":DRAM.1-9,"size":100}]);
    assert_eq!(candidates(&v, &[]), Ok(1));
    v["alignment"] = 3.into();
    assert!(candidates(&v, &[]).is_err());
}
#[test]
fn initrd_is_bounded_by_ramdisk() {
    let mut v = serde_json::json!({"start":8,"end_exclusive":32,"property_bytes":4});
    assert_eq!(check_initrd(&v, (8, 32)), Ok(()));
    for bounds in [(9, 32), (8, 31)] {
        assert!(check_initrd(&v, bounds).is_err());
    }
    v["end_exclusive"] = 8.into();
    assert!(check_initrd(&v, (8, 32)).is_err());
}
#[test]
fn allocation_may_cross_into_window_from_below() {
    let b = HIGH_FIXTURE.0;
    let v = serde_json::json!({"size":8,"alignment":4,"alloc_ranges":[{"base":b-8,"size":16}]});
    assert_eq!(candidates(&v, &[]), Ok(3));
    assert_eq!(candidates(&v, &[HIGH_FIXTURE]), Ok(1));
}
