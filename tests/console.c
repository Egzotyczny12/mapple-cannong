/* Host harness for the exact XNU translation unit. No framebuffer access. */
#include <assert.h>
#include <stdint.h>
#include <string.h>
#include <arm64/early_console.h>
static char output[2048];
static unsigned used;
static void capture(char c) {
    assert(used < sizeof output - 1);
    output[used++] = c;
}
int main(int argc, char **argv) {
    (void)argv;
    if (argc > 1) {
        early_console_mark(1, "before");
        early_console_disable();
        early_console_mark(2, "after");
        cannong_console_replay(capture);
        assert(strcmp(output, "01 before\n") == 0);
        return 0;
    }
    char label[] = "entry";
    early_console_mark(1, label);
    label[0] = 'X';
    early_console_mark(100, "invalid");
    early_console_mark(20, "ready");
    cannong_console_replay(capture);
    assert(strcmp(output, "01 entry\n20 ready\n") == 0);
    for (unsigned i = 0; i < 500; ++i) early_console_mark(2, "record");
    early_console_disable();
    used = 0;
    cannong_console_replay(capture);
    assert(used > 2000 && output[used - 1] == '\n');
    const uint64_t base = 0x80000000, size = (4352 * 2340 + 16383) & ~16383;
    assert(cannong_scanout_valid(base,size,base,1080,2340,4352,32));
    assert(!cannong_scanout_valid(base,size-1,base,1080,2340,4352,32));
    assert(!cannong_scanout_valid(base,size,base+1,1080,2340,4352,32));
    assert(!cannong_scanout_valid(base,size,base,1080,2340,4096,32));
    assert(!cannong_scanout_valid(base,size,base,1080,2340,4352,16));
    assert(!cannong_scanout_valid(UINT64_MAX,size,UINT64_MAX,1080,2340,4352,32));
}
