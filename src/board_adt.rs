//! Add the static MT6853 nodes needed by gated cannong XNU hardware probes.
//!
//! This edits an Apple device tree only. It does not choose RAM ranges, add
//! ownership grants, set boot arguments, build a kernel or create a boot image.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::ExitCode,
};
use xnuloader::adt::Node;

const SOC_BASE: u64 = 0x0100_0000;
const ARM_IO_RANGES_SIZE: u64 = 0x1_0000_0000 - SOC_BASE;
const GPIO_PHYS: u64 = 0x1000_5000;
const KEYPAD_PHYS: u64 = 0x1001_0000;
const EINT_PHYS: u64 = 0x1000_b000;
const SPI4_PHYS: u64 = 0x1101_8000;
const GPIO_MAP_SIZE: u64 = 0x1000;
const KEYPAD_MAP_SIZE: u64 = 0x1000;
const EINT_MAP_SIZE: u64 = 0x1000;
const SPI4_MAP_SIZE: u64 = 0x100;
const FB_PHYS: u64 = 0x7be8_0000;
const FB_WIDTH: u32 = 1080;
const FB_HEIGHT: u32 = 2340;
const FB_STRIDE: u32 = 4352;
const FB_FRAME_SIZE: u64 = ((FB_STRIDE as u64 * FB_HEIGHT as u64 + 0x3fff) & !0x3fff);
const UFS_PHYS: u64 = 0x1127_0000;
const UFS_MAP_SIZE: u64 = 0x2300;
const GPU_PHYS: u64 = 0x1300_0000;
const GPU_MAP_SIZE: u64 = 0x4000;
const GPU_STATE_REGS: [u64; 12] = [
    0x1000_0000,
    0x1000,
    0x1000_c000,
    0x0e00,
    0x1000_6000,
    0x1000,
    0x1020_e000,
    0x1000,
    0x1021_5000,
    0x1000,
    0x13fb_f000,
    0x1000,
];
const PMIF_PHYS: u64 = 0x1002_6000;
const PMIF_SIZE: u64 = 0x1000;
const PMIF_SPI_MST_PHYS: u64 = 0x1002_8000;
const PMIF_SPI_MST_SIZE: u64 = 0x1000;
const GIC_EINT_SPI: u32 = 212;
const GIC_PMIC_WRAPPER_SPI: u32 = 220;
const GIC_KEYPAD_SPI: u32 = 74;
const GIC_SPI4_SPI: u32 = 163;
const GIC_GPU_SPI_BASE: u32 = 364;
const IRQ_LEVEL_HIGH: u32 = 4;
const IRQ_EDGE_RISING: u32 = 1;
const IRQ_EDGE_FALLING: u32 = 2;

fn cells32(cells: &[u32]) -> Vec<u8> {
    cells.iter().flat_map(|cell| cell.to_le_bytes()).collect()
}

fn cells64(cells: &[u64]) -> Vec<u8> {
    cells.iter().flat_map(|cell| cell.to_le_bytes()).collect()
}

fn require_u32(node: &Node, key: &str, expected: u32, path: &str) -> Result<(), String> {
    let value = node
        .get(key)
        .and_then(|property| property.u32())
        .ok_or_else(|| format!("{path}.{key}: expected a four-byte integer"))?;
    if value != expected {
        return Err(format!(
            "{path}.{key}: expected {expected:#x}, found {value:#x}"
        ));
    }
    Ok(())
}

fn require_cells64(node: &Node, key: &str, expected: &[u64], path: &str) -> Result<(), String> {
    let property = node
        .get(key)
        .ok_or_else(|| format!("{path}.{key}: missing"))?;
    let actual: Vec<u64> = property
        .value
        .chunks_exact(8)
        .map(|cell| u64::from_le_bytes(cell.try_into().expect("eight-byte chunk")))
        .collect();
    if property.value.len() % 8 != 0 || actual != expected {
        return Err(format!(
            "{path}.{key}: does not match the MT6853 arm-io address map"
        ));
    }
    Ok(())
}

fn set_exact(node: &mut Node, key: &str, value: &[u8], path: &str) -> Result<(), String> {
    if let Some(existing) = node.get(key) {
        if existing.value != value {
            return Err(format!(
                "{path}.{key}: existing value conflicts with the cannong map"
            ));
        }
        return Ok(());
    }
    node.set(key, value)
        .map_err(|error| format!("{path}.{key}: {error}"))
}

fn ensure_compatible(node: &mut Node, wanted: &[&str], path: &str) -> Result<(), String> {
    let mut value = node
        .get("compatible")
        .map(|property| property.value.clone())
        .unwrap_or_default();
    if !value.is_empty() && value.last() != Some(&0) {
        return Err(format!("{path}.compatible: malformed string list"));
    }
    let present: BTreeSet<Vec<u8>> = value
        .split(|byte| *byte == 0)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_vec())
        .collect();
    let mut changed = node.get("compatible").is_none();
    for item in wanted {
        if !present.contains(item.as_bytes()) {
            value.extend_from_slice(item.as_bytes());
            value.push(0);
            changed = true;
        }
    }
    if changed {
        node.set("compatible", value)
            .map_err(|error| format!("{path}.compatible: {error}"))?;
    }
    Ok(())
}

fn collect_handles(node: &Node, occurrences: &mut BTreeMap<u32, usize>) -> Result<(), String> {
    let mut this_node = Vec::new();
    for key in ["AAPL,phandle", "phandle"] {
        let Some(property) = node.get(key) else {
            continue;
        };
        let value = property
            .u32()
            .filter(|value| *value != 0 && *value != u32::MAX)
            .ok_or_else(|| format!("ADT {key} must be a nonzero, non-reserved u32"))?;
        if !this_node.is_empty() && !this_node.contains(&value) {
            return Err("ADT phandle and AAPL,phandle disagree on one node".into());
        }
        if !this_node.contains(&value) {
            this_node.push(value);
        }
    }
    for value in this_node {
        *occurrences.entry(value).or_default() += 1;
    }
    for child in &node.children {
        collect_handles(child, occurrences)?;
    }
    Ok(())
}

fn handle_occurrences(root: &Node) -> Result<BTreeMap<u32, usize>, String> {
    let mut occurrences = BTreeMap::new();
    collect_handles(root, &mut occurrences)?;
    Ok(occurrences)
}

fn validate_handles(root: &Node) -> Result<(), String> {
    let occurrences = handle_occurrences(root)?;
    if let Some((duplicate, _)) = occurrences.iter().find(|(_, count)| **count > 1) {
        return Err(format!("ADT has duplicate phandle {duplicate:#x}"));
    }
    Ok(())
}

fn next_handle(root: &Node) -> Result<u32, String> {
    let occurrences = handle_occurrences(root)?;
    if let Some((duplicate, _)) = occurrences.iter().find(|(_, count)| **count > 1) {
        return Err(format!("ADT has duplicate phandle {duplicate:#x}"));
    }
    occurrences
        .keys()
        .next_back()
        .copied()
        .unwrap_or(0)
        .checked_add(1)
        .filter(|handle| *handle != 0 && *handle != u32::MAX)
        .ok_or_else(|| "ADT phandle space is exhausted".into())
}

fn existing_handle(root: &Node, path: &str) -> Result<Option<u32>, String> {
    let Some(node) = root.find(path) else {
        return Ok(None);
    };
    let read = |key| {
        node.get(key)
            .map(|property| {
                property
                    .u32()
                    .filter(|handle| *handle != 0 && *handle != u32::MAX)
                    .ok_or_else(|| format!("{path}.{key}: expected nonzero u32"))
            })
            .transpose()
    };
    let apple = read("AAPL,phandle")?;
    let plain = read("phandle")?;
    if apple.is_some() && plain.is_some() && apple != plain {
        return Err(format!("{path}: phandle and AAPL,phandle disagree"));
    }
    Ok(apple.or(plain))
}

fn add_peripherals(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut root = Node::parse(data).map_err(|error| format!("ADT parse: {error}"))?;
    if root.name() != b"device-tree" {
        return Err("ADT root must be named device-tree".into());
    }
    let arm_io = root.find("arm-io").ok_or("ADT is missing /arm-io")?;
    require_u32(arm_io, "#address-cells", 2, "/arm-io")?;
    require_u32(arm_io, "#size-cells", 2, "/arm-io")?;
    require_cells64(
        arm_io,
        "ranges",
        &[0, SOC_BASE, ARM_IO_RANGES_SIZE],
        "/arm-io",
    )?;
    let gic = root
        .find("arm-io/gic")
        .ok_or("ADT is missing /arm-io/gic")?;
    require_u32(gic, "#interrupt-cells", 2, "/arm-io/gic")?;
    if gic.get("interrupt-controller").is_none() {
        return Err("/arm-io/gic.interrupt-controller: missing".into());
    }
    let gic_handle =
        existing_handle(&root, "arm-io/gic")?.ok_or("/arm-io/gic.AAPL,phandle: missing")?;
    validate_handles(&root)?;
    let apirq_path = "arm-io/apirq";
    let apirq_handle = match existing_handle(&root, apirq_path)? {
        Some(handle) => handle,
        None => next_handle(&root)?,
    };

    for (path, key) in [
        ("arm-io/gpio", "cannong-fts-gpio-owned"),
        ("arm-io/keypad", "cannong-keypad-owned"),
        (apirq_path, "cannong-eint-owned"),
        ("mapple-fbcon", "cannong-scanout-owned"),
        ("mapple-ufs", "cannong-ufs-state-owned"),
        ("mapple-gpu-state", "cannong-gpu-state-owned"),
        ("arm-io/gpu", "cannong-gpu-info-owned"),
        ("arm-io/pwrap", "cannong-pmif-owned"),
        ("arm-io/pwrap/pmic", "cannong-powerkey-owned"),
    ] {
        if root.find(path).is_some_and(|node| node.get(key).is_some()) {
            return Err(format!(
                "{path}.{key}: remove handoff ownership claims before ADT augmentation"
            ));
        }
    }

    let arm_io = root.path("arm-io").ok_or("invalid /arm-io path")?;

    let gpio = arm_io.add("gpio");
    ensure_compatible(gpio, &["mediatek,gpio"], "/arm-io/gpio")?;
    set_exact(
        gpio,
        "reg",
        &cells64(&[GPIO_PHYS - SOC_BASE, GPIO_MAP_SIZE]),
        "/arm-io/gpio",
    )?;

    let keypad = arm_io.add("keypad");
    ensure_compatible(keypad, &["mediatek,kp"], "/arm-io/keypad")?;
    set_exact(
        keypad,
        "reg",
        &cells64(&[KEYPAD_PHYS - SOC_BASE, KEYPAD_MAP_SIZE]),
        "/arm-io/keypad",
    )?;
    set_exact(
        keypad,
        "interrupt-parent",
        &gic_handle.to_le_bytes(),
        "/arm-io/keypad",
    )?;
    set_exact(
        keypad,
        "interrupts",
        &cells32(&[32 + GIC_KEYPAD_SPI, IRQ_EDGE_RISING]),
        "/arm-io/keypad",
    )?;
    set_exact(
        keypad,
        "keymap",
        &cells32(&[0, 0xe9, 1, 0xea]),
        "/arm-io/keypad",
    )?;

    let apirq = arm_io.add("apirq");
    ensure_compatible(apirq, &["mediatek,apirq"], apirq_path)?;
    set_exact(
        apirq,
        "reg",
        &cells64(&[EINT_PHYS - SOC_BASE, EINT_MAP_SIZE]),
        apirq_path,
    )?;
    set_exact(
        apirq,
        "AAPL,phandle",
        &apirq_handle.to_le_bytes(),
        apirq_path,
    )?;
    set_exact(apirq, "interrupt-controller", &[], apirq_path)?;
    set_exact(apirq, "#interrupt-cells", &2u32.to_le_bytes(), apirq_path)?;
    set_exact(
        apirq,
        "interrupt-parent",
        &gic_handle.to_le_bytes(),
        apirq_path,
    )?;
    set_exact(
        apirq,
        "interrupts",
        &cells32(&[32 + GIC_EINT_SPI, IRQ_LEVEL_HIGH]),
        apirq_path,
    )?;

    let spi4 = arm_io.add("spi4");
    ensure_compatible(spi4, &["mediatek,mt6765-spi"], "/arm-io/spi4")?;
    set_exact(
        spi4,
        "reg",
        &cells64(&[SPI4_PHYS - SOC_BASE, SPI4_MAP_SIZE]),
        "/arm-io/spi4",
    )?;
    set_exact(
        spi4,
        "interrupt-parent",
        &gic_handle.to_le_bytes(),
        "/arm-io/spi4",
    )?;
    set_exact(
        spi4,
        "interrupts",
        &cells32(&[32 + GIC_SPI4_SPI, IRQ_LEVEL_HIGH]),
        "/arm-io/spi4",
    )?;

    let touch = arm_io.add("fts_ts");
    ensure_compatible(
        touch,
        &["focaltech,fts", "xiaomi,spi-for-tp"],
        "/arm-io/fts_ts",
    )?;
    set_exact(
        touch,
        "interrupt-parent",
        &apirq_handle.to_le_bytes(),
        "/arm-io/fts_ts",
    )?;
    set_exact(
        touch,
        "interrupts",
        &cells32(&[14, IRQ_EDGE_FALLING]),
        "/arm-io/fts_ts",
    )?;

    let gpu = arm_io.add("gpu");
    ensure_compatible(
        gpu,
        &["mediatek,mali", "arm,mali-valhall"],
        "/arm-io/gpu",
    )?;
    set_exact(
        gpu,
        "reg",
        &cells64(&[GPU_PHYS - SOC_BASE, GPU_MAP_SIZE]),
        "/arm-io/gpu",
    )?;
    set_exact(
        gpu,
        "interrupt-parent",
        &gic_handle.to_le_bytes(),
        "/arm-io/gpu",
    )?;
    set_exact(
        gpu,
        "interrupts",
        &cells32(&[
            32 + GIC_GPU_SPI_BASE,
            IRQ_LEVEL_HIGH,
            33 + GIC_GPU_SPI_BASE,
            IRQ_LEVEL_HIGH,
            34 + GIC_GPU_SPI_BASE,
            IRQ_LEVEL_HIGH,
            35 + GIC_GPU_SPI_BASE,
            IRQ_LEVEL_HIGH,
            36 + GIC_GPU_SPI_BASE,
            IRQ_LEVEL_HIGH,
        ]),
        "/arm-io/gpu",
    )?;

    let pwrap = arm_io.add("pwrap");
    ensure_compatible(pwrap, &["mediatek,mt6853-pwrap"], "/arm-io/pwrap")?;
    set_exact(
        pwrap,
        "reg",
        &cells64(&[
            PMIF_PHYS - SOC_BASE,
            PMIF_SIZE,
            PMIF_SPI_MST_PHYS - SOC_BASE,
            PMIF_SPI_MST_SIZE,
        ]),
        "/arm-io/pwrap",
    )?;
    set_exact(
        pwrap,
        "interrupt-parent",
        &gic_handle.to_le_bytes(),
        "/arm-io/pwrap",
    )?;
    set_exact(
        pwrap,
        "interrupts",
        &cells32(&[32 + GIC_PMIC_WRAPPER_SPI, IRQ_LEVEL_HIGH]),
        "/arm-io/pwrap",
    )?;

    let pmic = pwrap.add("pmic");
    ensure_compatible(pmic, &["mediatek,mt6359-pmic"], "/arm-io/pwrap/pmic")?;
    set_exact(
        pmic,
        "interrupt-parent",
        &apirq_handle.to_le_bytes(),
        "/arm-io/pwrap/pmic",
    )?;
    set_exact(
        pmic,
        "interrupts",
        &cells32(&[118, IRQ_LEVEL_HIGH]),
        "/arm-io/pwrap/pmic",
    )?;

    let fbcon = root.add("mapple-fbcon");
    set_exact(
        fbcon,
        "reg",
        &cells64(&[FB_PHYS, FB_FRAME_SIZE]),
        "/mapple-fbcon",
    )?;
    set_exact(fbcon, "width", &FB_WIDTH.to_le_bytes(), "/mapple-fbcon")?;
    set_exact(fbcon, "height", &FB_HEIGHT.to_le_bytes(), "/mapple-fbcon")?;
    set_exact(fbcon, "stride", &FB_STRIDE.to_le_bytes(), "/mapple-fbcon")?;

    let ufs = root.add("mapple-ufs");
    set_exact(
        ufs,
        "reg",
        &cells64(&[UFS_PHYS, UFS_MAP_SIZE]),
        "/mapple-ufs",
    )?;

    let gpu_state = root.add("mapple-gpu-state");
    ensure_compatible(
        gpu_state,
        &["mediatek,cannong-gpu-state"],
        "/mapple-gpu-state",
    )?;
    set_exact(
        gpu_state,
        "reg",
        &cells64(&GPU_STATE_REGS),
        "/mapple-gpu-state",
    )?;

    Ok(root.flatten())
}

pub fn run(input: &Path, output: &Path) -> ExitCode {
    let result = (|| {
        let source = std::fs::read(input)?;
        let tree = add_peripherals(&source).map_err(std::io::Error::other)?;
        std::fs::write(output, tree)?;
        Ok::<_, std::io::Error>(())
    })();
    match result {
        Ok(()) => {
            eprintln!("wrote augmented ADT; it contains no cannong hardware ownership grants and is not a boot image");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("ADT augmentation: {error}");
            ExitCode::FAILURE
        }
    }
}
