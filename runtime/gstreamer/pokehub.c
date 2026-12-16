#include <gst/gst.h>
#include <string.h>

#define PACKAGE "pokeafk-hub"

#if defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <smmintrin.h>
#define HUB_SSE41_COPY 1
#else
#define HUB_SSE41_COPY 0
#endif

typedef struct _HubVk {
  GstBin parent;
  GstElement *decoder;
  GstElement *download;
  gboolean ready;
  gboolean use_gpu;
  gboolean preflight_done;
  gint preflighting;
  gint preflight_error;
} HubVk;

typedef struct _HubVkClass {
  GstBinClass parent_class;
} HubVkClass;

G_DEFINE_TYPE(HubVk, hub_vk, GST_TYPE_BIN)

GST_DEBUG_CATEGORY_STATIC(hub_vk_debug);
#define GST_CAT_DEFAULT hub_vk_debug

static GstStaticPadTemplate sink_template = GST_STATIC_PAD_TEMPLATE(
    "sink", GST_PAD_SINK, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-h264, profile=(string){high,main,constrained-baseline,baseline}, width=(int)[48,4096], height=(int)[16,4096], stream-format=(string){avc,byte-stream}, alignment=(string)au"));
static GstStaticPadTemplate src_template = GST_STATIC_PAD_TEMPLATE(
    "src", GST_PAD_SRC, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-raw,format=(string){ NV12, I420 }"));

#if HUB_SSE41_COPY
__attribute__((target("sse4.1")))
static void stream_copy(guint8 *dest, const guint8 *src, gsize size) {
  if (((guintptr)src & 15u) != 0) {
    memcpy(dest, src, size);
    return;
  }

  _mm_mfence();
  while (size >= 64) {
    __m128i a = _mm_stream_load_si128((__m128i *)(guintptr)(src));
    __m128i b = _mm_stream_load_si128((__m128i *)(guintptr)(src + 16));
    __m128i c = _mm_stream_load_si128((__m128i *)(guintptr)(src + 32));
    __m128i d = _mm_stream_load_si128((__m128i *)(guintptr)(src + 48));
    _mm_storeu_si128((__m128i *)dest, a);
    _mm_storeu_si128((__m128i *)(dest + 16), b);
    _mm_storeu_si128((__m128i *)(dest + 32), c);
    _mm_storeu_si128((__m128i *)(dest + 48), d);
    src += 64;
    dest += 64;
    size -= 64;
  }
  _mm_mfence();
  memcpy(dest, src, size);
}

static gboolean has_sse41(void) {
  static gsize capability;
  if (g_once_init_enter(&capability)) {
    __builtin_cpu_init();
    g_once_init_leave(&capability,
                      __builtin_cpu_supports("sse4.1") ? 1 : 2);
  }
  return capability == 1;
}
#endif

static void copy_bytes(guint8 *dest, const guint8 *src, gsize size) {
#if HUB_SSE41_COPY
  if (has_sse41()) {
    stream_copy(dest, src, size);
    return;
  }
#endif
  memcpy(dest, src, size);
}

static GstPadProbeReturn copy_failed(GstPad *pad, const gchar *reason) {
  GstElement *element = gst_pad_get_parent_element(pad);
  if (element != NULL) {
    GST_ELEMENT_ERROR(element, RESOURCE, READ,
                      ("Could not copy Vulkan video to system memory"),
                      ("%s", reason));
    gst_object_unref(element);
  }
  return GST_PAD_PROBE_DROP;
}

static GstPadProbeReturn move_to_ram(GstPad *pad, GstPadProbeInfo *info,
                                     gpointer user_data) {
  (void)user_data;
  if ((GST_PAD_PROBE_INFO_TYPE(info) & GST_PAD_PROBE_TYPE_BUFFER) == 0)
    return GST_PAD_PROBE_OK;

  GstBuffer *input = GST_PAD_PROBE_INFO_BUFFER(info);
  if (input == NULL)
    return GST_PAD_PROBE_OK;

  gsize size = gst_buffer_get_size(input);
  if (size == 0)
    return GST_PAD_PROBE_OK;

  GstBuffer *output = gst_buffer_new_allocate(NULL, size, NULL);
  GstMapInfo write_map;
  if (output == NULL || !gst_buffer_map(output, &write_map, GST_MAP_WRITE)) {
    gst_clear_buffer(&output);
    return copy_failed(pad, "host buffer allocation or mapping failed");
  }
  if (write_map.size < size) {
    gst_buffer_unmap(output, &write_map);
    gst_buffer_unref(output);
    return copy_failed(pad, "host buffer was shorter than the Vulkan frame");
  }

  gsize offset = 0;
  for (guint i = 0; i < gst_buffer_n_memory(input); i++) {
    GstMemory *memory = gst_buffer_peek_memory(input, i);
    GstMapInfo read_map;
    if (!gst_memory_map(memory, &read_map, GST_MAP_READ)) {
      gst_buffer_unmap(output, &write_map);
      gst_buffer_unref(output);
      return copy_failed(pad, "Vulkan frame memory could not be mapped");
    }
    if (offset > write_map.size || read_map.size > write_map.size - offset) {
      gst_memory_unmap(memory, &read_map);
      gst_buffer_unmap(output, &write_map);
      gst_buffer_unref(output);
      return copy_failed(pad, "Vulkan frame memory exceeded its host buffer");
    }

    copy_bytes(write_map.data + offset, read_map.data, read_map.size);
    offset += read_map.size;
    gst_memory_unmap(memory, &read_map);
  }
  gst_buffer_unmap(output, &write_map);

  if (offset != size ||
      !gst_buffer_copy_into(output, input, GST_BUFFER_COPY_METADATA, 0, -1)) {
    gst_buffer_unref(output);
    return copy_failed(pad, "Vulkan frame metadata or size could not be copied");
  }

  GST_PAD_PROBE_INFO_DATA(info) = output;
  gst_buffer_unref(input);
  return GST_PAD_PROBE_OK;
}

static void clear_chain(HubVk *self) {
  GstPad *ghost = gst_element_get_static_pad(GST_ELEMENT(self), "sink");
  if (ghost != NULL) {
    gst_ghost_pad_set_target(GST_GHOST_PAD(ghost), NULL);
    gst_object_unref(ghost);
  }
  ghost = gst_element_get_static_pad(GST_ELEMENT(self), "src");
  if (ghost != NULL) {
    gst_ghost_pad_set_target(GST_GHOST_PAD(ghost), NULL);
    gst_object_unref(ghost);
  }

  if (self->decoder != NULL && self->download != NULL)
    gst_element_unlink(self->decoder, self->download);

  GstElement *children[] = {self->download, self->decoder};
  for (guint i = 0; i < G_N_ELEMENTS(children); i++) {
    if (children[i] != NULL)
      gst_element_set_state(children[i], GST_STATE_NULL);
  }
  for (guint i = 0; i < G_N_ELEMENTS(children); i++) {
    if (children[i] != NULL &&
        GST_OBJECT_PARENT(children[i]) == GST_OBJECT(self))
      gst_bin_remove(GST_BIN(self), children[i]);
  }

  self->decoder = NULL;
  self->download = NULL;
  self->ready = FALSE;
  self->use_gpu = FALSE;
  self->preflight_done = FALSE;
}

static gboolean build_chain(HubVk *self, gboolean use_gpu) {
  const gchar *failure = "decoder factory is unavailable";
  GstElement *decoder = gst_element_factory_make(
      use_gpu ? "vulkanh264dec" : "avdec_h264", "decoder");
  GstElement *download = use_gpu
                             ? gst_element_factory_make("vulkandownload", "download")
                             : NULL;
  if (decoder == NULL)
    goto failed;
  if (use_gpu && download == NULL) {
    failure = "Vulkan download factory is unavailable";
    goto failed;
  }

  if (!gst_bin_add(GST_BIN(self), decoder)) {
    failure = "decoder could not be added to the pipeline bin";
    goto failed;
  }
  self->decoder = decoder;
  decoder = NULL;
  if (download != NULL) {
    if (!gst_bin_add(GST_BIN(self), download)) {
      failure = "Vulkan downloader could not be added to the pipeline bin";
      goto failed;
    }
    self->download = download;
    download = NULL;
  }
  if (self->download != NULL &&
      !gst_element_link(self->decoder, self->download)) {
    failure = "Vulkan decoder and downloader pads or caps are incompatible";
    goto failed;
  }

  GstPad *sink_pad = gst_element_get_static_pad(self->decoder, "sink");
  GstElement *last = self->download != NULL ? self->download : self->decoder;
  GstPad *src_pad = gst_element_get_static_pad(last, "src");
  GstPad *ghost_sink = gst_element_get_static_pad(GST_ELEMENT(self), "sink");
  GstPad *ghost_src = gst_element_get_static_pad(GST_ELEMENT(self), "src");
  gboolean exposed = sink_pad != NULL && src_pad != NULL &&
                     ghost_sink != NULL && ghost_src != NULL &&
                     gst_ghost_pad_set_target(GST_GHOST_PAD(ghost_sink), sink_pad) &&
                     gst_ghost_pad_set_target(GST_GHOST_PAD(ghost_src), src_pad);
  gst_clear_object(&sink_pad);
  gst_clear_object(&src_pad);
  gst_clear_object(&ghost_sink);
  gst_clear_object(&ghost_src);
  if (!exposed) {
    failure = "decoder pads could not be exposed through the bin";
    goto failed;
  }

  if (self->download != NULL) {
    GstPad *copy_pad = gst_element_get_static_pad(self->download, "src");
    gulong probe = copy_pad != NULL
                       ? gst_pad_add_probe(copy_pad, GST_PAD_PROBE_TYPE_BUFFER,
                                           move_to_ram, NULL, NULL)
                       : 0;
    gst_clear_object(&copy_pad);
    if (probe == 0) {
      failure = "Vulkan output memory probe could not be installed";
      goto failed;
    }
  }

  self->ready = TRUE;
  self->use_gpu = use_gpu;
  return TRUE;

failed:
  GstElement *linked_decoder = decoder != NULL ? decoder : self->decoder;
  if (linked_decoder != NULL && download != NULL)
    gst_element_unlink(linked_decoder, download);
  if (decoder != NULL) {
    gst_element_set_state(decoder, GST_STATE_NULL);
    gst_object_unref(decoder);
  }
  if (download != NULL) {
    gst_element_set_state(download, GST_STATE_NULL);
    gst_object_unref(download);
  }
  clear_chain(self);
  GST_WARNING_OBJECT(self, "Could not construct %s decoder chain: %s",
                     use_gpu ? "Vulkan" : "software", failure);
  return FALSE;
}

static gboolean has_factory(const gchar *name) {
  GstElementFactory *factory = gst_element_factory_find(name);
  if (factory == NULL)
    return FALSE;
  gst_object_unref(factory);
  return TRUE;
}

static GstStateChangeReturn hub_vk_change_state(GstElement *element,
                                                 GstStateChange transition) {
  HubVk *self = (HubVk *)element;
  if (transition == GST_STATE_CHANGE_NULL_TO_READY) {
    if (!self->ready) {
      GST_ELEMENT_ERROR(self, CORE, MISSING_PLUGIN,
                        ("No usable H.264 decoder is available"),
                        ("Vulkan initialization failed and avdec_h264 could not be created"));
      return GST_STATE_CHANGE_FAILURE;
    }
    if (self->preflight_done)
      return GST_ELEMENT_CLASS(hub_vk_parent_class)->change_state(element,
                                                                  transition);
    if (!self->use_gpu) {
      self->preflight_done = TRUE;
      GST_INFO_OBJECT(self, "Using avdec_h264 software decoder");
      return GST_ELEMENT_CLASS(hub_vk_parent_class)->change_state(element,
                                                                  transition);
    }

    g_atomic_int_set(&self->preflight_error, FALSE);
    g_atomic_int_set(&self->preflighting, TRUE);
    GstStateChangeReturn result =
        GST_ELEMENT_CLASS(hub_vk_parent_class)->change_state(element, transition);
    g_atomic_int_set(&self->preflighting, FALSE);
    gboolean gpu_ready = result != GST_STATE_CHANGE_FAILURE &&
                         !g_atomic_int_get(&self->preflight_error);
    self->preflight_done = TRUE;
    if (gpu_ready) {
      GST_INFO_OBJECT(self, "Using Vulkan H.264 decoder");
      return result;
    }

    GST_WARNING_OBJECT(self,
                       "Vulkan path refused READY; switching to avdec_h264");
    clear_chain(self);
    if (!build_chain(self, FALSE)) {
      GST_ELEMENT_ERROR(self, CORE, MISSING_PLUGIN,
                        ("No usable H.264 decoder is available"),
                        ("Vulkan refused READY and avdec_h264 could not be created"));
      return GST_STATE_CHANGE_FAILURE;
    }
    self->preflight_done = TRUE;
    GST_INFO_OBJECT(self, "Using avdec_h264 software decoder");
    return GST_ELEMENT_CLASS(hub_vk_parent_class)->change_state(element,
                                                                transition);
  }

  /* shortcut: late GPU errors stay visible; add live-chain recovery after keyframe/event replay is verified. */
  return GST_ELEMENT_CLASS(hub_vk_parent_class)->change_state(element,
                                                              transition);
}

static void hub_vk_handle_message(GstBin *bin, GstMessage *message) {
  HubVk *self = (HubVk *)bin;
  GstObject *source = GST_MESSAGE_SRC(message);
  gboolean from_gpu = source == GST_OBJECT(self->decoder) ||
                      source == GST_OBJECT(self->download);
  if (g_atomic_int_get(&self->preflighting) && from_gpu &&
      GST_MESSAGE_TYPE(message) == GST_MESSAGE_ERROR) {
    GError *error = NULL;
    gchar *debug = NULL;
    gst_message_parse_error(message, &error, &debug);
    GST_WARNING_OBJECT(self, "Suppressing recovered Vulkan preflight error: %s",
                       error != NULL ? error->message : "unknown error");
    g_clear_error(&error);
    g_free(debug);
    g_atomic_int_set(&self->preflight_error, TRUE);
    gst_message_unref(message);
    return;
  }
  GST_BIN_CLASS(hub_vk_parent_class)->handle_message(bin, message);
}

/* Vulkan 1.28 may allocate the first pictures of a new SPS from the old pool.
 * A READY cycle clears output_state but can retain the old SPS dimensions.
 * Recreate only this stream’s decoder and downloader before forwarding CAPS. */
static GstPadProbeReturn restart_on_resize(GstPad *pad, GstPadProbeInfo *info,
                                           gpointer data) {
  HubVk *self = data;
  GstEvent *event = GST_PAD_PROBE_INFO_EVENT(info);
  if (!self->use_gpu || GST_EVENT_TYPE(event) != GST_EVENT_CAPS)
    return GST_PAD_PROBE_OK;
  GstCaps *caps = NULL;
  gst_event_parse_caps(event, &caps);
  gint width, height;
  if (!gst_structure_get_int(gst_caps_get_structure(caps, 0), "width", &width) ||
      !gst_structure_get_int(gst_caps_get_structure(caps, 0), "height", &height))
    return GST_PAD_PROBE_OK;
  GstCaps *old = gst_pad_get_current_caps(pad);
  if (!old)
    return GST_PAD_PROBE_OK;
  gint w, h;
  gboolean changed = gst_structure_get_int(gst_caps_get_structure(old, 0), "width", &w) &&
                     gst_structure_get_int(gst_caps_get_structure(old, 0), "height", &h) &&
                     (w != width || h != height);
  gst_caps_unref(old);
  if (changed) {
    GST_INFO_OBJECT(self, "Recreate Vulkan for %dx%d -> %dx%d", w, h, width, height);
    clear_chain(self);
    if (!build_chain(self, TRUE) ||
        !gst_element_sync_state_with_parent(self->download) ||
        !gst_element_sync_state_with_parent(self->decoder)) {
      GST_ELEMENT_ERROR(self, CORE, NEGOTIATION,
                        ("Could not recreate Vulkan video dimensions"), (NULL));
      return GST_PAD_PROBE_DROP;
    }
  }
  return GST_PAD_PROBE_OK;
}

static void hub_vk_init(HubVk *self) {
  GstElementClass *klass = GST_ELEMENT_GET_CLASS(self);
  GstPad *pad = gst_ghost_pad_new_no_target_from_template(
      "sink", gst_element_class_get_pad_template(klass, "sink"));
  if (pad != NULL) {
    gst_pad_add_probe(pad, GST_PAD_PROBE_TYPE_EVENT_DOWNSTREAM,
                      restart_on_resize, self, NULL);
    gst_element_add_pad(GST_ELEMENT(self), pad);
  }
  pad = gst_ghost_pad_new_no_target_from_template(
      "src", gst_element_class_get_pad_template(klass, "src"));
  if (pad != NULL)
    gst_element_add_pad(GST_ELEMENT(self), pad);

  gboolean gpu_available = has_factory("vulkanh264dec") &&
                           has_factory("vulkandownload");
  if (gpu_available && build_chain(self, TRUE))
    return;

  if (gpu_available)
    GST_WARNING_OBJECT(self,
                       "Vulkan chain could not be constructed; trying avdec_h264");
  if (!build_chain(self, FALSE))
    GST_ERROR_OBJECT(self, "Vulkan path and avdec_h264 fallback are unavailable");
}

static void hub_vk_class_init(HubVkClass *klass) {
  GST_DEBUG_CATEGORY_INIT(hub_vk_debug, "hubvk", 0, "PokéHUB H.264 decoder");
  GstElementClass *element_class = GST_ELEMENT_CLASS(klass);
  GST_BIN_CLASS(klass)->handle_message = hub_vk_handle_message;
  element_class->change_state = hub_vk_change_state;
  gst_element_class_set_static_metadata(
      element_class, "Hub H.264 Vulkan", "Codec/Decoder/Video/Hardware",
      "H.264 decoder with bounded software fallback", "PokeHUB");
  gst_element_class_add_static_pad_template(element_class, &sink_template);
  gst_element_class_add_static_pad_template(element_class, &src_template);
}

static gboolean plugin_init(GstPlugin *plugin) {
  return gst_element_register(plugin, "hubvkdec", GST_RANK_PRIMARY + 12,
                              hub_vk_get_type());
}

GST_PLUGIN_DEFINE(GST_VERSION_MAJOR, GST_VERSION_MINOR, hubvk, "Hub Vulkan",
                  plugin_init, "1.0", "Proprietary", PACKAGE,
                  "https://github.com/Sinapta-Solutions/pokeafkhub")
