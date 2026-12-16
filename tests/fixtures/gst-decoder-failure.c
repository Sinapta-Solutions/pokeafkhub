#include <gst/gst.h>

#define PACKAGE "pokehub-gst-decoder-test"

typedef struct _FailingVulkanDecoder {
  GstElement parent;
} FailingVulkanDecoder;

typedef struct _FailingVulkanDecoderClass {
  GstElementClass parent_class;
} FailingVulkanDecoderClass;

typedef struct _FakeVulkanDownload {
  GstElement parent;
} FakeVulkanDownload;

typedef struct _FakeVulkanDownloadClass {
  GstElementClass parent_class;
} FakeVulkanDownloadClass;

G_DEFINE_TYPE(FailingVulkanDecoder, failing_vulkan_decoder, GST_TYPE_ELEMENT)
G_DEFINE_TYPE(FakeVulkanDownload, fake_vulkan_download, GST_TYPE_ELEMENT)

static GstStaticPadTemplate decoder_sink = GST_STATIC_PAD_TEMPLATE(
    "sink", GST_PAD_SINK, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-h264, profile=(string){high,main,constrained-baseline,baseline}, width=(int)[48,4096], height=(int)[16,4096], stream-format=(string){avc,byte-stream}, alignment=(string)au"));
static GstStaticPadTemplate decoder_src = GST_STATIC_PAD_TEMPLATE(
    "src", GST_PAD_SRC, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-raw(memory:VulkanImage),format=(string)NV12"));
static GstStaticPadTemplate download_sink = GST_STATIC_PAD_TEMPLATE(
    "sink", GST_PAD_SINK, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-raw(memory:VulkanImage),format=(string)NV12"));
static GstStaticPadTemplate download_src = GST_STATIC_PAD_TEMPLATE(
    "src", GST_PAD_SRC, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("video/x-raw,format=(string)NV12"));

static GstStateChangeReturn failing_change_state(GstElement *element,
                                                  GstStateChange transition) {
  if (transition == GST_STATE_CHANGE_NULL_TO_READY)
    return GST_STATE_CHANGE_FAILURE;
  return GST_ELEMENT_CLASS(failing_vulkan_decoder_parent_class)->change_state(
      element, transition);
}

static void failing_vulkan_decoder_init(FailingVulkanDecoder *self) {
  gst_element_add_pad(
      GST_ELEMENT(self),
      gst_pad_new_from_static_template(&decoder_sink, "sink"));
  gst_element_add_pad(
      GST_ELEMENT(self),
      gst_pad_new_from_static_template(&decoder_src, "src"));
}

static void failing_vulkan_decoder_class_init(
    FailingVulkanDecoderClass *klass) {
  GST_ELEMENT_CLASS(klass)->change_state = failing_change_state;
  gst_element_class_set_static_metadata(
      GST_ELEMENT_CLASS(klass), "Injected Vulkan state failure",
      "Codec/Decoder/Video/Hardware", "Test fixture only", "PokéHUB");
  gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(klass),
                                            &decoder_sink);
  gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(klass),
                                            &decoder_src);
}

static void fake_vulkan_download_init(FakeVulkanDownload *self) {
  gst_element_add_pad(
      GST_ELEMENT(self),
      gst_pad_new_from_static_template(&download_sink, "sink"));
  gst_element_add_pad(
      GST_ELEMENT(self),
      gst_pad_new_from_static_template(&download_src, "src"));
}

static void fake_vulkan_download_class_init(FakeVulkanDownloadClass *klass) {
  gst_element_class_set_static_metadata(
      GST_ELEMENT_CLASS(klass), "Injected Vulkan downloader", "Filter/Video",
      "Test fixture only", "PokéHUB");
  gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(klass),
                                            &download_sink);
  gst_element_class_add_static_pad_template(GST_ELEMENT_CLASS(klass),
                                            &download_src);
}

static gboolean plugin_init(GstPlugin *plugin) {
  return gst_element_register(plugin, "vulkanh264dec", GST_RANK_NONE,
                              failing_vulkan_decoder_get_type()) &&
         gst_element_register(plugin, "vulkandownload", GST_RANK_NONE,
                              fake_vulkan_download_get_type());
}

GST_PLUGIN_DEFINE(GST_VERSION_MAJOR, GST_VERSION_MINOR, pokefail,
                  "PokéHUB decoder test failure injection", plugin_init,
                  "1.0", "Proprietary", PACKAGE, "local-test-only")
