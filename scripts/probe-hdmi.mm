// Read-only Core Audio probe using the same device resolver as the desktop app.
// Build with clang++ -std=c++17 -fobjc-arc -framework CoreAudio -framework AudioToolbox -framework Foundation scripts/probe-hdmi.mm -o /tmp/probe-hdmi
#include "../src-tauri/native/macos_process_tap.mm"

int main(int argc, char **argv) {
    if (argc != 2) {
        fprintf(stderr, "Usage: probe-hdmi 'HDMI output name'\n");
        return 2;
    }
    SMEncodedFormatInfo formats[256]{};
    SMEncodedProbeResult result{};
    char error[1024]{};
    if (!sm_encoded_audio_probe(argv[1], formats, 256, &result, error, sizeof(error))) {
        fprintf(stderr, "%s\n", error);
        return 1;
    }
    printf("%s (%u formats)\n", result.name, result.total_format_count);
    for (unsigned i = 0; i < result.format_count; ++i) {
        auto &f = formats[i];
        auto id = f.format_id;
        printf("%c stream %u %c%c%c%c %.0f-%.0f Hz %u ch %u bits %u bytes/frame\n",
               f.is_current ? '*' : ' ', f.stream_id, id >> 24, id >> 16 & 255,
               id >> 8 & 255, id & 255, f.sample_rate_min, f.sample_rate_max, f.channels_per_frame,
               f.bits_per_channel, f.bytes_per_frame);
    }
    return result.truncated ? 3 : 0;
}
