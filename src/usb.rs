//! Hardware-free USB 2.0 CDC-ECM descriptors and EP0 request decoding.
//!
//! This module builds bytes and returns actions for a future MTU3 backend. It
//! never accesses registers, starts the controller, or submits a transfer.

const DEVICE_DESCRIPTOR_BYTES: usize = 18;
const CONFIG_DESCRIPTOR_BYTES: usize = 88;
const CONFIGURATION_VALUE: u8 = 1;
const CONTROL_INTERFACE: u8 = 0;
const DATA_INTERFACE: u8 = 1;
const ECM_MAX_SEGMENT: u16 = 1514;
const ECM_PACKET_FILTER_MASK: u16 = 0x001f;

const USB_DT_DEVICE: u8 = 1;
const USB_DT_CONFIGURATION: u8 = 2;
const USB_DT_STRING: u8 = 3;
const USB_DT_DEVICE_QUALIFIER: u8 = 6;
const USB_DT_OTHER_SPEED_CONFIGURATION: u8 = 7;
const USB_REQ_GET_STATUS: u8 = 0;
const USB_REQ_SET_ADDRESS: u8 = 5;
const USB_REQ_GET_DESCRIPTOR: u8 = 6;
const USB_REQ_GET_CONFIGURATION: u8 = 8;
const USB_REQ_SET_CONFIGURATION: u8 = 9;
const USB_REQ_GET_INTERFACE: u8 = 10;
const USB_REQ_SET_INTERFACE: u8 = 11;
const CDC_SET_ETHERNET_PACKET_FILTER: u8 = 0x43;

const REPLY_DATA: u8 = 1;
const REPLY_STATUS: u8 = 2;

const ACTION_NONE: u8 = 0;
const ACTION_SET_ADDRESS: u8 = 1;
const ACTION_SET_CONFIGURATION: u8 = 2;
const ACTION_SET_INTERFACE: u8 = 3;
const ACTION_SET_PACKET_FILTER: u8 = 4;

const TRANSFER_IN_DATA: u8 = 1;
const TRANSFER_DATA_END: u8 = 2;
const TRANSFER_WAIT_COMPLETE: u8 = 3;
const TRANSFER_COMPLETE: u8 = 4;

const IN_FLIGHT_NONE: u8 = 0;
const IN_FLIGHT_DATA: u8 = 1;

const STEP_TX_DATA: u8 = 1;
const STEP_DATA_END: u8 = 2;
const STEP_WAIT_COMPLETE: u8 = 3;
const STEP_COMPLETE: u8 = 4;

const EP0_MAX_PACKET_BYTES: u16 = 64;

/// Device identity and endpoint allocation supplied by the eventual backend.
///
/// `speed` is 0 for full speed or 1 for high speed. Endpoint addresses include
/// the USB direction bit. The MAC must be a locally administered unicast
/// address; this keeps the descriptor from claiming a vendor OUI.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct UsbConfig {
    pub vendor_id: u16,
    pub product_id: u16,
    pub device_release: u16,
    pub speed: u8,
    pub notification_in: u8,
    pub bulk_in: u8,
    pub bulk_out: u8,
    /// USB 2.0 configuration power in 2 mA units (0..=50 for bus power).
    pub max_power_2ma: u8,
    pub reserved: u8,
    pub mac: [u8; 6],
}

/// State owned by the EP0 caller. Requests return deferred actions; call
/// `cannong_usb_ep0_commit` only after the corresponding status stage finishes.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct UsbState {
    pub address: u8,
    pub configuration: u8,
    pub data_interface_alt: u8,
    pub reserved: u8,
    pub packet_filter: u16,
}

/// A setup packet with the 16-bit fields converted from USB little endian.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SetupPacket {
    pub request_type: u8,
    pub request: u8,
    pub value: u16,
    pub index: u16,
    pub length: u16,
}

/// EP0 result. `kind` is 1 for an IN data stage and 2 for a status stage.
/// `action` is committed after that transfer completes. A zero action means
/// there is no deferred state change.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ep0Reply {
    pub kind: u8,
    pub action: u8,
    pub value: u16,
    pub index: u16,
    pub length: u16,
}

/// Stateful USB control transfer progress. Initialize with
/// `cannong_usb_ep0_transfer_begin` after a setup request is decoded.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ep0Transfer {
    phase: u8,
    in_flight: u8,
    zero_needed: u8,
    zero_sent: u8,
    offset: u16,
    total_length: u16,
    requested_length: u16,
    current_length: u16,
    reply: Ep0Reply,
}

/// Next PIO operation requested by the transfer state machine. For TX_DATA,
/// write `length` response bytes beginning at `offset`; zero length is a ZLP.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Ep0PioStep {
    pub kind: u8,
    pub reserved: u8,
    pub offset: u16,
    pub length: u16,
    pub reply: Ep0Reply,
}

fn valid_endpoint(address: u8, input: bool) -> bool {
    address & 0x70 == 0 && address & 0x0f != 0 && ((address & 0x80 != 0) == input)
}

fn validate(config: &UsbConfig) -> Result<(), i32> {
    if config.vendor_id == 0
        || config.product_id == 0
        || config.speed > 1
        || config.max_power_2ma > 50
        || config.reserved != 0
    {
        return Err(-1);
    }
    if !valid_endpoint(config.notification_in, true)
        || !valid_endpoint(config.bulk_in, true)
        || !valid_endpoint(config.bulk_out, false)
        || config.notification_in == config.bulk_in
    {
        return Err(-1);
    }
    // This implementation uses a locally administered unicast address. A
    // zero or multicast address is not a usable Ethernet station identity.
    if config.mac[0] & 0x03 != 0x02 || config.mac.iter().all(|byte| *byte == 0) {
        return Err(-1);
    }
    Ok(())
}

fn device_descriptor(config: &UsbConfig) -> [u8; DEVICE_DESCRIPTOR_BYTES] {
    let [vid_lo, vid_hi] = config.vendor_id.to_le_bytes();
    let [pid_lo, pid_hi] = config.product_id.to_le_bytes();
    let [rel_lo, rel_hi] = config.device_release.to_le_bytes();
    [
        18, 1, 0x00, 0x02, // USB 2.0
        0xef, 0x02, 0x01, // composite device with IAD
        64, vid_lo, vid_hi, pid_lo, pid_hi, rel_lo, rel_hi, 1, 2, 0, 1,
    ]
}

fn device_qualifier_descriptor() -> [u8; 10] {
    [
        10,
        USB_DT_DEVICE_QUALIFIER,
        0x00,
        0x02, // USB 2.0
        0xef,
        0x02,
        0x01, // composite device with IAD
        64,
        1, // one configuration
        0,
    ]
}

fn append<const N: usize>(destination: &mut [u8; N], used: &mut usize, bytes: &[u8]) -> bool {
    let Some(end) = used.checked_add(bytes.len()) else {
        return false;
    };
    if end > N {
        return false;
    }
    let target = unsafe { destination.as_mut_ptr().add(*used) };
    for (offset, byte) in bytes.iter().enumerate() {
        unsafe { target.add(offset).write_volatile(*byte) };
    }
    *used = end;
    true
}

fn configuration_descriptor(config: &UsbConfig) -> Result<[u8; CONFIG_DESCRIPTOR_BYTES], i32> {
    validate(config)?;
    let mut descriptor = [0u8; CONFIG_DESCRIPTOR_BYTES];
    let mut used = 0usize;
    let packet_size = if config.speed == 0 { 64u16 } else { 512u16 };
    let [packet_lo, packet_hi] = packet_size.to_le_bytes();
    let [segment_lo, segment_hi] = ECM_MAX_SEGMENT.to_le_bytes();
    let status_interval = if config.speed == 0 { 32 } else { 9 };

    let entries: [&[u8]; 11] = [
        &[
            9,
            2,
            CONFIG_DESCRIPTOR_BYTES as u8,
            0,
            2,
            CONFIGURATION_VALUE,
            0,
            0x80,
            config.max_power_2ma,
        ],
        &[8, 11, CONTROL_INTERFACE, 2, 0x02, 0x06, 0, 0],
        &[9, 4, CONTROL_INTERFACE, 0, 1, 0x02, 0x06, 0, 0],
        &[5, 0x24, 0x00, 0x10, 0x01], // CDC 1.10 header
        &[5, 0x24, 0x06, CONTROL_INTERFACE, DATA_INTERFACE],
        &[
            13, 0x24, 0x0f, 3, 0, 0, 0, 0, 0, segment_lo, segment_hi, 0, 0,
        ],
        &[7, 5, config.notification_in, 0x03, 16, 0, status_interval],
        &[9, 4, DATA_INTERFACE, 0, 0, 0x0a, 0, 0, 0],
        &[9, 4, DATA_INTERFACE, 1, 2, 0x0a, 0, 0, 0],
        &[7, 5, config.bulk_in, 0x02, packet_lo, packet_hi, 0],
        &[7, 5, config.bulk_out, 0x02, packet_lo, packet_hi, 0],
    ];
    for entry in entries {
        if !append(&mut descriptor, &mut used, entry) {
            return Err(-1);
        }
    }
    if used != CONFIG_DESCRIPTOR_BYTES {
        return Err(-1);
    }
    Ok(descriptor)
}

fn other_speed_configuration_descriptor(
    config: &UsbConfig,
) -> Result<[u8; CONFIG_DESCRIPTOR_BYTES], i32> {
    let mut other_speed = *config;
    other_speed.speed ^= 1;
    let mut descriptor = configuration_descriptor(&other_speed)?;
    descriptor[1] = USB_DT_OTHER_SPEED_CONFIGURATION;
    Ok(descriptor)
}

fn ascii_string_descriptor(text: &[u8], output: &mut [u8]) -> Result<usize, i32> {
    let Some(length) = text.len().checked_mul(2).and_then(|n| n.checked_add(2)) else {
        return Err(-1);
    };
    if length > u8::MAX as usize || output.len() < length {
        return Err(-2);
    }
    let target = output.as_mut_ptr();
    unsafe {
        target.write_volatile(length as u8);
        target.add(1).write_volatile(USB_DT_STRING);
    }
    for (index, byte) in text.iter().enumerate() {
        if !byte.is_ascii() {
            return Err(-1);
        }
        unsafe {
            target.add(2 + index * 2).write_volatile(*byte);
            target.add(3 + index * 2).write_volatile(0);
        }
    }
    Ok(length)
}

fn string_descriptor(index: u8, config: &UsbConfig, output: &mut [u8]) -> Result<usize, i32> {
    match index {
        0 => {
            if output.len() < 4 {
                return Err(-2);
            }
            copy_bytes_volatile(output, &[4, USB_DT_STRING, 0x09, 0x04], 4);
            Ok(4)
        }
        1 => ascii_string_descriptor(b"Cannong", output),
        2 => ascii_string_descriptor(b"XNU USB Debug", output),
        3 => {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            let mut mac_text = [0u8; 12];
            let target = mac_text.as_mut_ptr();
            for (index, byte) in config.mac.iter().enumerate() {
                unsafe {
                    target
                        .add(index * 2)
                        .write_volatile(HEX[(byte >> 4) as usize]);
                    target
                        .add(index * 2 + 1)
                        .write_volatile(HEX[(byte & 0x0f) as usize]);
                }
            }
            ascii_string_descriptor(&mac_text, output)
        }
        _ => Err(-1),
    }
}

fn copy_in_data(
    payload: &[u8],
    payload_length: usize,
    requested: u16,
    output: &mut [u8],
) -> Result<Ep0Reply, i32> {
    if requested == 0 {
        return Err(-1);
    }
    if payload_length > payload.len() {
        return Err(-1);
    }
    let length = core::cmp::min(payload_length, requested as usize);
    if output.len() < length {
        return Err(-2);
    }
    copy_bytes_volatile(output, payload, length);
    Ok(Ep0Reply {
        kind: REPLY_DATA,
        action: ACTION_NONE,
        value: 0,
        index: 0,
        length: length as u16,
    })
}

fn handle_setup(
    config: &UsbConfig,
    state: &UsbState,
    setup: &SetupPacket,
    output: &mut [u8],
) -> Result<Ep0Reply, i32> {
    validate(config)?;
    if state.reserved != 0
        || state.address > 127
        || state.configuration > 1
        || state.data_interface_alt > 1
        || (state.configuration == 0 && state.data_interface_alt != 0)
        || (state.configuration == 0 && state.packet_filter != 0)
        || state.packet_filter & !ECM_PACKET_FILTER_MASK != 0
    {
        return Err(-1);
    }

    match (setup.request_type, setup.request) {
        (0x80, USB_REQ_GET_DESCRIPTOR) => {
            let descriptor_type = (setup.value >> 8) as u8;
            let descriptor_index = setup.value as u8;
            match descriptor_type {
                USB_DT_DEVICE if descriptor_index == 0 && setup.index == 0 => {
                    let descriptor = device_descriptor(config);
                    copy_in_data(&descriptor, descriptor.len(), setup.length, output)
                }
                USB_DT_CONFIGURATION if descriptor_index == 0 && setup.index == 0 => {
                    let descriptor = configuration_descriptor(config)?;
                    copy_in_data(&descriptor, descriptor.len(), setup.length, output)
                }
                USB_DT_DEVICE_QUALIFIER if descriptor_index == 0 && setup.index == 0 => {
                    let descriptor = device_qualifier_descriptor();
                    copy_in_data(&descriptor, descriptor.len(), setup.length, output)
                }
                USB_DT_OTHER_SPEED_CONFIGURATION if descriptor_index == 0 && setup.index == 0 => {
                    let descriptor = other_speed_configuration_descriptor(config)?;
                    copy_in_data(&descriptor, descriptor.len(), setup.length, output)
                }
                USB_DT_STRING
                    if (descriptor_index == 0 && setup.index == 0)
                        || (descriptor_index != 0 && setup.index == 0x0409) =>
                {
                    let mut descriptor = [0u8; 32];
                    let length = string_descriptor(descriptor_index, config, &mut descriptor)?;
                    copy_in_data(&descriptor, length, setup.length, output)
                }
                _ => Err(-1),
            }
        }
        (0x80 | 0x81 | 0x82, USB_REQ_GET_STATUS) if setup.value == 0 && setup.length == 2 => {
            let recipient = setup.request_type & 0x1f;
            let valid = match recipient {
                0 => setup.index == 0,
                1 => state.configuration == 1 && setup.index <= DATA_INTERFACE as u16,
                2 => {
                    setup.index <= u8::MAX as u16
                        && endpoint_exists(config, setup.index as u8)
                        && (state.configuration == 1 || setup.index == 0 || setup.index == 0x80)
                }
                _ => false,
            };
            if !valid {
                return Err(-1);
            }
            copy_in_data(&[0, 0], 2, setup.length, output)
        }
        (0x00, USB_REQ_SET_ADDRESS)
            if setup.index == 0
                && setup.length == 0
                && setup.value <= 127
                && state.configuration == 0 =>
        {
            Ok(status_action(ACTION_SET_ADDRESS, setup.value, 0))
        }
        (0x80, USB_REQ_GET_CONFIGURATION)
            if setup.value == 0 && setup.index == 0 && setup.length == 1 && state.address != 0 =>
        {
            copy_in_data(&[state.configuration], 1, setup.length, output)
        }
        (0x00, USB_REQ_SET_CONFIGURATION)
            if setup.index == 0 && setup.length == 0 && setup.value <= 1 && state.address != 0 =>
        {
            Ok(status_action(ACTION_SET_CONFIGURATION, setup.value, 0))
        }
        (0x81, USB_REQ_GET_INTERFACE)
            if setup.value == 0 && setup.length == 1 && state.configuration == 1 =>
        {
            let alternate = match setup.index {
                0 => 0,
                1 => state.data_interface_alt,
                _ => return Err(-1),
            };
            copy_in_data(&[alternate], 1, setup.length, output)
        }
        (0x01, USB_REQ_SET_INTERFACE) if setup.length == 0 && state.configuration == 1 => {
            let valid = match setup.index {
                0 => setup.value == 0,
                1 => setup.value <= 1,
                _ => false,
            };
            if !valid {
                return Err(-1);
            }
            Ok(status_action(
                ACTION_SET_INTERFACE,
                setup.value,
                setup.index,
            ))
        }
        (0x21, CDC_SET_ETHERNET_PACKET_FILTER)
            if setup.index == CONTROL_INTERFACE as u16
                && setup.length == 0
                && setup.value & !ECM_PACKET_FILTER_MASK == 0
                && state.configuration == 1 =>
        {
            Ok(status_action(
                ACTION_SET_PACKET_FILTER,
                setup.value,
                CONTROL_INTERFACE as u16,
            ))
        }
        _ => Err(-1),
    }
}

fn endpoint_exists(config: &UsbConfig, address: u8) -> bool {
    address == 0
        || address == 0x80
        || address == config.notification_in
        || address == config.bulk_in
        || address == config.bulk_out
}

fn copy_bytes_volatile(destination: &mut [u8], source: &[u8], length: usize) {
    if length > destination.len() || length > source.len() {
        return;
    }
    let target = destination.as_mut_ptr();
    for (offset, byte) in source.iter().take(length).enumerate() {
        unsafe { target.add(offset).write_volatile(*byte) };
    }
}

fn status_action(action: u8, value: u16, index: u16) -> Ep0Reply {
    Ep0Reply {
        kind: REPLY_STATUS,
        action,
        value,
        index,
        length: 0,
    }
}

fn commit(state: &mut UsbState, reply: &Ep0Reply) -> Result<(), i32> {
    match reply.action {
        ACTION_NONE => Ok(()),
        ACTION_SET_ADDRESS if reply.value <= 127 && state.configuration == 0 => {
            state.address = reply.value as u8;
            state.data_interface_alt = 0;
            state.packet_filter = 0;
            Ok(())
        }
        ACTION_SET_CONFIGURATION if reply.value <= 1 && state.address != 0 => {
            state.configuration = reply.value as u8;
            state.data_interface_alt = 0;
            state.packet_filter = 0;
            Ok(())
        }
        ACTION_SET_INTERFACE if state.configuration == 1 => match reply.index {
            0 if reply.value == 0 => Ok(()),
            1 if reply.value <= 1 => {
                state.data_interface_alt = reply.value as u8;
                state.packet_filter = 0;
                Ok(())
            }
            _ => Err(-1),
        },
        ACTION_SET_PACKET_FILTER
            if state.configuration == 1
                && reply.index == CONTROL_INTERFACE as u16
                && reply.value & !ECM_PACKET_FILTER_MASK == 0 =>
        {
            state.packet_filter = reply.value;
            Ok(())
        }
        _ => Err(-1),
    }
}

fn output_slice<'a>(output: *mut u8, capacity: usize) -> Result<&'a mut [u8], i32> {
    if capacity == 0 {
        if output.is_null() {
            return Ok(&mut []);
        }
        return Ok(unsafe { core::slice::from_raw_parts_mut(output, 0) });
    }
    if output.is_null() {
        return Err(-2);
    }
    Ok(unsafe { core::slice::from_raw_parts_mut(output, capacity) })
}

/// Build the 18-byte USB 2.0 device descriptor.
///
/// Returns descriptor length, -1 for invalid identity, or -2 for a bad output
/// pointer/capacity.
///
/// # Safety
/// `config` must point to a readable `UsbConfig`. `output` must be writable
/// for `capacity` bytes when capacity is nonzero. The two ranges must not
/// overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_device_descriptor(
    config: *const UsbConfig,
    output: *mut u8,
    capacity: usize,
) -> i32 {
    if config.is_null() {
        return -2;
    }
    let config = unsafe { &*config };
    if validate(config).is_err() {
        return -1;
    }
    if output.is_null() || capacity < DEVICE_DESCRIPTOR_BYTES {
        return -2;
    }
    let descriptor = device_descriptor(config);
    let target = output;
    for (offset, byte) in descriptor.iter().enumerate() {
        unsafe { target.add(offset).write_volatile(*byte) };
    }
    DEVICE_DESCRIPTOR_BYTES as i32
}

/// Build a USB 2.0 CDC-ECM configuration for full or high speed.
///
/// Returns descriptor length, -1 for invalid identity/endpoints, or -2 for an
/// inadequate output buffer.
///
/// # Safety
/// `config` must point to a readable `UsbConfig`. `output` must be writable
/// for `capacity` bytes when capacity is nonzero. The two ranges must not
/// overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ecm_config_descriptor(
    config: *const UsbConfig,
    output: *mut u8,
    capacity: usize,
) -> i32 {
    if config.is_null() {
        return -2;
    }
    let config = unsafe { &*config };
    if capacity < CONFIG_DESCRIPTOR_BYTES || output.is_null() {
        return -2;
    }
    let descriptor = match configuration_descriptor(config) {
        Ok(descriptor) => descriptor,
        Err(code) => return code,
    };
    let target = output;
    for (offset, byte) in descriptor.iter().enumerate() {
        unsafe { target.add(offset).write_volatile(*byte) };
    }
    CONFIG_DESCRIPTOR_BYTES as i32
}

/// Decode one standard or ECM EP0 setup packet without touching hardware.
/// Returns 0 and fills `reply`; -1 means the request should stall; -2 means an
/// invalid pointer/configuration or insufficient response buffer.
///
/// # Safety
/// All input pointers must reference readable values. `state` and `reply` must
/// be writable, and `output` must be writable for `capacity` bytes. The pointer
/// regions must not overlap. The caller applies `reply` only after completing
/// its indicated status stage.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_handle(
    config: *const UsbConfig,
    state: *const UsbState,
    setup: *const SetupPacket,
    output: *mut u8,
    capacity: usize,
    reply: *mut Ep0Reply,
) -> i32 {
    if config.is_null() || state.is_null() || setup.is_null() || reply.is_null() {
        return -2;
    }
    let config = unsafe { &*config };
    let state = unsafe { &*state };
    let setup = unsafe { &*setup };
    let output = match output_slice(output, capacity) {
        Ok(output) => output,
        Err(code) => return code,
    };
    match handle_setup(config, state, setup, output) {
        Ok(result) => {
            unsafe { reply.write(result) };
            0
        }
        Err(code) => code,
    }
}

/// Apply an EP0 action after its status stage has completed.
///
/// # Safety
/// `state` and `reply` must point to writable and readable values respectively.
/// Their memory ranges must not overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_commit(
    state: *mut UsbState,
    reply: *const Ep0Reply,
) -> i32 {
    if state.is_null() || reply.is_null() {
        return -2;
    }
    let state = unsafe { &mut *state };
    let reply = unsafe { &*reply };
    if reply.kind != REPLY_STATUS {
        return -1;
    }
    commit(state, reply).map_or_else(|code| code, |_| 0)
}

/// Start packet-level tracking for a decoded EP0 request.
///
/// `requested_length` is the setup packet's `wLength`; `reply` is the result
/// from `cannong_usb_ep0_handle`. A data response is split into 64-byte EP0
/// packets and may require a terminating ZLP. A no-data request schedules the
/// MTU3 DATAEND operation, which completes its status stage in hardware. No
/// FIFO or controller register is accessed.
///
/// Returns 0 on success, -1 for an inconsistent reply, or -2 for null pointers.
///
/// # Safety
/// `transfer` must be writable and `reply` readable. Their ranges must not
/// overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_transfer_begin(
    transfer: *mut Ep0Transfer,
    requested_length: u16,
    reply: *const Ep0Reply,
) -> i32 {
    if transfer.is_null() || reply.is_null() {
        return -2;
    }
    let reply = unsafe { *reply };
    let (phase, total_length, zero_needed) = match reply.kind {
        REPLY_DATA
            if requested_length != 0
                && reply.action == ACTION_NONE
                && reply.length != 0
                && reply.length <= requested_length
                && reply.length as usize <= CONFIG_DESCRIPTOR_BYTES =>
        {
            let needs_zlp =
                reply.length < requested_length && reply.length % EP0_MAX_PACKET_BYTES == 0;
            (TRANSFER_IN_DATA, reply.length, needs_zlp as u8)
        }
        REPLY_STATUS
            if requested_length == 0
                && reply.length == 0
                && reply.action <= ACTION_SET_PACKET_FILTER =>
        {
            (TRANSFER_DATA_END, 0, 0)
        }
        _ => return -1,
    };
    unsafe {
        transfer.write(Ep0Transfer {
            phase,
            in_flight: IN_FLIGHT_NONE,
            zero_needed,
            zero_sent: 0,
            offset: 0,
            total_length,
            requested_length,
            current_length: 0,
            reply,
        })
    };
    0
}

/// Describe the next EP0 PIO action without performing it.
///
/// Returns 0 on success, -1 for invalid transfer state, or -2 for null
/// pointers. `STEP_TX_DATA` gives the response-buffer range to write to FIFO;
/// `STEP_DATA_END` asks the MTU3 backend to complete the transfer with
/// EP0_DATAEND (and SETUPPKTRDY for a no-data request);
/// `STEP_WAIT_COMPLETE` waits for that handshake; and `STEP_COMPLETE` carries
/// the deferred reply/action after completion.
///
/// # Safety
/// `transfer` must be readable and writable. `step` must be writable. Their
/// ranges must not overlap.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_next(
    transfer: *mut Ep0Transfer,
    step: *mut Ep0PioStep,
) -> i32 {
    if transfer.is_null() || step.is_null() {
        return -2;
    }
    let transfer = unsafe { &mut *transfer };
    if transfer.in_flight != IN_FLIGHT_NONE {
        return -1;
    }

    let mut next = Ep0PioStep::default();
    match transfer.phase {
        TRANSFER_IN_DATA => {
            if transfer.total_length == 0
                || transfer.requested_length == 0
                || transfer.total_length > transfer.requested_length
                || transfer.offset > transfer.total_length
                || transfer.zero_needed > 1
                || transfer.zero_sent > 1
            {
                return -1;
            }
            let length = if transfer.offset < transfer.total_length {
                core::cmp::min(
                    EP0_MAX_PACKET_BYTES,
                    transfer.total_length - transfer.offset,
                )
            } else if transfer.zero_needed != 0 && transfer.zero_sent == 0 {
                0
            } else {
                transfer.phase = TRANSFER_WAIT_COMPLETE;
                next.kind = STEP_DATA_END;
                next.reply = transfer.reply;
                unsafe { step.write(next) };
                return 0;
            };
            transfer.in_flight = IN_FLIGHT_DATA;
            transfer.current_length = length;
            next.kind = STEP_TX_DATA;
            next.offset = transfer.offset;
            next.length = length;
        }
        TRANSFER_DATA_END => {
            if transfer.requested_length != 0 || transfer.total_length != 0 {
                return -1;
            }
            transfer.phase = TRANSFER_WAIT_COMPLETE;
            next.kind = STEP_DATA_END;
            next.reply = transfer.reply;
        }
        TRANSFER_WAIT_COMPLETE => next.kind = STEP_WAIT_COMPLETE,
        TRANSFER_COMPLETE => {
            next.kind = STEP_COMPLETE;
            next.reply = transfer.reply;
        }
        _ => return -1,
    }
    unsafe { step.write(next) };
    0
}

/// Notify the state machine that the current IN packet was acknowledged.
///
/// Returns 0 on success, -1 when no IN data packet is pending, or -2 for a null
/// pointer. A data packet advances the response offset. The next call to
/// `cannong_usb_ep0_next` exposes the following data packet, terminating ZLP,
/// or MTU3 DATAEND operation.
///
/// # Safety
/// `transfer` must be a writable `Ep0Transfer`.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_tx_complete(transfer: *mut Ep0Transfer) -> i32 {
    if transfer.is_null() {
        return -2;
    }
    let transfer = unsafe { &mut *transfer };
    match (transfer.phase, transfer.in_flight) {
        (TRANSFER_IN_DATA, IN_FLIGHT_DATA) => {
            if transfer.current_length > EP0_MAX_PACKET_BYTES
                || (transfer.current_length == 0
                    && (transfer.zero_needed == 0
                        || transfer.zero_sent != 0
                        || transfer.offset != transfer.total_length))
            {
                return -1;
            }
            let Some(offset) = transfer.offset.checked_add(transfer.current_length) else {
                return -1;
            };
            if offset > transfer.total_length {
                return -1;
            }
            transfer.offset = offset;
            if transfer.current_length == 0 {
                transfer.zero_sent = 1;
            }
            transfer.current_length = 0;
            transfer.in_flight = IN_FLIGHT_NONE;
            0
        }
        _ => -1,
    }
}

/// Complete the EP0 status handshake after the backend observes DATAEND clear.
///
/// The MTU3 controller completes the status stage after EP0_DATAEND is set. The
/// backend calls this only after its controller-specific completion signal is
/// observed. Returns 0 on success, -1 for an unexpected phase, or -2 for a null
/// pointer.
///
/// # Safety
/// `transfer` must be a writable `Ep0Transfer`.
#[no_mangle]
pub unsafe extern "C" fn cannong_usb_ep0_dataend_complete(transfer: *mut Ep0Transfer) -> i32 {
    if transfer.is_null() {
        return -2;
    }
    let transfer = unsafe { &mut *transfer };
    if transfer.phase != TRANSFER_WAIT_COMPLETE {
        return -1;
    }
    transfer.phase = TRANSFER_COMPLETE;
    0
}
