/* Native C ABI around xombe for dv8-ambe. Heap state, one codec per context. */
#include <stdlib.h>
#include "xombe.h"

typedef struct {
    xombe_dec_mem mem;
    xombe_dec *dec;
} dv8_dec;

void *dv8_dec_new(int codec) {
    dv8_dec *d = (dv8_dec *)calloc(1, sizeof(*d));
    if (d == NULL) return NULL;
    d->dec = xombe_dec_init(&d->mem, codec ? XOMBE_DSTAR : XOMBE_DMR);
    if (d->dec == NULL) { free(d); return NULL; }
    return d;
}

int dv8_dec_frame(void *p, const uint8_t in[9], int16_t pcm[160]) {
    dv8_dec *d = (dv8_dec *)p;
    if (d == NULL || d->dec == NULL) return -1;
    for (int i = 0; i < 2; i++) {
        if (xombe_dec_frame(d->dec, in, 0, pcm) == 1) return 1;
    }
    return 0;
}

void dv8_dec_free(void *p) {
    free(p);
}

typedef struct {
    xombe_enc_mem mem;
    xombe_enc *enc;
    int codec;
} dv8_enc;

void *dv8_enc_new(int codec) {
    dv8_enc *e = (dv8_enc *)calloc(1, sizeof(*e));
    if (e == NULL) return NULL;
    xombe_enc_cfg cfg;
    xombe_enc_cfg_default(&cfg);
    cfg.outputs = codec ? XOMBE_ENC_DSTAR : XOMBE_ENC_DMR;
    e->enc = xombe_enc_init(&e->mem, &cfg);
    e->codec = codec;
    if (e->enc == NULL) { free(e); return NULL; }
    return e;
}

int dv8_enc_frame(void *p, const int16_t pcm[160], uint8_t out[9]) {
    dv8_enc *e = (dv8_enc *)p;
    if (e == NULL || e->enc == NULL) return -1;
    return e->codec ? xombe_enc_frame(e->enc, pcm, NULL, NULL, out)
                    : xombe_enc_frame(e->enc, pcm, NULL, out, NULL);
}

int dv8_enc_flush(void *p, uint8_t out[9]) {
    dv8_enc *e = (dv8_enc *)p;
    if (e == NULL || e->enc == NULL) return -1;
    return e->codec ? xombe_enc_frame(e->enc, NULL, NULL, NULL, out)
                    : xombe_enc_frame(e->enc, NULL, NULL, out, NULL);
}

int dv8_enc_delay(void *p) {
    dv8_enc *e = (dv8_enc *)p;
    return (e && e->enc) ? xombe_enc_delay(e->enc) : 0;
}

void dv8_enc_free(void *p) {
    free(p);
}
