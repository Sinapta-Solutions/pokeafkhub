// A quality switch can announce new dimensions before the encoded SPS changes.
// Feed the same AVC access unit twice. Both frames must use the encoded size.
#include <gst/app/gstappsink.h>
#include <gst/app/gstappsrc.h>
#include <gst/gst.h>
#include <stdlib.h>

#define fail(...) do { g_printerr(__VA_ARGS__); g_printerr("\n"); exit(1); } while (0)

static GstElement *pipeline(const char *description) {
  GError *error = NULL;
  GstElement *result = gst_parse_launch(description, &error);
  if (error || !result)
    fail("Could not create test pipeline: %s", error ? error->message : "empty");
  return result;
}

static void start(GstElement *pipeline) {
  if (gst_element_set_state(pipeline, GST_STATE_PLAYING) == GST_STATE_CHANGE_FAILURE)
    fail("Could not start test pipeline");
}

static GstSample *pull(GstElement *sink, GstElement *pipeline, const char *stage) {
  GstSample *sample = gst_app_sink_try_pull_sample(GST_APP_SINK(sink), 5 * GST_SECOND);
  if (!sample) {
    GstBus *bus = gst_element_get_bus(pipeline);
    GstMessage *message = gst_bus_pop_filtered(bus, GST_MESSAGE_ERROR);
    if (message) {
      GError *error = NULL;
      gchar *detail = NULL;
      gst_message_parse_error(message, &error, &detail);
      fail("%s: %s (%s)", stage, error->message, detail ? detail : "no detail");
    }
    fail("No frame at %s", stage);
  }
  return sample;
}

int main(int argc, char **argv) {
  gst_init(&argc, &argv);
  if (argc != 2)
    return 2;
  GstElement *parser = pipeline("filesrc name=file ! h264parse config-interval=-1 ! "
      "video/x-h264,stream-format=avc,alignment=au ! appsink name=encoded sync=false wait-on-eos=false");
  GstElement *file = gst_bin_get_by_name(GST_BIN(parser), "file");
  g_object_set(file, "location", argv[1], NULL);
  gst_object_unref(file);
  GstElement *encoded = gst_bin_get_by_name(GST_BIN(parser), "encoded");
  start(parser);
  GstSample *unit = pull(encoded, parser, "AVC parser");
  gst_element_set_state(parser, GST_STATE_NULL);
  gst_object_unref(encoded);
  gst_object_unref(parser);
  GstCaps *caps = gst_sample_get_caps(unit);
  if (!caps || !gst_structure_has_field(gst_caps_get_structure(caps, 0), "codec_data"))
    fail("Expected H.264 codec_data");

  GstElement *decode = pipeline("appsrc name=input is-live=true format=time ! "
      "hubvkdec ! appsink name=frames sync=false async=false");
  GstElement *input = gst_bin_get_by_name(GST_BIN(decode), "input");
  GstElement *frames = gst_bin_get_by_name(GST_BIN(decode), "frames");
  start(decode);
  for (int i = 0; i < 2; i++) {
    GstCaps *next = gst_caps_copy(caps);
    if (i)
      gst_caps_set_simple(next, "width", G_TYPE_INT, 1280, "height", G_TYPE_INT, 720, NULL);
    gst_app_src_set_caps(GST_APP_SRC(input), next);
    gst_caps_unref(next);
    GstBuffer *buffer = gst_buffer_copy_deep(gst_sample_get_buffer(unit));
    GST_BUFFER_PTS(buffer) = GST_BUFFER_DTS(buffer) = i * (GST_SECOND / 30);
    GST_BUFFER_DURATION(buffer) = GST_SECOND / 30;
    if (i)
      GST_BUFFER_FLAG_UNSET(buffer, GST_BUFFER_FLAG_DISCONT);
    if (gst_app_src_push_buffer(GST_APP_SRC(input), buffer) != GST_FLOW_OK)
      fail("Failed to push AVC frame %d", i);
    GstSample *output = pull(frames, decode, i ? "changed dimensions" : "first frame");
    const GstStructure *raw = gst_caps_get_structure(gst_sample_get_caps(output), 0);
    gint w, h;
    if (!gst_structure_get_int(raw, "width", &w) || !gst_structure_get_int(raw, "height", &h) ||
        w != 640 || h != 360)
      fail("Wrong decoded size for frame %d", i);
    gst_sample_unref(output);
  }
  if (gst_app_src_end_of_stream(GST_APP_SRC(input)) != GST_FLOW_OK)
    fail("Failed to end AVC stream");
  GstBus *bus = gst_element_get_bus(decode);
  GstMessage *message = gst_bus_timed_pop_filtered(bus, 5 * GST_SECOND, GST_MESSAGE_ERROR | GST_MESSAGE_EOS);
  if (!message || GST_MESSAGE_TYPE(message) != GST_MESSAGE_EOS)
    fail("Missing EOS after AVC renegotiation");
  gst_message_unref(message);
  gst_object_unref(bus);
  gst_element_set_state(decode, GST_STATE_NULL);
  gst_object_unref(input);
  gst_object_unref(frames);
  gst_object_unref(decode);
  gst_sample_unref(unit);
  g_print("avc_reused_sps=640x360 requested=1280x720 frames=2 eos=confirmed\n");
  return 0;
}
