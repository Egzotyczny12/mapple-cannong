#ifndef CANNONG_FTS8719_H
#define CANNONG_FTS8719_H

#include <stddef.h>
#include <stdint.h>

#define CANNONG_FTS8719_MAX_TOUCHES 10u
#define CANNONG_FTS8719_REPORT_BYTES 63u
#define CANNONG_FTS8719_WIRE_REPORT_BYTES 62u
#define CANNONG_FTS8719_WIRE_BYTES 64u

#define CANNONG_FTS8719_ERR_ARGUMENT (-1)
#define CANNONG_FTS8719_ERR_LENGTH (-2)
#define CANNONG_FTS8719_ERR_STATUS (-3)
#define CANNONG_FTS8719_ERR_RECOVERY (-4)
#define CANNONG_FTS8719_ERR_POINT_COUNT (-5)
#define CANNONG_FTS8719_ERR_CRC (-6)

struct cannong_fts8719_contact {
	uint8_t id;
	uint8_t phase;
	uint16_t x;
	uint16_t y;
	uint8_t pressure;
	uint8_t area;
};

struct cannong_fts8719_frame {
	uint8_t reported_points;
	uint8_t event_count;
	struct cannong_fts8719_contact contacts[CANNONG_FTS8719_MAX_TOUCHES];
};

#ifdef __cplusplus
extern "C" {
#endif

/* Pure report decoder; it does not access the SPI controller or touch device. */
int32_t cannong_fts8719_parse(const uint8_t *report, size_t report_len,
			      struct cannong_fts8719_frame *output);

/* Check the SPI report CRC trailer before restoring the 0x01 software marker. */
int32_t cannong_fts8719_decode_wire(const uint8_t *wire, size_t wire_len,
				    struct cannong_fts8719_frame *output);

#ifdef __cplusplus
}
#endif

#endif
