#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <libdrm/drm_fourcc.h>
#include <poll.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <termios.h>
#include <unistd.h>

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/avutil.h>
#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_vaapi.h>
#include <libavutil/pixdesc.h>

#include <va/va.h>
#include <va/va_drm.h>
#include <va/va_drmcommon.h>
#include <va/va_vpp.h>

#include <wayland-client.h>

#include "linux-dmabuf-v1-client-protocol.h"
#include "viewporter-client-protocol.h"
#include "wlr-layer-shell-unstable-v1-client-protocol.h"

#define VW_SLOTS 3
#define VW_MAX_MODS 128
#define VW_MAX_OUTPUTS 16

/* Fit modes matching Windows LiteWallpaper & common wallpaper tools */
enum {
    VW_FIT_COVER = 0,
    VW_FIT_CONTAIN = 1,
    VW_FIT_STRETCH = 2,
};

/* Output formats */
enum {
    VW_FMT_XRGB8888 = 0,
    VW_FMT_NV12 = 1,
};

/* Scaling quality */
enum {
    VW_SCALE_FAST = 0,
    VW_SCALE_DEFAULT = 1,
    VW_SCALE_HQ = 2,
};

struct vw_mod_entry {
    uint32_t fourcc;
    uint32_t _pad;
    uint64_t modifier;
};

struct vw_output {
    uint32_t registry_name;
    struct wl_output *proxy;
    char name[64];
    int32_t mode_w;
    int32_t mode_h;
    int32_t scale;
};

struct vw_slot {
    struct wl_buffer *buffer;
    VASurfaceID surf;
    AVFrame *pinned_frame; /* only used in --no-vebox direct mode */
    volatile int busy;
};

typedef struct vw_wl {
    struct wl_display *display;
    struct wl_registry *registry;
    struct wl_compositor *compositor;
    struct zwlr_layer_shell_v1 *layer_shell;
    struct wp_viewporter *viewporter;
    struct zwp_linux_dmabuf_v1 *dmabuf;
    uint32_t dmabuf_version;
    struct zwp_linux_dmabuf_feedback_v1 *dmabuf_feedback;

    struct vw_output outputs[VW_MAX_OUTPUTS];
    int num_outputs;
    int chosen_output;

    /* Supported (fourcc, modifier) pairs reported by compositor */
    struct vw_mod_entry *fmt_table;
    size_t fmt_table_len;
    struct vw_mod_entry supported_mods[VW_MAX_MODS];
    int num_mods;

    struct wl_surface *surface;
    struct zwlr_layer_surface_v1 *layer_surface;
    struct wp_viewport *viewport;
    struct wl_callback *frame_cb;

    uint32_t logical_w;
    uint32_t logical_h;
    int configured;
    int closed;
    int frame_pending;

    struct vw_slot slots[VW_SLOTS];
    uint32_t buf_w;
    uint32_t buf_h;
    int verbose;
} vw_wl_t;

typedef struct vw_video {
    char dev_path[64];
    AVBufferRef *hw_device_ctx;
    VADisplay va_dpy;

    AVFormatContext *fmt_ctx;
    AVCodecContext *codec_ctx;
    AVPacket *pkt;
    AVFrame *frame;
    int video_stream;

    double fps;
    double duration_s;
    int src_w;
    int src_h;

    /* VeBox (VAEntrypointVideoProc) */
    VAConfigID vpp_cfg;
    VAContextID vpp_ctx;
    VAContextID vpp_trans_ctx;
    int vpp_ready;
    uint32_t vpp_out_w;
    uint32_t vpp_out_h;
    int out_fmt; /* VW_FMT_* */
    int vpp_created_surfaces;
    int cb_supported;
    VAProcFilterCapColorBalance cb_caps[VAProcColorBalanceCount];
    VASurfaceID prev_surf;
    VASurfaceID next_surf;
    int has_prev;
    int has_next;
    int verbose;
} vw_video_t;

/* ------------------------------------------------------------------------- */
/* Intel DRM render node discovery                                           */
/* ------------------------------------------------------------------------- */

int vw_find_intel_render_node(char *out_path, size_t out_len) {
    DIR *dir = opendir("/dev/dri");
    if (!dir)
        return -1;

    int best_num = 100000;
    char best_path[64] = {0};

    struct dirent *de;
    while ((de = readdir(dir)) != NULL) {
        if (strncmp(de->d_name, "renderD", 7) != 0)
            continue;
        char sys_path[256];
        snprintf(sys_path, sizeof(sys_path), "/sys/class/drm/%s/device/vendor", de->d_name);
        FILE *f = fopen(sys_path, "r");
        if (!f)
            continue;
        unsigned int vendor = 0;
        int ok = (fscanf(f, "0x%x", &vendor) == 1);
        fclose(f);
        if (ok && vendor == 0x8086) {
            int num = atoi(de->d_name + 7);
            if (num < best_num) {
                best_num = num;
                snprintf(best_path, sizeof(best_path), "/dev/dri/%s", de->d_name);
            }
        }
    }
    closedir(dir);

    if (!best_path[0])
        return -1;
    snprintf(out_path, out_len, "%s", best_path);
    return 0;
}

static void record_mod(vw_wl_t *wl, uint32_t fourcc, uint64_t mod) {
    if (fourcc != DRM_FORMAT_XRGB8888 && fourcc != DRM_FORMAT_NV12)
        return;
    for (int i = 0; i < wl->num_mods; i++) {
        if (wl->supported_mods[i].fourcc == fourcc && wl->supported_mods[i].modifier == mod)
            return;
    }
    if (wl->num_mods < VW_MAX_MODS) {
        wl->supported_mods[wl->num_mods].fourcc = fourcc;
        wl->supported_mods[wl->num_mods]._pad = 0;
        wl->supported_mods[wl->num_mods].modifier = mod;
        wl->num_mods++;
    }
}

int vw_wl_supports_fourcc(const vw_wl_t *wl, uint32_t fourcc) {
    if (wl->num_mods == 0)
        return 1; /* compositor gave no modifier table */
    for (int i = 0; i < wl->num_mods; i++) {
        if (wl->supported_mods[i].fourcc == fourcc)
            return 1;
    }
    return 0;
}

int vw_wl_supports_nv12(const vw_wl_t *wl) {
    return vw_wl_supports_fourcc(wl, DRM_FORMAT_NV12);
}

static int mod_is_supported(const vw_wl_t *wl, uint32_t fourcc, uint64_t mod) {
    if (wl->num_mods == 0)
        return 1; /* compositor didn't report a list; try anyway */
    for (int i = 0; i < wl->num_mods; i++) {
        if (wl->supported_mods[i].fourcc == fourcc && wl->supported_mods[i].modifier == mod)
            return 1;
    }
    return 0;
}

/* ------------------------------------------------------------------------- */
/* Wayland listeners                                                         */
/* ------------------------------------------------------------------------- */

static void output_geometry(void *data, struct wl_output *o, int32_t x, int32_t y,
                            int32_t pw, int32_t ph, int32_t subpixel,
                            const char *make, const char *model, int32_t transform) {}

static void output_mode(void *data, struct wl_output *o, uint32_t flags,
                        int32_t width, int32_t height, int32_t refresh) {
    struct vw_output *out = data;
    if (flags & WL_OUTPUT_MODE_CURRENT) {
        out->mode_w = width;
        out->mode_h = height;
    }
}

static void output_done(void *data, struct wl_output *o) {}

static void output_scale(void *data, struct wl_output *o, int32_t factor) {
    struct vw_output *out = data;
    out->scale = factor > 0 ? factor : 1;
}

static void output_name(void *data, struct wl_output *o, const char *name) {
    struct vw_output *out = data;
    snprintf(out->name, sizeof(out->name), "%s", name ? name : "");
}

static void output_description(void *data, struct wl_output *o, const char *desc) {}

static const struct wl_output_listener output_listener = {
    .geometry = output_geometry,
    .mode = output_mode,
    .done = output_done,
    .scale = output_scale,
    .name = output_name,
    .description = output_description,
};

static void dmabuf_format(void *data, struct zwp_linux_dmabuf_v1 *d, uint32_t format) {}

static void dmabuf_modifier(void *data, struct zwp_linux_dmabuf_v1 *d,
                            uint32_t format, uint32_t mod_hi, uint32_t mod_lo) {
    vw_wl_t *wl = data;
    uint64_t mod = ((uint64_t)mod_hi << 32) | (uint64_t)mod_lo;
    record_mod(wl, format, mod);
}

static const struct zwp_linux_dmabuf_v1_listener dmabuf_listener = {
    .format = dmabuf_format,
    .modifier = dmabuf_modifier,
};

static void fb_done(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb) {}

static void fb_format_table(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb,
                            int32_t fd, uint32_t size) {
    vw_wl_t *wl = data;
    if (wl->fmt_table) {
        munmap(wl->fmt_table, wl->fmt_table_len);
        wl->fmt_table = NULL;
        wl->fmt_table_len = 0;
    }
    void *ptr = mmap(NULL, size, PROT_READ, MAP_PRIVATE, fd, 0);
    close(fd);
    if (ptr != MAP_FAILED) {
        wl->fmt_table = ptr;
        wl->fmt_table_len = size;
    }
}

static void fb_main_device(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb,
                           struct wl_array *device) {}

static void fb_tranche_done(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb) {}

static void fb_tranche_target_device(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb,
                                     struct wl_array *device) {}

static void fb_tranche_formats(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb,
                               struct wl_array *indices) {
    vw_wl_t *wl = data;
    if (!wl->fmt_table)
        return;
    size_t max_entries = wl->fmt_table_len / sizeof(struct vw_mod_entry);
    uint16_t *idx;
    wl_array_for_each(idx, indices) {
        if (*idx < max_entries) {
            record_mod(wl, wl->fmt_table[*idx].fourcc, wl->fmt_table[*idx].modifier);
        }
    }
}

static void fb_tranche_flags(void *data, struct zwp_linux_dmabuf_feedback_v1 *fb,
                             uint32_t flags) {}

static const struct zwp_linux_dmabuf_feedback_v1_listener fb_listener = {
    .done = fb_done,
    .format_table = fb_format_table,
    .main_device = fb_main_device,
    .tranche_done = fb_tranche_done,
    .tranche_target_device = fb_tranche_target_device,
    .tranche_formats = fb_tranche_formats,
    .tranche_flags = fb_tranche_flags,
};

static void registry_global(void *data, struct wl_registry *reg, uint32_t name,
                            const char *interface, uint32_t version) {
    vw_wl_t *wl = data;
    if (strcmp(interface, wl_compositor_interface.name) == 0) {
        uint32_t v = version < 6 ? version : 6;
        wl->compositor = wl_registry_bind(reg, name, &wl_compositor_interface, v);
    } else if (strcmp(interface, zwlr_layer_shell_v1_interface.name) == 0) {
        uint32_t v = version < 4 ? version : 4;
        wl->layer_shell = wl_registry_bind(reg, name, &zwlr_layer_shell_v1_interface, v);
    } else if (strcmp(interface, wp_viewporter_interface.name) == 0) {
        wl->viewporter = wl_registry_bind(reg, name, &wp_viewporter_interface, 1);
    } else if (strcmp(interface, zwp_linux_dmabuf_v1_interface.name) == 0) {
        uint32_t v = version < 4 ? version : 4;
        wl->dmabuf_version = v;
        wl->dmabuf = wl_registry_bind(reg, name, &zwp_linux_dmabuf_v1_interface, v);
        if (v >= 4) {
            wl->dmabuf_feedback = zwp_linux_dmabuf_v1_get_default_feedback(wl->dmabuf);
            zwp_linux_dmabuf_feedback_v1_add_listener(wl->dmabuf_feedback, &fb_listener, wl);
        } else {
            zwp_linux_dmabuf_v1_add_listener(wl->dmabuf, &dmabuf_listener, wl);
        }
    } else if (strcmp(interface, wl_output_interface.name) == 0) {
        if (wl->num_outputs < VW_MAX_OUTPUTS) {
            uint32_t v = version < 4 ? version : 4;
            struct vw_output *out = &wl->outputs[wl->num_outputs++];
            memset(out, 0, sizeof(*out));
            out->registry_name = name;
            out->scale = 1;
            out->proxy = wl_registry_bind(reg, name, &wl_output_interface, v);
            wl_output_add_listener(out->proxy, &output_listener, out);
        }
    }
}

static void registry_global_remove(void *data, struct wl_registry *reg, uint32_t name) {}

static const struct wl_registry_listener registry_listener = {
    .global = registry_global,
    .global_remove = registry_global_remove,
};

static void layer_configure(void *data, struct zwlr_layer_surface_v1 *ls,
                            uint32_t serial, uint32_t width, uint32_t height) {
    vw_wl_t *wl = data;
    zwlr_layer_surface_v1_ack_configure(ls, serial);
    wl->logical_w = width;
    wl->logical_h = height;
    wl->configured = 1;
}

static void layer_closed(void *data, struct zwlr_layer_surface_v1 *ls) {
    vw_wl_t *wl = data;
    wl->closed = 1;
}

static const struct zwlr_layer_surface_v1_listener layer_listener = {
    .configure = layer_configure,
    .closed = layer_closed,
};

static void frame_done(void *data, struct wl_callback *cb, uint32_t time) {
    vw_wl_t *wl = data;
    wl_callback_destroy(cb);
    if (wl->frame_cb == cb)
        wl->frame_cb = NULL;
    wl->frame_pending = 0;
}

static const struct wl_callback_listener frame_listener = {
    .done = frame_done,
};

static void buffer_release(void *data, struct wl_buffer *buf) {
    struct vw_slot *slot = data;
    slot->busy = 0;
    if (slot->pinned_frame) {
        av_frame_free(&slot->pinned_frame);
    }
}

static const struct wl_buffer_listener buffer_listener = {
    .release = buffer_release,
};

/* ------------------------------------------------------------------------- */
/* Wayland public API                                                        */
/* ------------------------------------------------------------------------- */

void vw_wl_destroy(vw_wl_t *wl, vw_video_t *v);

vw_wl_t *vw_wl_init(const char *output_name, int layer, int verbose) {
    vw_wl_t *wl = calloc(1, sizeof(*wl));
    if (!wl)
        return NULL;
    wl->verbose = verbose;
    wl->chosen_output = -1;
    for (int i = 0; i < VW_SLOTS; i++) {
        wl->slots[i].surf = VA_INVALID_SURFACE;
    }

    wl->display = wl_display_connect(NULL);
    if (!wl->display) {
        fprintf(stderr, "va-wall: failed to connect to Wayland display\n");
        free(wl);
        return NULL;
    }

    wl->registry = wl_display_get_registry(wl->display);
    wl_registry_add_listener(wl->registry, &registry_listener, wl);
    wl_display_roundtrip(wl->display);
    wl_display_roundtrip(wl->display);

    if (!wl->compositor || !wl->layer_shell || !wl->dmabuf) {
        fprintf(stderr, "va-wall: compositor missing required protocols (compositor=%d layer_shell=%d dmabuf=%d)\n",
                !!wl->compositor, !!wl->layer_shell, !!wl->dmabuf);
        vw_wl_destroy(wl, NULL);
        return NULL;
    }

    if (wl->dmabuf_version < 2) {
        fprintf(stderr, "va-wall: zwp_linux_dmabuf_v1 v2+ required\n");
        vw_wl_destroy(wl, NULL);
        return NULL;
    }

    struct wl_output *target_output = NULL;
    if (output_name && output_name[0] && strcmp(output_name, "all") != 0) {
        for (int i = 0; i < wl->num_outputs; i++) {
            if (strcmp(wl->outputs[i].name, output_name) == 0) {
                wl->chosen_output = i;
                target_output = wl->outputs[i].proxy;
                break;
            }
        }
        if (!target_output) {
            fprintf(stderr, "va-wall: output '%s' not found. Available:", output_name);
            for (int i = 0; i < wl->num_outputs; i++)
                fprintf(stderr, " %s", wl->outputs[i].name[0] ? wl->outputs[i].name : "(unnamed)");
            fprintf(stderr, "\n");
            vw_wl_destroy(wl, NULL);
            return NULL;
        }
    } else if (wl->num_outputs > 0) {
        wl->chosen_output = 0;
        target_output = wl->outputs[0].proxy;
    }

    wl->surface = wl_compositor_create_surface(wl->compositor);

    /* Click-through: empty input region */
    struct wl_region *empty = wl_compositor_create_region(wl->compositor);
    wl_surface_set_input_region(wl->surface, empty);
    wl_region_destroy(empty);

    if (wl->viewporter) {
        wl->viewport = wp_viewporter_get_viewport(wl->viewporter, wl->surface);
    }

    uint32_t wl_layer = layer == 1 ? ZWLR_LAYER_SHELL_V1_LAYER_BOTTOM
                                   : ZWLR_LAYER_SHELL_V1_LAYER_BACKGROUND;
    wl->layer_surface = zwlr_layer_shell_v1_get_layer_surface(
        wl->layer_shell, wl->surface, target_output, wl_layer, "va-wall");
    zwlr_layer_surface_v1_add_listener(wl->layer_surface, &layer_listener, wl);
    zwlr_layer_surface_v1_set_anchor(wl->layer_surface,
        ZWLR_LAYER_SURFACE_V1_ANCHOR_TOP | ZWLR_LAYER_SURFACE_V1_ANCHOR_BOTTOM |
        ZWLR_LAYER_SURFACE_V1_ANCHOR_LEFT | ZWLR_LAYER_SURFACE_V1_ANCHOR_RIGHT);
    zwlr_layer_surface_v1_set_exclusive_zone(wl->layer_surface, -1);
    zwlr_layer_surface_v1_set_keyboard_interactivity(
        wl->layer_surface, ZWLR_LAYER_SURFACE_V1_KEYBOARD_INTERACTIVITY_NONE);
    zwlr_layer_surface_v1_set_size(wl->layer_surface, 0, 0);

    wl_surface_commit(wl->surface);
    while (!wl->configured && !wl->closed) {
        if (wl_display_dispatch(wl->display) < 0)
            break;
    }

    if (!wl->configured || wl->closed) {
        fprintf(stderr, "va-wall: layer surface was not configured\n");
        vw_wl_destroy(wl, NULL);
        return NULL;
    }

    if (wl->chosen_output >= 0 && wl->outputs[wl->chosen_output].mode_w > 0) {
        wl->buf_w = (uint32_t)wl->outputs[wl->chosen_output].mode_w;
        wl->buf_h = (uint32_t)wl->outputs[wl->chosen_output].mode_h;
    } else {
        wl->buf_w = wl->logical_w;
        wl->buf_h = wl->logical_h;
    }

    if (wl->verbose) {
        const char *oname = wl->chosen_output >= 0 ? wl->outputs[wl->chosen_output].name : "default";
        fprintf(stderr, "va-wall: wayland output=%s logical=%ux%u buffer=%ux%u dmabuf_v=%u mods=%d (xrgb=%d nv12=%d)\n",
                oname, wl->logical_w, wl->logical_h, wl->buf_w, wl->buf_h,
                wl->dmabuf_version, wl->num_mods,
                vw_wl_supports_fourcc(wl, DRM_FORMAT_XRGB8888),
                vw_wl_supports_fourcc(wl, DRM_FORMAT_NV12));
    }

    return wl;
}

void vw_wl_get_buffer_size(const vw_wl_t *wl, uint32_t *w, uint32_t *h) {
    *w = wl->buf_w;
    *h = wl->buf_h;
}

int vw_wl_is_closed(const vw_wl_t *wl) {
    return wl->closed;
}

int vw_wl_frame_pending(const vw_wl_t *wl) {
    return wl->frame_pending;
}

int vw_wl_poll(vw_wl_t *wl, int timeout_ms) {
    while (wl_display_prepare_read(wl->display) != 0) {
        if (wl_display_dispatch_pending(wl->display) < 0)
            return -1;
    }
    if (wl_display_flush(wl->display) < 0 && errno != EAGAIN) {
        wl_display_cancel_read(wl->display);
        return -1;
    }

    struct pollfd pfd = {
        .fd = wl_display_get_fd(wl->display),
        .events = POLLIN,
    };
    int ret = poll(&pfd, 1, timeout_ms);
    if (ret > 0 && (pfd.revents & POLLIN)) {
        if (wl_display_read_events(wl->display) < 0)
            return -1;
    } else {
        wl_display_cancel_read(wl->display);
    }

    if (wl_display_dispatch_pending(wl->display) < 0)
        return -1;
    return ret;
}

int vw_wl_find_free_slot(const vw_wl_t *wl) {
    for (int i = 0; i < VW_SLOTS; i++) {
        if (!wl->slots[i].busy)
            return i;
    }
    return -1;
}

static struct wl_buffer *export_surface_to_wl_buffer(vw_wl_t *wl, vw_video_t *v,
                                                     VASurfaceID surf, struct vw_slot *slot) {
    VADRMPRIMESurfaceDescriptor desc;
    memset(&desc, 0, sizeof(desc));

    VAStatus st = vaExportSurfaceHandle(
        v->va_dpy, surf,
        VA_SURFACE_ATTRIB_MEM_TYPE_DRM_PRIME_2,
        VA_EXPORT_SURFACE_READ_ONLY | VA_EXPORT_SURFACE_SEPARATE_LAYERS,
        &desc);
    if (st != VA_STATUS_SUCCESS) {
        fprintf(stderr, "va-wall: vaExportSurfaceHandle failed: %s\n", vaErrorStr(st));
        return NULL;
    }

    struct zwp_linux_buffer_params_v1 *params = zwp_linux_dmabuf_v1_create_params(wl->dmabuf);
    int plane_idx = 0;
    uint64_t first_mod = 0;

    for (uint32_t li = 0; li < desc.num_layers; li++) {
        for (uint32_t pi = 0; pi < desc.layers[li].num_planes; pi++) {
            uint32_t oi = desc.layers[li].object_index[pi];
            uint64_t mod = desc.objects[oi].drm_format_modifier;
            if (plane_idx == 0)
                first_mod = mod;
            zwp_linux_buffer_params_v1_add(
                params,
                desc.objects[oi].fd,
                plane_idx++,
                desc.layers[li].offset[pi],
                desc.layers[li].pitch[pi],
                (uint32_t)(mod >> 32),
                (uint32_t)(mod & 0xffffffff));
        }
    }

    uint32_t fourcc = desc.fourcc;
    if (desc.num_layers == 1 && desc.layers[0].drm_format != 0) {
        fourcc = desc.layers[0].drm_format;
    } else if (fourcc == VA_FOURCC_BGRX || fourcc == 0x42475258 /* XRGB */) {
        fourcc = DRM_FORMAT_XRGB8888;
    } else if (fourcc == VA_FOURCC_BGRA || fourcc == 0x42475241 /* ARGB */) {
        fourcc = DRM_FORMAT_ARGB8888;
    }

    if (wl->verbose) {
        static int logged_once = 0;
        if (!logged_once) {
            logged_once = 1;
            fprintf(stderr, "va-wall: dmabuf export desc_fourcc=0x%08x wl_fourcc=0x%08x mod=0x%016llx "
                            "size=%ux%u planes=%d supported=%d\n",
                    desc.fourcc, fourcc, (unsigned long long)first_mod,
                    desc.width, desc.height, plane_idx,
                    mod_is_supported(wl, fourcc, first_mod));
        }
    }

    struct wl_buffer *buf = zwp_linux_buffer_params_v1_create_immed(
        params, desc.width, desc.height, fourcc, 0);
    zwp_linux_buffer_params_v1_destroy(params);

    for (uint32_t oi = 0; oi < desc.num_objects; oi++) {
        close(desc.objects[oi].fd);
    }

    if (!buf) {
        fprintf(stderr, "va-wall: create_immed failed\n");
        return NULL;
    }

    wl_buffer_add_listener(buf, &buffer_listener, slot);
    return buf;
}

int vw_wl_commit_slot(vw_wl_t *wl, int slot_idx) {
    struct vw_slot *slot = &wl->slots[slot_idx];
    if (!slot->buffer)
        return -1;

    slot->busy = 1;
    wl_surface_attach(wl->surface, slot->buffer, 0, 0);

    if (wl->viewport) {
        wp_viewport_set_destination(wl->viewport, (int32_t)wl->logical_w, (int32_t)wl->logical_h);
    }

    struct wl_region *opaque = wl_compositor_create_region(wl->compositor);
    wl_region_add(opaque, 0, 0, (int32_t)wl->logical_w, (int32_t)wl->logical_h);
    wl_surface_set_opaque_region(wl->surface, opaque);
    wl_region_destroy(opaque);

    wl_surface_damage_buffer(wl->surface, 0, 0, INT32_MAX, INT32_MAX);

    if (wl->frame_cb) {
        wl_callback_destroy(wl->frame_cb);
        wl->frame_cb = NULL;
    }
    wl->frame_cb = wl_surface_frame(wl->surface);
    wl_callback_add_listener(wl->frame_cb, &frame_listener, wl);
    wl->frame_pending = 1;

    wl_surface_commit(wl->surface);
    if (wl_display_flush(wl->display) < 0 && errno != EAGAIN)
        return -1;
    return 0;
}

void vw_wl_destroy_slots(vw_wl_t *wl, vw_video_t *v) {
    for (int i = 0; i < VW_SLOTS; i++) {
        if (wl->slots[i].buffer) {
            wl_buffer_destroy(wl->slots[i].buffer);
            wl->slots[i].buffer = NULL;
        }
        if (wl->slots[i].pinned_frame) {
            av_frame_free(&wl->slots[i].pinned_frame);
        }
        if (v && v->vpp_created_surfaces && wl->slots[i].surf != VA_INVALID_SURFACE) {
            vaDestroySurfaces(v->va_dpy, &wl->slots[i].surf, 1);
            wl->slots[i].surf = VA_INVALID_SURFACE;
        }
        wl->slots[i].busy = 0;
    }
    if (v)
        v->vpp_created_surfaces = 0;
}

void vw_wl_destroy(vw_wl_t *wl, vw_video_t *v) {
    if (!wl)
        return;
    vw_wl_destroy_slots(wl, v);
    if (wl->frame_cb)
        wl_callback_destroy(wl->frame_cb);
    if (wl->layer_surface)
        zwlr_layer_surface_v1_destroy(wl->layer_surface);
    if (wl->viewport)
        wp_viewport_destroy(wl->viewport);
    if (wl->surface)
        wl_surface_destroy(wl->surface);
    if (wl->dmabuf_feedback)
        zwp_linux_dmabuf_feedback_v1_destroy(wl->dmabuf_feedback);
    if (wl->fmt_table)
        munmap(wl->fmt_table, wl->fmt_table_len);
    if (wl->dmabuf)
        zwp_linux_dmabuf_v1_destroy(wl->dmabuf);
    if (wl->layer_shell)
        zwlr_layer_shell_v1_destroy(wl->layer_shell);
    if (wl->compositor)
        wl_compositor_destroy(wl->compositor);
    for (int i = 0; i < wl->num_outputs; i++) {
        if (wl->outputs[i].proxy)
            wl_output_destroy(wl->outputs[i].proxy);
    }
    if (wl->registry)
        wl_registry_destroy(wl->registry);
    if (wl->display)
        wl_display_disconnect(wl->display);
    free(wl);
}

/* ------------------------------------------------------------------------- */
/* FFmpeg + VA-API decode + VeBox VPP                                        */
/* ------------------------------------------------------------------------- */

static enum AVPixelFormat pick_vaapi_format(AVCodecContext *ctx,
                                            const enum AVPixelFormat *pix_fmts) {
    for (const enum AVPixelFormat *p = pix_fmts; *p != AV_PIX_FMT_NONE; p++) {
        if (*p == AV_PIX_FMT_VAAPI)
            return *p;
    }
    fprintf(stderr, "va-wall: decoder did not offer AV_PIX_FMT_VAAPI (refusing CPU fallback)\n");
    return AV_PIX_FMT_NONE;
}

vw_video_t *vw_video_init(const char *dev_path, int out_fmt, int verbose) {
    vw_video_t *v = calloc(1, sizeof(*v));
    if (!v)
        return NULL;
    v->video_stream = -1;
    v->vpp_cfg = VA_INVALID_ID;
    v->vpp_ctx = VA_INVALID_ID;
    v->vpp_trans_ctx = VA_INVALID_ID;
    v->prev_surf = VA_INVALID_SURFACE;
    v->next_surf = VA_INVALID_SURFACE;
    v->has_prev = 0;
    v->has_next = 0;
    v->out_fmt = out_fmt;
    v->verbose = verbose;

    if (dev_path && dev_path[0]) {
        snprintf(v->dev_path, sizeof(v->dev_path), "%s", dev_path);
    } else if (vw_find_intel_render_node(v->dev_path, sizeof(v->dev_path)) != 0) {
        fprintf(stderr, "va-wall: could not locate Intel render node (vendor 0x8086)\n");
        free(v);
        return NULL;
    }

    /* Pin Intel media driver before libva initializes */
    setenv("LIBVA_DRIVER_NAME", "iHD", 0);

    int ret = av_hwdevice_ctx_create(&v->hw_device_ctx, AV_HWDEVICE_TYPE_VAAPI,
                                     v->dev_path, NULL, 0);
    if (ret < 0) {
        fprintf(stderr, "va-wall: av_hwdevice_ctx_create(%s) failed: %d\n", v->dev_path, ret);
        free(v);
        return NULL;
    }

    AVHWDeviceContext *hwdev = (AVHWDeviceContext *)v->hw_device_ctx->data;
    AVVAAPIDeviceContext *vactx = (AVVAAPIDeviceContext *)hwdev->hwctx;
    v->va_dpy = vactx->display;

    if (verbose) {
        fprintf(stderr, "va-wall: VA-API device=%s driver=%s\n",
                v->dev_path, vaQueryVendorString(v->va_dpy));
    }

    v->pkt = av_packet_alloc();
    v->frame = av_frame_alloc();
    return v;
}

int vw_video_open_file(vw_video_t *v, const char *path) {
    if (v->codec_ctx) {
        avcodec_free_context(&v->codec_ctx);
    }
    if (v->fmt_ctx) {
        avformat_close_input(&v->fmt_ctx);
    }
    v->video_stream = -1;

    int ret = avformat_open_input(&v->fmt_ctx, path, NULL, NULL);
    if (ret < 0) {
        fprintf(stderr, "va-wall: cannot open '%s' (err=%d)\n", path, ret);
        return -1;
    }
    if (avformat_find_stream_info(v->fmt_ctx, NULL) < 0) {
        fprintf(stderr, "va-wall: find_stream_info failed for '%s'\n", path);
        avformat_close_input(&v->fmt_ctx);
        return -1;
    }

    const AVCodec *decoder = NULL;
    int sidx = av_find_best_stream(v->fmt_ctx, AVMEDIA_TYPE_VIDEO, -1, -1, &decoder, 0);
    if (sidx < 0 || !decoder) {
        fprintf(stderr, "va-wall: no playable video stream in '%s'\n", path);
        avformat_close_input(&v->fmt_ctx);
        return -1;
    }

    /* Discard audio/subtitle/attachment streams to save CPU & RAM */
    for (unsigned i = 0; i < v->fmt_ctx->nb_streams; i++) {
        if ((int)i != sidx)
            v->fmt_ctx->streams[i]->discard = AVDISCARD_ALL;
    }

    v->video_stream = sidx;
    AVStream *st = v->fmt_ctx->streams[sidx];
    AVRational fr = av_guess_frame_rate(v->fmt_ctx, st, NULL);
    v->fps = (fr.num > 0 && fr.den > 0) ? av_q2d(fr) : 30.0;
    if (v->fps < 1.0 || v->fps > 240.0)
        v->fps = 30.0;
    v->duration_s = (v->fmt_ctx->duration != AV_NOPTS_VALUE)
                        ? (double)v->fmt_ctx->duration / AV_TIME_BASE
                        : 0.0;
    v->src_w = st->codecpar->width;
    v->src_h = st->codecpar->height;

    v->codec_ctx = avcodec_alloc_context3(decoder);
    if (!v->codec_ctx)
        return -1;
    if (avcodec_parameters_to_context(v->codec_ctx, st->codecpar) < 0)
        return -1;

    v->codec_ctx->hw_device_ctx = av_buffer_ref(v->hw_device_ctx);
    v->codec_ctx->get_format = pick_vaapi_format;
    v->codec_ctx->extra_hw_frames = 4;
    v->codec_ctx->thread_count = 1;

    if (avcodec_open2(v->codec_ctx, decoder, NULL) < 0) {
        fprintf(stderr, "va-wall: avcodec_open2(%s) failed\n", decoder->name);
        avcodec_free_context(&v->codec_ctx);
        avformat_close_input(&v->fmt_ctx);
        return -1;
    }

    if (v->verbose) {
        fprintf(stderr, "va-wall: opened '%s' codec=%s %dx%d @ %.2f fps (%.1fs)\n",
                path, decoder->name, v->src_w, v->src_h, v->fps, v->duration_s);
    }
    return 0;
}

double vw_video_get_fps(const vw_video_t *v) {
    return v->fps;
}

void vw_video_get_info(const vw_video_t *v, int *w, int *h, double *fps, double *duration_s) {
    if (w) *w = v->src_w;
    if (h) *h = v->src_h;
    if (fps) *fps = v->fps;
    if (duration_s) *duration_s = v->duration_s;
}

int vw_video_seek_start(vw_video_t *v) {
    if (!v->fmt_ctx || !v->codec_ctx || v->video_stream < 0)
        return -1;
    av_seek_frame(v->fmt_ctx, v->video_stream, 0, AVSEEK_FLAG_BACKWARD);
    avcodec_flush_buffers(v->codec_ctx);
    return 0;
}

/* Fast header-only metadata probe (never opens a decoder or touches the GPU). */
int vw_probe_video_meta(const char *path, int *out_w, int *out_h, double *out_fps,
                        double *out_dur, char *codec_buf, int codec_len,
                        int64_t *out_bitrate_kbps, int64_t *out_bytes) {
    if (out_w) *out_w = 0;
    if (out_h) *out_h = 0;
    if (out_fps) *out_fps = 0.0;
    if (out_dur) *out_dur = 0.0;
    if (codec_buf && codec_len > 0) codec_buf[0] = '\0';
    if (out_bitrate_kbps) *out_bitrate_kbps = 0;
    if (out_bytes) *out_bytes = 0;

    AVFormatContext *fmt = NULL;
    if (avformat_open_input(&fmt, path, NULL, NULL) < 0)
        return -1;
    if (avformat_find_stream_info(fmt, NULL) < 0) {
        avformat_close_input(&fmt);
        return -1;
    }

    int sidx = av_find_best_stream(fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    if (sidx < 0) {
        avformat_close_input(&fmt);
        return -1;
    }
    AVStream *st = fmt->streams[sidx];
    if (out_w) *out_w = st->codecpar->width;
    if (out_h) *out_h = st->codecpar->height;

    AVRational fr = av_guess_frame_rate(fmt, st, NULL);
    double fps = (fr.num > 0 && fr.den > 0) ? av_q2d(fr) : 0.0;
    if (out_fps) *out_fps = fps;

    if (fmt->duration != AV_NOPTS_VALUE && out_dur)
        *out_dur = (double)fmt->duration / AV_TIME_BASE;

    if (codec_buf && codec_len > 0) {
        const AVCodecDescriptor *desc = avcodec_descriptor_get(st->codecpar->codec_id);
        snprintf(codec_buf, (size_t)codec_len, "%s", desc ? desc->name : "unknown");
    }

    int64_t br = st->codecpar->bit_rate > 0 ? st->codecpar->bit_rate : fmt->bit_rate;
    if (out_bitrate_kbps) *out_bitrate_kbps = br / 1000;

    if (out_bytes && fmt->pb)
        *out_bytes = avio_size(fmt->pb);

    avformat_close_input(&fmt);
    return 0;
}

int vw_video_setup_vebox_slots(vw_video_t *v, vw_wl_t *wl, uint32_t out_w, uint32_t out_h) {
    vw_wl_destroy_slots(wl, v);

    if (v->vpp_trans_ctx != VA_INVALID_ID) {
        vaDestroyContext(v->va_dpy, v->vpp_trans_ctx);
        v->vpp_trans_ctx = VA_INVALID_ID;
    }
    if (v->vpp_ctx != VA_INVALID_ID) {
        vaDestroyContext(v->va_dpy, v->vpp_ctx);
        v->vpp_ctx = VA_INVALID_ID;
    }
    if (v->vpp_cfg != VA_INVALID_ID) {
        vaDestroyConfig(v->va_dpy, v->vpp_cfg);
        v->vpp_cfg = VA_INVALID_ID;
    }

    unsigned int rt_fmt = (v->out_fmt == VW_FMT_NV12) ? VA_RT_FORMAT_YUV420 : VA_RT_FORMAT_RGB32;
    uint32_t va_fourcc = (v->out_fmt == VW_FMT_NV12) ? VA_FOURCC_NV12 : VA_FOURCC_BGRX;

    VASurfaceAttrib attribs[2];
    attribs[0].type = VASurfaceAttribPixelFormat;
    attribs[0].flags = VA_SURFACE_ATTRIB_SETTABLE;
    attribs[0].value.type = VAGenericValueTypeInteger;
    attribs[0].value.value.i = (int)va_fourcc;

    attribs[1].type = VASurfaceAttribUsageHint;
    attribs[1].flags = VA_SURFACE_ATTRIB_SETTABLE;
    attribs[1].value.type = VAGenericValueTypeInteger;
    attribs[1].value.value.i = VA_SURFACE_ATTRIB_USAGE_HINT_VPP_WRITE |
                               VA_SURFACE_ATTRIB_USAGE_HINT_EXPORT;

    VASurfaceID surfs[VW_SLOTS];
    VAStatus st = vaCreateSurfaces(v->va_dpy, rt_fmt, out_w, out_h, surfs, VW_SLOTS, attribs, 2);
    if (st != VA_STATUS_SUCCESS) {
        fprintf(stderr, "va-wall: vaCreateSurfaces(%ux%u) failed: %s\n",
                out_w, out_h, vaErrorStr(st));
        return -1;
    }
    v->vpp_created_surfaces = 1;

    VAConfigAttrib cfg_attrib;
    cfg_attrib.type = VAConfigAttribRTFormat;
    cfg_attrib.value = rt_fmt;
    st = vaCreateConfig(v->va_dpy, VAProfileNone, VAEntrypointVideoProc, &cfg_attrib, 1, &v->vpp_cfg);
    if (st != VA_STATUS_SUCCESS) {
        fprintf(stderr, "va-wall: vaCreateConfig(VideoProc) failed: %s\n", vaErrorStr(st));
        for (int i = 0; i < VW_SLOTS; i++)
            vaDestroySurfaces(v->va_dpy, &surfs[i], 1);
        v->vpp_created_surfaces = 0;
        return -1;
    }

    st = vaCreateContext(v->va_dpy, v->vpp_cfg, (int)out_w, (int)out_h,
                         VA_PROGRESSIVE, surfs, VW_SLOTS, &v->vpp_ctx);
    if (st != VA_STATUS_SUCCESS) {
        fprintf(stderr, "va-wall: vaCreateContext(VideoProc) failed: %s\n", vaErrorStr(st));
        return -1;
    }
    /* Dedicated VPP context for transitions so Intel iHD never latches the
       steady-state vpp_ctx off VeBox/SFC (vecs0) onto the 3D engine (rcs0). */
    if (vaCreateContext(v->va_dpy, v->vpp_cfg, (int)out_w, (int)out_h,
                        VA_PROGRESSIVE, surfs, VW_SLOTS, &v->vpp_trans_ctx) != VA_STATUS_SUCCESS) {
        v->vpp_trans_ctx = VA_INVALID_ID;
    }

    /* Probe VeBox color balance filter capabilities (0% extra 3D cost!) */
    v->cb_supported = 0;
    unsigned int num_cb = VAProcColorBalanceCount;
    if (vaQueryVideoProcFilterCaps(v->va_dpy, v->vpp_ctx, VAProcFilterColorBalance,
                                   v->cb_caps, &num_cb) == VA_STATUS_SUCCESS && num_cb > 0) {
        v->cb_supported = 1;
    }

    /* Extra surfaces holding outgoing & incoming frames for silky 60fps transitions */
    if (v->prev_surf != VA_INVALID_SURFACE) {
        vaDestroySurfaces(v->va_dpy, &v->prev_surf, 1);
        v->prev_surf = VA_INVALID_SURFACE;
    }
    if (v->next_surf != VA_INVALID_SURFACE) {
        vaDestroySurfaces(v->va_dpy, &v->next_surf, 1);
        v->next_surf = VA_INVALID_SURFACE;
    }
    v->has_prev = 0;
    v->has_next = 0;
    VASurfaceAttrib p_att = {
        .type = VASurfaceAttribPixelFormat,
        .flags = VA_SURFACE_ATTRIB_SETTABLE,
        .value = {.type = VAGenericValueTypeInteger, .value = {.i = (int)va_fourcc}},
    };
    if (vaCreateSurfaces(v->va_dpy, rt_fmt, out_w, out_h, &v->prev_surf, 1, &p_att, 1) != VA_STATUS_SUCCESS) {
        v->prev_surf = VA_INVALID_SURFACE;
    }
    if (vaCreateSurfaces(v->va_dpy, rt_fmt, out_w, out_h, &v->next_surf, 1, &p_att, 1) != VA_STATUS_SUCCESS) {
        v->next_surf = VA_INVALID_SURFACE;
    }

    for (int i = 0; i < VW_SLOTS; i++) {
        wl->slots[i].surf = surfs[i];
        wl->slots[i].busy = 0;
        wl->slots[i].pinned_frame = NULL;
        wl->slots[i].buffer = export_surface_to_wl_buffer(wl, v, surfs[i], &wl->slots[i]);
        if (!wl->slots[i].buffer)
            return -1;
    }

    v->vpp_out_w = out_w;
    v->vpp_out_h = out_h;
    v->vpp_ready = 1;
    return 0;
}

/* Returns: 1 = got frame, 0 = loop/eof retried, -1 = fatal error */
int vw_video_decode_next(vw_video_t *v) {
    av_frame_unref(v->frame);

    for (int guard = 0; guard < 1024; guard++) {
        int r = avcodec_receive_frame(v->codec_ctx, v->frame);
        if (r == 0) {
            if (v->frame->format != AV_PIX_FMT_VAAPI) {
                fprintf(stderr, "va-wall: non-VAAPI frame received (fmt=%d)\n", v->frame->format);
                return -1;
            }
            return 1;
        }
        if (r == AVERROR_EOF) {
            /* Seamless loop */
            av_seek_frame(v->fmt_ctx, v->video_stream, 0, AVSEEK_FLAG_BACKWARD);
            avcodec_flush_buffers(v->codec_ctx);
            continue;
        }
        if (r != AVERROR(EAGAIN)) {
            return -1;
        }

        int pr = av_read_frame(v->fmt_ctx, v->pkt);
        if (pr == AVERROR_EOF) {
            avcodec_send_packet(v->codec_ctx, NULL);
            continue;
        }
        if (pr < 0)
            return -1;

        if (v->pkt->stream_index == v->video_stream) {
            avcodec_send_packet(v->codec_ctx, v->pkt);
        }
        av_packet_unref(v->pkt);
    }
    return 0;
}

static VAProcColorStandardType map_colorspace(enum AVColorSpace spc, int height) {
    switch (spc) {
        case AVCOL_SPC_BT709:
            return VAProcColorStandardBT709;
        case AVCOL_SPC_BT470BG:
        case AVCOL_SPC_SMPTE170M:
            return VAProcColorStandardBT601;
        case AVCOL_SPC_BT2020_NCL:
        case AVCOL_SPC_BT2020_CL:
            return VAProcColorStandardBT2020;
        default:
            return height >= 720 ? VAProcColorStandardBT709 : VAProcColorStandardBT601;
    }
}

static void compute_fit_rects(int sw, int sh, int dw, int dh, int fit_mode,
                              VARectangle *srect, VARectangle *drect) {
    srect->x = 0;
    srect->y = 0;
    srect->width = (uint16_t)sw;
    srect->height = (uint16_t)sh;
    drect->x = 0;
    drect->y = 0;
    drect->width = (uint16_t)dw;
    drect->height = (uint16_t)dh;

    if (fit_mode == VW_FIT_STRETCH || sw <= 0 || sh <= 0 || dw <= 0 || dh <= 0)
        return;

    double s_asp = (double)sw / (double)sh;
    double d_asp = (double)dw / (double)dh;

    if (fit_mode == VW_FIT_COVER) {
        if (s_asp > d_asp) {
            int nw = (int)((double)sh * d_asp + 0.5);
            if (nw < 2) nw = 2;
            srect->x = (int16_t)((sw - nw) / 2);
            srect->width = (uint16_t)nw;
        } else if (s_asp < d_asp) {
            int nh = (int)((double)sw / d_asp + 0.5);
            if (nh < 2) nh = 2;
            srect->y = (int16_t)((sh - nh) / 2);
            srect->height = (uint16_t)nh;
        }
    } else if (fit_mode == VW_FIT_CONTAIN) {
        if (s_asp > d_asp) {
            int nh = (int)((double)dw / s_asp + 0.5);
            if (nh < 2) nh = 2;
            drect->y = (int16_t)((dh - nh) / 2);
            drect->height = (uint16_t)nh;
        } else if (s_asp < d_asp) {
            int nw = (int)((double)dh * s_asp + 0.5);
            if (nw < 2) nw = 2;
            drect->x = (int16_t)((dw - nw) / 2);
            drect->width = (uint16_t)nw;
        }
    }
}

static float map_cb_range(const vw_video_t *v, VAProcColorBalanceType type, float norm) {
    /* norm: brightness [-1..1] default 0, contrast [0..2] default 1,
             saturation [0..2] default 1, hue [-1..1] default 0 */
    for (int i = 0; i < VAProcColorBalanceCount; i++) {
        if (v->cb_caps[i].type == type) {
            float lo = v->cb_caps[i].range.min_value;
            float hi = v->cb_caps[i].range.max_value;
            float mid = v->cb_caps[i].range.default_value;
            if (type == VAProcColorBalanceBrightness || type == VAProcColorBalanceHue) {
                if (norm >= 0.0f) return mid + norm * (hi - mid);
                return mid + norm * (mid - lo);
            } else {
                float d = norm - 1.0f;
                if (d >= 0.0f) return mid + d * (hi - mid);
                return mid + d * (mid - lo);
            }
        }
    }
    return norm;
}

static int vpp_process_surface_to(vw_video_t *v, VASurfaceID dst_surf,
                                  int fit_mode, int scale_mode,
                                  float brightness, float contrast,
                                  float saturation, float hue) {
    VASurfaceID src_surf = (VASurfaceID)(uintptr_t)v->frame->data[3];

    VARectangle srect, drect;
    compute_fit_rects(v->frame->width, v->frame->height,
                      (int)v->vpp_out_w, (int)v->vpp_out_h,
                      fit_mode, &srect, &drect);

    VAProcPipelineParameterBuffer param;
    memset(&param, 0, sizeof(param));
    param.surface = src_surf;
    param.surface_region = &srect;
    param.output_region = &drect;
    param.output_background_color = 0xFF000000;

    VAProcColorStandardType in_std = map_colorspace(v->frame->colorspace, v->frame->height);
    param.surface_color_standard = in_std;
    param.input_color_properties.color_range =
        (v->frame->color_range == AVCOL_RANGE_JPEG) ? VA_SOURCE_RANGE_FULL : VA_SOURCE_RANGE_REDUCED;

    if (v->out_fmt == VW_FMT_NV12) {
        param.output_color_standard = in_std;
        param.output_color_properties.color_range = VA_SOURCE_RANGE_REDUCED;
    } else {
        param.output_color_standard = VAProcColorStandardSRGB;
        param.output_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    }

    if (scale_mode == VW_SCALE_HQ)
        param.filter_flags = VA_FILTER_SCALING_HQ;
    else if (scale_mode == VW_SCALE_DEFAULT)
        param.filter_flags = VA_FILTER_SCALING_DEFAULT;
    else
        param.filter_flags = VA_FILTER_SCALING_FAST;

    int want_cb = v->cb_supported && (
        brightness < -0.001f || brightness > 0.001f ||
        contrast < 0.999f || contrast > 1.001f ||
        saturation < 0.999f || saturation > 1.001f ||
        hue < -0.001f || hue > 0.001f);

    VABufferID cb_buf = VA_INVALID_ID;
    if (want_cb) {
        VAProcFilterParameterBufferColorBalance cb[4];
        memset(cb, 0, sizeof(cb));
        cb[0].type = VAProcFilterColorBalance;
        cb[0].attrib = VAProcColorBalanceBrightness;
        cb[0].value = map_cb_range(v, VAProcColorBalanceBrightness, brightness);
        cb[1].type = VAProcFilterColorBalance;
        cb[1].attrib = VAProcColorBalanceContrast;
        cb[1].value = map_cb_range(v, VAProcColorBalanceContrast, contrast);
        cb[2].type = VAProcFilterColorBalance;
        cb[2].attrib = VAProcColorBalanceSaturation;
        cb[2].value = map_cb_range(v, VAProcColorBalanceSaturation, saturation);
        cb[3].type = VAProcFilterColorBalance;
        cb[3].attrib = VAProcColorBalanceHue;
        cb[3].value = map_cb_range(v, VAProcColorBalanceHue, hue);
        if (vaCreateBuffer(v->va_dpy, v->vpp_ctx, VAProcFilterParameterBufferType,
                           sizeof(cb[0]), 4, cb, &cb_buf) == VA_STATUS_SUCCESS) {
            param.filters = &cb_buf;
            param.num_filters = 1;
        }
    }

    VABufferID param_buf = VA_INVALID_ID;
    VAStatus st = vaCreateBuffer(v->va_dpy, v->vpp_ctx,
                                 VAProcPipelineParameterBufferType,
                                 sizeof(param), 1, &param, &param_buf);
    if (st != VA_STATUS_SUCCESS) {
        if (cb_buf != VA_INVALID_ID) vaDestroyBuffer(v->va_dpy, cb_buf);
        return -1;
    }

    st = vaBeginPicture(v->va_dpy, v->vpp_ctx, dst_surf);
    if (st == VA_STATUS_SUCCESS)
        st = vaRenderPicture(v->va_dpy, v->vpp_ctx, &param_buf, 1);
    if (st == VA_STATUS_SUCCESS)
        st = vaEndPicture(v->va_dpy, v->vpp_ctx);

    vaDestroyBuffer(v->va_dpy, param_buf);
    if (cb_buf != VA_INVALID_ID) vaDestroyBuffer(v->va_dpy, cb_buf);

    if (st != VA_STATUS_SUCCESS)
        return -1;
    vaSyncSurface(v->va_dpy, dst_surf);
    return 0;
}

int vw_video_process_to_slot_cb(vw_video_t *v, vw_wl_t *wl, int slot_idx,
                                int fit_mode, int scale_mode,
                                float brightness, float contrast,
                                float saturation, float hue) {
    return vpp_process_surface_to(v, wl->slots[slot_idx].surf, fit_mode, scale_mode,
                                  brightness, contrast, saturation, hue);
}

int vw_video_prepare_next(vw_video_t *v, int fit_mode, int scale_mode,
                          float brightness, float contrast,
                          float saturation, float hue) {
    if (!v || v->next_surf == VA_INVALID_SURFACE)
        return -1;
    if (vw_video_decode_next(v) <= 0) {
        v->has_next = 0;
        return -1;
    }
    if (vpp_process_surface_to(v, v->next_surf, fit_mode, scale_mode,
                               brightness, contrast, saturation, hue) == 0) {
        v->has_next = 1;
        return 0;
    }
    v->has_next = 0;
    return -1;
}

static int vpp_blit_rgb(vw_video_t *v, VASurfaceID src, VASurfaceID dst,
                        const VARectangle *srect, const VARectangle *drect,
                        int use_alpha, float alpha, int clear_bg) {
    VAContextID ctx = (v->vpp_trans_ctx != VA_INVALID_ID) ? v->vpp_trans_ctx : v->vpp_ctx;
    VAProcPipelineParameterBuffer param;
    memset(&param, 0, sizeof(param));
    param.surface = src;
    param.surface_region = srect;
    param.output_region = drect;
    param.output_background_color = clear_bg ? 0xFF000000 : 0x00000000;
    param.surface_color_standard = VAProcColorStandardSRGB;
    param.input_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    param.output_color_standard = VAProcColorStandardSRGB;
    param.output_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    param.filter_flags = VA_FILTER_SCALING_DEFAULT;

    VABlendState bs;
    memset(&bs, 0, sizeof(bs));
    if (use_alpha) {
        bs.flags = VA_BLEND_GLOBAL_ALPHA;
        bs.global_alpha = alpha;
        param.blend_state = &bs;
    }

    VABufferID param_buf = VA_INVALID_ID;
    VAStatus st = vaCreateBuffer(v->va_dpy, ctx,
                                 VAProcPipelineParameterBufferType,
                                 sizeof(param), 1, &param, &param_buf);
    if (st != VA_STATUS_SUCCESS)
        return -1;

    st = vaBeginPicture(v->va_dpy, ctx, dst);
    if (st == VA_STATUS_SUCCESS)
        st = vaRenderPicture(v->va_dpy, ctx, &param_buf, 1);
    if (st == VA_STATUS_SUCCESS)
        st = vaEndPicture(v->va_dpy, ctx);

    vaDestroyBuffer(v->va_dpy, param_buf);
    if (st != VA_STATUS_SUCCESS)
        return -1;
    vaSyncSurface(v->va_dpy, dst);
    return 0;
}

int vw_video_snapshot_prev(vw_video_t *v, vw_wl_t *wl, int slot_idx) {
    if (!v || !wl || v->prev_surf == VA_INVALID_SURFACE || slot_idx < 0 || slot_idx >= VW_SLOTS)
        return -1;
    if (wl->slots[slot_idx].surf == VA_INVALID_SURFACE)
        return -1;
    VARectangle r = {0, 0, (uint16_t)v->vpp_out_w, (uint16_t)v->vpp_out_h};
    if (vpp_blit_rgb(v, wl->slots[slot_idx].surf, v->prev_surf, &r, &r, 0, 1.0f, 1) == 0) {
        v->has_prev = 1;
        return 0;
    }
    return -1;
}

/* Pixel-verified single-pass 2-layer VA-API transitions using cached prev_surf + next_surf.
   trans_mode: 0=none, 1=crossfade, 2=fade(out->in through black), 3=fade-in, 4=wipe-left, 5=wipe-right */
int vw_video_render_transition(vw_video_t *v, vw_wl_t *wl, int slot_idx,
                               int trans_mode, float progress) {
    if (!v || !wl || !v->has_next || v->next_surf == VA_INVALID_SURFACE)
        return -1;
    if (progress < 0.0f) progress = 0.0f;
    if (progress > 1.0f) progress = 1.0f;
    /* Smoothstep easing */
    float e = progress * progress * (3.0f - 2.0f * progress);

    VASurfaceID dst = wl->slots[slot_idx].surf;
    VARectangle full = {0, 0, (uint16_t)v->vpp_out_w, (uint16_t)v->vpp_out_h};

    if (trans_mode == 0 || progress >= 1.0f) {
        return vpp_blit_rgb(v, v->next_surf, dst, &full, &full, 0, 1.0f, 1);
    }

    if (trans_mode == 3 || !v->has_prev || v->prev_surf == VA_INVALID_SURFACE) {
        /* Exact linear fade-in over black using VA_BLEND_GLOBAL_ALPHA */
        return vpp_blit_rgb(v, v->next_surf, dst, &full, &full, 1, e, 1);
    }

    if (trans_mode == 2) {
        /* Exact fade out old -> fade in new through pure black */
        if (progress < 0.5f) {
            float p = progress * 2.0f;
            float a = 1.0f - (p * p * (3.0f - 2.0f * p));
            return vpp_blit_rgb(v, v->prev_surf, dst, &full, &full, 1, a, 1);
        } else {
            float p = (progress - 0.5f) * 2.0f;
            float a = p * p * (3.0f - 2.0f * p);
            return vpp_blit_rgb(v, v->next_surf, dst, &full, &full, 1, a, 1);
        }
    }

    /* Single-pass 2-layer VPP compositing: layer 0 = prev_surf, layer 1 = next_surf */
    VAProcPipelineParameterBuffer pp[2];
    memset(pp, 0, sizeof(pp));
    pp[0].surface = v->prev_surf;
    pp[0].surface_region = &full;
    pp[0].output_region = &full;
    pp[0].output_background_color = 0xFF000000;
    pp[0].surface_color_standard = VAProcColorStandardSRGB;
    pp[0].output_color_standard = VAProcColorStandardSRGB;
    pp[0].input_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    pp[0].output_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    pp[0].filter_flags = VA_FILTER_SCALING_DEFAULT;

    pp[1].surface = v->next_surf;
    pp[1].surface_color_standard = VAProcColorStandardSRGB;
    pp[1].output_color_standard = VAProcColorStandardSRGB;
    pp[1].input_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    pp[1].output_color_properties.color_range = VA_SOURCE_RANGE_FULL;
    pp[1].filter_flags = VA_FILTER_SCALING_DEFAULT;

    VABlendState bs;
    memset(&bs, 0, sizeof(bs));
    VARectangle slice = full;

    if (trans_mode == 1) {
        pp[1].surface_region = &full;
        pp[1].output_region = &full;
        bs.flags = VA_BLEND_GLOBAL_ALPHA;
        bs.global_alpha = e;
        pp[1].blend_state = &bs;
    } else if (trans_mode == 4 || trans_mode == 5) {
        int new_w = (int)((float)v->vpp_out_w * e + 0.5f);
        if (new_w <= 0) {
            return vpp_blit_rgb(v, v->prev_surf, dst, &full, &full, 0, 1.0f, 1);
        }
        if (trans_mode == 4) {
            /* wipe-left: incoming grows from right edge */
            slice.x = (int16_t)((int)v->vpp_out_w - new_w);
            slice.width = (uint16_t)new_w;
        } else {
            /* wipe-right: incoming grows from left edge */
            slice.x = 0;
            slice.width = (uint16_t)new_w;
        }
        pp[1].surface_region = &slice;
        pp[1].output_region = &slice;
    }

    VAContextID ctx = (v->vpp_trans_ctx != VA_INVALID_ID) ? v->vpp_trans_ctx : v->vpp_ctx;
    VABufferID b0 = VA_INVALID_ID, b1 = VA_INVALID_ID;
    VAStatus st0 = vaCreateBuffer(v->va_dpy, ctx, VAProcPipelineParameterBufferType,
                                  sizeof(pp[0]), 1, &pp[0], &b0);
    VAStatus st1 = vaCreateBuffer(v->va_dpy, ctx, VAProcPipelineParameterBufferType,
                                  sizeof(pp[1]), 1, &pp[1], &b1);
    if (st0 != VA_STATUS_SUCCESS || st1 != VA_STATUS_SUCCESS) {
        if (b0 != VA_INVALID_ID) vaDestroyBuffer(v->va_dpy, b0);
        if (b1 != VA_INVALID_ID) vaDestroyBuffer(v->va_dpy, b1);
        return -1;
    }

    VABufferID bufs[2] = {b0, b1};
    VAStatus st = vaBeginPicture(v->va_dpy, ctx, dst);
    if (st == VA_STATUS_SUCCESS) st = vaRenderPicture(v->va_dpy, ctx, bufs, 2);
    if (st == VA_STATUS_SUCCESS) st = vaEndPicture(v->va_dpy, ctx);
    vaDestroyBuffer(v->va_dpy, b0);
    vaDestroyBuffer(v->va_dpy, b1);
    if (st != VA_STATUS_SUCCESS)
        return -1;
    vaSyncSurface(v->va_dpy, dst);
    return 0;
}

/* Direct zero-copy NV12 bypass (no VeBox) for benchmarking */
int vw_video_export_direct_to_slot(vw_video_t *v, vw_wl_t *wl, int slot_idx) {
    struct vw_slot *slot = &wl->slots[slot_idx];
    if (slot->buffer) {
        wl_buffer_destroy(slot->buffer);
        slot->buffer = NULL;
    }
    if (slot->pinned_frame) {
        av_frame_free(&slot->pinned_frame);
    }

    AVFrame *cloned = av_frame_clone(v->frame);
    if (!cloned)
        return -1;
    VASurfaceID src_surf = (VASurfaceID)(uintptr_t)cloned->data[3];
    slot->surf = src_surf;
    slot->pinned_frame = cloned;
    slot->buffer = export_surface_to_wl_buffer(wl, v, src_surf, slot);
    if (!slot->buffer) {
        av_frame_free(&slot->pinned_frame);
        return -1;
    }
    return 0;
}

void vw_video_destroy(vw_video_t *v) {
    if (!v)
        return;
    if (v->codec_ctx)
        avcodec_free_context(&v->codec_ctx);
    if (v->fmt_ctx)
        avformat_close_input(&v->fmt_ctx);
    if (v->vpp_trans_ctx != VA_INVALID_ID)
        vaDestroyContext(v->va_dpy, v->vpp_trans_ctx);
    if (v->vpp_ctx != VA_INVALID_ID)
        vaDestroyContext(v->va_dpy, v->vpp_ctx);
    if (v->prev_surf != VA_INVALID_SURFACE)
        vaDestroySurfaces(v->va_dpy, &v->prev_surf, 1);
    if (v->next_surf != VA_INVALID_SURFACE)
        vaDestroySurfaces(v->va_dpy, &v->next_surf, 1);
    if (v->vpp_cfg != VA_INVALID_ID)
        vaDestroyConfig(v->va_dpy, v->vpp_cfg);
    if (v->pkt)
        av_packet_free(&v->pkt);
    if (v->frame)
        av_frame_free(&v->frame);
    if (v->hw_device_ctx)
        av_buffer_unref(&v->hw_device_ctx);
    free(v);
}

/* ------------------------------------------------------------------------- */
/* Minimal ABI-safe terminal helpers for va-wall TUI (zero external crates)  */
/* ------------------------------------------------------------------------- */

static struct termios g_saved_termios;
static int g_termios_saved = 0;

int vw_term_is_tty(void) {
    return isatty(STDIN_FILENO) && isatty(STDOUT_FILENO);
}

int vw_term_enter_raw(void) {
    if (!vw_term_is_tty())
        return -1;
    if (tcgetattr(STDIN_FILENO, &g_saved_termios) != 0)
        return -1;
    g_termios_saved = 1;
    struct termios raw = g_saved_termios;
    raw.c_iflag &= ~(tcflag_t)(BRKINT | ICRNL | INPCK | ISTRIP | IXON);
    raw.c_oflag &= ~(tcflag_t)(OPOST);
    raw.c_cflag |= (tcflag_t)(CS8);
    raw.c_lflag &= ~(tcflag_t)(ECHO | ICANON | IEXTEN | ISIG);
    raw.c_cc[VMIN] = 0;
    raw.c_cc[VTIME] = 0;
    return tcsetattr(STDIN_FILENO, TCSAFLUSH, &raw);
}

void vw_term_leave_raw(void) {
    if (g_termios_saved) {
        tcsetattr(STDIN_FILENO, TCSAFLUSH, &g_saved_termios);
        g_termios_saved = 0;
    }
}

void vw_term_size(int *cols, int *rows) {
    struct winsize ws;
    if (ioctl(STDOUT_FILENO, TIOCGWINSZ, &ws) == 0 && ws.ws_col > 0 && ws.ws_row > 0) {
        *cols = ws.ws_col;
        *rows = ws.ws_row;
    } else {
        *cols = 80;
        *rows = 24;
    }
}

/* Returns bytes read (0 on timeout, -1 on EOF/error). */
int vw_term_read(uint8_t *buf, int max_len, int timeout_ms) {
    struct pollfd pfd = { .fd = STDIN_FILENO, .events = POLLIN };
    int r = poll(&pfd, 1, timeout_ms);
    if (r < 0) {
        if (errno == EINTR) return 0;
        return -1;
    }
    if (r == 0) return 0;
    ssize_t n = read(STDIN_FILENO, buf, (size_t)max_len);
    if (n < 0) {
        if (errno == EAGAIN || errno == EINTR) return 0;
        return -1;
    }
    if (n == 0) return -1;
    return (int)n;
}
