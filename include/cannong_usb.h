#ifndef CANNONG_USB_H
#define CANNONG_USB_H

#include <stddef.h>
#include <stdint.h>

enum cannong_usb_speed {
	CANNONG_USB_FULL_SPEED = 0,
	CANNONG_USB_HIGH_SPEED = 1,
};

enum cannong_usb_ep0_kind {
	CANNONG_USB_EP0_DATA = 1,
	CANNONG_USB_EP0_STATUS = 2,
};

enum cannong_usb_ep0_action {
	CANNONG_USB_ACTION_NONE = 0,
	CANNONG_USB_ACTION_SET_ADDRESS = 1,
	CANNONG_USB_ACTION_SET_CONFIGURATION = 2,
	CANNONG_USB_ACTION_SET_INTERFACE = 3,
	CANNONG_USB_ACTION_SET_PACKET_FILTER = 4,
};

enum cannong_usb_ep0_step_kind {
	CANNONG_USB_STEP_TX_DATA = 1,
	CANNONG_USB_STEP_DATA_END = 2,
	CANNONG_USB_STEP_WAIT_COMPLETE = 3,
	CANNONG_USB_STEP_COMPLETE = 4,
};

enum cannong_mtu3_ep0_result {
	CANNONG_MTU3_EP0_WAITING = 0,
	CANNONG_MTU3_EP0_PROGRESS = 1,
	CANNONG_MTU3_EP0_COMPLETE = 2,
	CANNONG_MTU3_EP0_STALLED = 3,
};

/* Layouts match the repr(C) types in src/usb.rs. */
struct cannong_usb_config {
	uint16_t vendor_id;
	uint16_t product_id;
	uint16_t device_release;
	uint8_t speed; /* enum cannong_usb_speed */
	uint8_t notification_in;
	uint8_t bulk_in;
	uint8_t bulk_out;
	uint8_t max_power_2ma;
	uint8_t reserved;
	uint8_t mac[6]; /* locally administered unicast */
};

struct cannong_usb_state {
	uint8_t address;
	uint8_t configuration;
	uint8_t data_interface_alt;
	uint8_t reserved;
	uint16_t packet_filter;
};

/* value, index and length are host-endian after setup-packet decoding. */
struct cannong_usb_setup {
	uint8_t request_type;
	uint8_t request;
	uint16_t value;
	uint16_t index;
	uint16_t length;
};

struct cannong_usb_ep0_reply {
	uint8_t kind; /* enum cannong_usb_ep0_kind */
	uint8_t action; /* apply deferred state action after status completion */
	uint16_t value;
	uint16_t index;
	uint16_t length;
};

/* Caller-owned sequencing state; all fields are maintained by the Rust API. */
struct cannong_usb_ep0_transfer {
	uint8_t phase;
	uint8_t in_flight;
	uint8_t zero_needed;
	uint8_t zero_sent;
	uint16_t offset;
	uint16_t total_length;
	uint16_t requested_length;
	uint16_t current_length;
	struct cannong_usb_ep0_reply reply;
};

struct cannong_usb_ep0_step {
	uint8_t kind; /* enum cannong_usb_ep0_step_kind */
	uint8_t reserved;
	uint16_t offset;
	uint16_t length;
	struct cannong_usb_ep0_reply reply;
};

/* Persistent controller state for native, polled MTU3 EP0 service. */
struct cannong_mtu3_ep0 {
	struct cannong_usb_config config;
	struct cannong_usb_state state;
	struct cannong_usb_ep0_reply reply;
	struct cannong_usb_ep0_transfer transfer;
	uint8_t response[88];
	uint8_t active;
	uint8_t wait;
	uint8_t no_data;
	uint8_t reserved;
};

/* One active DMA buffer tracked by the software-only MTU3 QMU ring. */
struct cannong_mtu3_qmu_slot {
	uint32_t buffer_offset;
	uint32_t buffer_capacity;
	uint32_t transfer_length;
	uint32_t active;
};

/* Three descriptors with one reserved as the CPU-owned QMU sentinel. */
struct cannong_mtu3_qmu_ring {
	uint32_t magic;
	uint32_t descriptor_offset;
	uint8_t enqueue;
	uint8_t dequeue;
	uint8_t direction; /* 0 TX, 1 RX */
	uint8_t pending;
	struct cannong_mtu3_qmu_slot slots[3];
};

#if defined(__cplusplus)
static_assert(sizeof(struct cannong_mtu3_ep0) == 144,
	      "cannong_mtu3_ep0 Rust ABI size mismatch");
static_assert(alignof(struct cannong_mtu3_ep0) == 2,
	      "cannong_mtu3_ep0 Rust ABI alignment mismatch");
static_assert(sizeof(struct cannong_mtu3_qmu_slot) == 16,
	      "cannong_mtu3_qmu_slot Rust ABI size mismatch");
static_assert(sizeof(struct cannong_mtu3_qmu_ring) == 60,
	      "cannong_mtu3_qmu_ring Rust ABI size mismatch");
static_assert(alignof(struct cannong_mtu3_qmu_ring) == 4,
	      "cannong_mtu3_qmu_ring Rust ABI alignment mismatch");
#else
_Static_assert(sizeof(struct cannong_mtu3_ep0) == 144,
	       "cannong_mtu3_ep0 Rust ABI size mismatch");
_Static_assert(_Alignof(struct cannong_mtu3_ep0) == 2,
	       "cannong_mtu3_ep0 Rust ABI alignment mismatch");
_Static_assert(sizeof(struct cannong_mtu3_qmu_slot) == 16,
	       "cannong_mtu3_qmu_slot Rust ABI size mismatch");
_Static_assert(sizeof(struct cannong_mtu3_qmu_ring) == 60,
	       "cannong_mtu3_qmu_ring Rust ABI size mismatch");
_Static_assert(_Alignof(struct cannong_mtu3_qmu_ring) == 4,
	       "cannong_mtu3_qmu_ring Rust ABI alignment mismatch");
#endif

int32_t cannong_usb_device_descriptor(const struct cannong_usb_config *config,
				      uint8_t *output, size_t capacity);
int32_t cannong_usb_ecm_config_descriptor(const struct cannong_usb_config *config,
					  uint8_t *output, size_t capacity);
/* EP0 handle returns 0, -1 for a stall, or -2 for invalid pointers/buffer. */
int32_t cannong_usb_ep0_handle(const struct cannong_usb_config *config,
			       const struct cannong_usb_state *state,
			       const struct cannong_usb_setup *setup,
			       uint8_t *output, size_t capacity,
			       struct cannong_usb_ep0_reply *reply);
int32_t cannong_usb_ep0_commit(struct cannong_usb_state *state,
			       const struct cannong_usb_ep0_reply *reply);
/* Begin after handle; copy TX_DATA ranges to FIFO and report each IN packet
 * with tx_complete. Map DATA_END to MTU3 EP0_DATAEND (also SETUPPKTRDY for
 * no-data requests), wait for the controller handshake, report it with
 * dataend_complete, then commit status actions after STEP_COMPLETE. */
int32_t cannong_usb_ep0_transfer_begin(struct cannong_usb_ep0_transfer *transfer,
				       uint16_t requested_length,
				       const struct cannong_usb_ep0_reply *reply);
int32_t cannong_usb_ep0_next(struct cannong_usb_ep0_transfer *transfer,
			     struct cannong_usb_ep0_step *step);
int32_t cannong_usb_ep0_tx_complete(struct cannong_usb_ep0_transfer *transfer);
int32_t cannong_usb_ep0_dataend_complete(struct cannong_usb_ep0_transfer *transfer);

/* No MMIO. Context storage follows struct cannong_mtu3_ep0 above. */
int32_t cannong_mtu3_ep0_init(struct cannong_mtu3_ep0 *context,
			      const struct cannong_usb_config *config);
/* One bounded transition per call. Requires mode=owned=1 and uncached,
 * exclusively owned 16 KiB mappings for physical 0x10000000, 0x1000c000,
 * and 0x11200000. The implementation rechecks controller power/clock/VBUS
 * and waits for the configured USB 2.0 link speed. */
int32_t cannong_mtu3_ep0_service(struct cannong_mtu3_ep0 *context,
				 uint32_t mode, uint32_t owned,
				 volatile uint8_t *infra_page,
				 volatile uint8_t *pll_page,
				 volatile uint8_t *usb_page);

/* Software-only QMU ring helpers. Cache callbacks implement XNU PoC sync.
 * Keep the context outside the DMA arena. Serialize access and enqueue only
 * while the QMU is stopped at its sentinel. Offsets/capacities are 64-byte
 * aligned; these helpers never access MMIO. */
typedef void (*cannong_mtu3_cache_sync_t)(size_t address, size_t length);
int32_t cannong_mtu3_qmu_ring_init(struct cannong_mtu3_qmu_ring *ring,
				   size_t descriptor_offset, uint32_t direction);
int32_t cannong_mtu3_qmu_ring_base(const struct cannong_mtu3_qmu_ring *ring,
				   uint64_t *out_pa);
int32_t cannong_mtu3_qmu_ring_enqueue(
	struct cannong_mtu3_qmu_ring *ring, size_t buffer_offset,
	size_t buffer_capacity, size_t transfer_length, uint32_t zero_packet,
	cannong_mtu3_cache_sync_t clean, cannong_mtu3_cache_sync_t flush,
	uint32_t *out_slot);
int32_t cannong_mtu3_qmu_ring_reap(
	struct cannong_mtu3_qmu_ring *ring, uint64_t current_pa,
	cannong_mtu3_cache_sync_t flush, uint32_t *out_slot,
	uint32_t *out_length);

#endif
