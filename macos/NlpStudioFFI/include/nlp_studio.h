/* C ABI for the Rust static library (build with scripts/build-rust-ffi.sh).
   Link the static archive with CoreFoundation (transitively via Foundation
   in a Swift app).
   If a call fails inside Rust it returns the same value as for a NULL
   handle (NULL, false, 0 or empty JSON) and queues an error toast; the
   handle stays usable. */
#ifndef NLP_STUDIO_H
#define NLP_STUDIO_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque session handle created by nlp_session_new. */
typedef struct FfiHandle FfiHandle;

/* Called (on a background thread) when session work finishes and the UI
   should tick/drain events. May be NULL. */
typedef void (*NlpWakeCallback)(void *ctx);

/* Create a handle. NULL config_dir uses the platform config directory;
   NULL open_path opens no folder/file. */
FfiHandle *nlp_session_new(const char *config_dir, const char *open_path,
                           NlpWakeCallback wake_cb, void *wake_ctx);
/* Free a handle from nlp_session_new; NULL is a no-op. */
void nlp_session_free(FfiHandle *h);
/* Free a string returned by any *_json function; NULL is a no-op. */
void nlp_string_free(char *s);

/* --- Image views -------------------------------------------------------
   Borrowed buffers owned by the handle. They stay valid until the handle
   is freed, the image is replaced/released, or (for GPU views) the next
   preview update installs new data. Copy the bytes you need. `len`
   counts elements of the pointer's type. */
typedef struct NlpRgbImageView {
    uint64_t id;
    uint32_t width;
    uint32_t height;
    const uint8_t *ptr;
    size_t len;
} NlpRgbImageView;

typedef struct NlpRgbaImageView {
    uint64_t id;
    uint32_t width;
    uint32_t height;
    const uint8_t *ptr;
    size_t len;
} NlpRgbaImageView;

typedef struct NlpNegDataView {
    uint64_t id;
    uint32_t width;
    uint32_t height;
    const float *ptr; /* RGBA32F densities, len == width*height*4 */
    size_t len;
} NlpNegDataView;

typedef struct NlpLocalDataView {
    uint64_t id;
    uint32_t width;
    uint32_t height;
    const float *ptr; /* R32F dodge & burn stops, len == width*height */
    size_t len;
} NlpLocalDataView;

typedef struct NlpGpuViewData {
    uint64_t id;
    const float *tables_ptr; /* vec4 tables, len == tables_len floats */
    size_t tables_len;
    float look[4];
    float out0[4];
    float out1[4];
    float out2[4];
    float local_k;
    uint64_t local_id; /* 0 = no local map */
    float lut_dmin;
    float lut_dmax;
    uint32_t lut_size;
} NlpGpuViewData;

/* Opaque lease pinning a borrowed view's backing buffer until freed. */
typedef struct NlpLease NlpLease;
/* Free a lease from any nlp_acquire_* call; NULL is a no-op. */
void nlp_lease_free(NlpLease *lease);

/* Readout at (u, v) without JSON; false when nothing is rendered. */
typedef struct NlpReadout {
    uint8_t valid;
    uint8_t r;
    uint8_t g;
    uint8_t b;
    uint8_t has_density;
    float d0;
    float d1;
    float d2;
} NlpReadout;

/* --- Session driving --------------------------------------------------- */
void nlp_set_time(FfiHandle *h, double time);
/* Deserialize json as a session Action and dispatch it; true on success. */
bool nlp_dispatch_json(FfiHandle *h, const char *json);
/* Advance background work for the shown frames. */
void nlp_tick(FfiHandle *h, const size_t *visible_ptr, size_t visible_len,
              bool negatives_shown);
/* JSON array of SessionEvents; drains the queue. */
char *nlp_take_events_json(FfiHandle *h);
/* Cheap revision counters to skip snapshot JSON work when unchanged. */
uint64_t nlp_session_revision(const FfiHandle *h);
uint64_t nlp_preview_epoch(const FfiHandle *h);
/* Roll/projects snapshot JSON. */
char *nlp_roll_snapshot_json(FfiHandle *h);
/* Editor snapshot JSON, or NULL when no editor frame is open. */
char *nlp_editor_snapshot_json(FfiHandle *h);
/* Flush pending saves. */
void nlp_flush_on_close(FfiHandle *h);
/* All preset lists as one JSON object (enum lists use the serde variant
   names that Settings JSON deserializes back). */
char *nlp_presets_json(void);
/* {"file_name": ..., "output_dir": ...} for frame index under the given
   ExportSettings JSON, or NULL for an invalid frame. */
char *nlp_export_preview_name_json(FfiHandle *h, size_t index,
                                   const char *settings_json);

/* --- Preview ----------------------------------------------------------- */
void nlp_invalidate_preview(FfiHandle *h);
/* One preview update for req JSON {index, dragging, cropping, before,
   split, clip_shadows, clip_highlights, gpu, override_settings?}. CPU outputs are stored in
   the session image registry (replaced slots are released). Reply JSON:
   {dirty, gpu_neg_id, gpu_view_id, gpu_before_id, gpu_local_id,
    cpu_preview_id, cpu_before_id, clip_id, size}; NULL on failure. */
char *nlp_update_preview_json(FfiHandle *h, const char *req_json);
bool nlp_get_gpu_neg(const FfiHandle *h, NlpNegDataView *out);
bool nlp_get_gpu_view(const FfiHandle *h, bool before_slot, NlpGpuViewData *out);
bool nlp_get_gpu_local(const FfiHandle *h, bool before_slot, NlpLocalDataView *out);
bool nlp_get_image_rgb(const FfiHandle *h, uint64_t id, NlpRgbImageView *out);
bool nlp_get_image_rgba(const FfiHandle *h, uint64_t id, NlpRgbaImageView *out);
bool nlp_release_image(FfiHandle *h, uint64_t id);
/* Leased variants: fill `out` and return a token pinning the backing buffer
   against preview replacement / image release until nlp_lease_free. NULL on
   failure. */
NlpLease *nlp_acquire_gpu_neg(const FfiHandle *h, NlpNegDataView *out);
NlpLease *nlp_acquire_gpu_view(const FfiHandle *h, bool before_slot, NlpGpuViewData *out);
NlpLease *nlp_acquire_gpu_local(const FfiHandle *h, bool before_slot, NlpLocalDataView *out);
NlpLease *nlp_acquire_image_rgba(const FfiHandle *h, uint64_t id, NlpRgbaImageView *out);
/* Compact readout at (u, v), false when nothing is rendered. */
bool nlp_readout(const FfiHandle *h, float u, float v, NlpReadout *out);
/* {"text": "RGB .. · D ..", "rgb": [r,g,b], "density": [d0,d1,d2]|null}
   at (u, v), or NULL when nothing is rendered. */
char *nlp_readout_json(const FfiHandle *h, float u, float v);
/* Render frame index with the CPU Renderer (no sharpening, like the GPU
   shader) into a registered RGB8 image named by out. */
bool nlp_render_cpu_reference_rgb(FfiHandle *h, size_t index, NlpRgbImageView *out);

/* --- Tools ------------------------------------------------------------- */
bool nlp_pick_wb(FfiHandle *h, size_t index, float u, float v);
bool nlp_pick_film_base(FfiHandle *h, size_t index, float u, float v);
/* {"crop": [f32;4], "straighten": f32} or NULL (plus a toast). */
char *nlp_detect_crop_json(FfiHandle *h, size_t index);
/* Fit insets JSON ([l,t,r,b]) to the CropAspect variant name or label
   (e.g. "TwoThree" or "2:3"); returns the fitted insets array JSON. */
char *nlp_crop_fit_aspect_json(const FfiHandle *h, const char *insets_json,
                               uint8_t rotation, const char *aspect, bool swapped);
/* Place a heal spot from {points: [[u,v],...], rect: [x,y,w,h], radius?,
   opacity?, mode?}; commits it and replies {"index": n, "selected": n}. */
char *nlp_heal_place_spot_json(FfiHandle *h, size_t index, const char *req_json);
bool nlp_canvas_to_uv(const FfiHandle *h, size_t index, float rect_x, float rect_y,
                      float rect_w, float rect_h, float px, float py,
                      float *out_u, float *out_v);
bool nlp_canvas_to_screen(const FfiHandle *h, size_t index, float rect_x, float rect_y,
                          float rect_w, float rect_h, float u, float v,
                          float *out_x, float *out_y);
/* Grayscale RGBA8 visualize-spots overlay at the given level (0..1). */
bool nlp_get_visualize_spots_image(FfiHandle *h, float level, NlpRgbaImageView *out);
/* Cached overlay id for the level, or 0 when it would be (re)built. */
uint64_t nlp_visualize_spots_id(const FfiHandle *h, float level);
/* Dodge & burn overlay (warm = dodge, blue = burn) as RGBA8. */
bool nlp_get_burn_overlay_image(FfiHandle *h, NlpRgbaImageView *out);
/* Cached burn overlay id, or 0 when it would be (re)built. */
uint64_t nlp_burn_overlay_id(const FfiHandle *h);
/* Write the modelled ColorChecker synth negative, ev stops over. */
bool nlp_write_synth_negative(const char *path, double ev);

#ifdef __cplusplus
}
#endif

#endif /* NLP_STUDIO_H */
