/* Stands in for librtlsdr in tests: one receiver that delivers a counting
 * pattern in blocks and remembers what was asked of it. */
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <unistd.h>

typedef void (*callback)(unsigned char *, uint32_t, void *);

static int device;
static atomic_int open_now, reading, cancelled;
static atomic_uint freq;

uint32_t rtlsdr_get_device_count(void) { return 1; }
const char *rtlsdr_get_device_name(uint32_t i) { return i ? "" : "Fake receiver"; }
int rtlsdr_open(void **dev, uint32_t i) {
    if (atomic_exchange(&open_now, 1)) return -6; /* busy */
    *dev = &device;
    return (int)i;
}
int rtlsdr_close(void *dev) {
    (void)dev;
    if (atomic_load(&reading)) abort(); /* closed under the reader */
    atomic_store(&open_now, 0);
    return 0;
}
int rtlsdr_set_center_freq(void *dev, uint32_t hz) {
    (void)dev;
    if (hz > 1766000000u) return -1;
    atomic_store(&freq, hz);
    return 0;
}
uint32_t rtlsdr_get_center_freq(void *dev) { (void)dev; return atomic_load(&freq); }
int rtlsdr_set_sample_rate(void *dev, uint32_t r) { (void)dev; return r ? 0 : -1; }
int rtlsdr_set_tuner_gain_mode(void *dev, int m) { (void)dev; (void)m; return 0; }
int rtlsdr_get_tuner_gains(void *dev, int *g) { (void)dev; if (g) g[0] = 200; return 1; }
int rtlsdr_set_tuner_gain(void *dev, int g) { (void)dev; (void)g; return 0; }
int rtlsdr_reset_buffer(void *dev) { (void)dev; return 0; }
int rtlsdr_read_sync(void *dev, void *b, int len, int *n) { (void)dev; (void)b; *n = len; return 0; }
int rtlsdr_get_tuner_type(void *dev) { (void)dev; return 5; }

int rtlsdr_cancel_async(void *dev) {
    (void)dev;
    if (!atomic_load(&reading)) return -2;
    atomic_store(&cancelled, 1);
    return 0;
}
int rtlsdr_read_async(void *dev, callback cb, void *ctx, uint32_t num, uint32_t len) {
    (void)dev; (void)num;
    usleep(20000); /* a slow start: an early cancel must be repeated */
    unsigned char *b = malloc(len), next = 0;
    atomic_store(&cancelled, 0);
    atomic_store(&reading, 1);
    while (!atomic_load(&cancelled)) {
        /* 2 000 000 000 Hz cannot be tuned; 99 MHz means "unplugged". */
        if (atomic_load(&freq) == 99000000u) break;
        for (uint32_t i = 0; i < len; i++) b[i] = next++;
        cb(b, len, ctx);
        usleep(1000);
    }
    free(b);
    atomic_store(&reading, 0);
    return 0;
}
