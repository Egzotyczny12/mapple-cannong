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

#endif
