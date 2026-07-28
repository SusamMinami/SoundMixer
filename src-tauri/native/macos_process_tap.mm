#import <CoreAudio/AudioHardware.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>

#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <unistd.h>
#include <vector>

extern "C" {

typedef void (*SMProcessCallback)(
    void *context,
    const float *input,
    float *output,
    uint32_t frames,
    uint32_t channels);

struct SMDeviceInfo {
    double sample_rate;
    uint32_t channels;
    uint32_t device_id;
    char name[256];
};

struct SMEncodedFormatInfo {
    uint32_t stream_id;
    uint32_t format_id;
    uint32_t format_flags;
    double sample_rate_min;
    double sample_rate_max;
    uint32_t bytes_per_packet;
    uint32_t frames_per_packet;
    uint32_t bytes_per_frame;
    uint32_t channels_per_frame;
    uint32_t bits_per_channel;
    uint32_t is_current;
};

struct SMEncodedProbeResult {
    uint32_t device_id;
    uint32_t stream_count;
    uint32_t format_count;
    uint32_t total_format_count;
    uint32_t truncated;
    char name[256];
};

bool sm_process_tap_available();
bool sm_process_tap_probe(
    const char *device_name,
    SMDeviceInfo *info,
    char *error,
    size_t error_size);
bool sm_encoded_audio_probe(
    const char *device_name,
    SMEncodedFormatInfo *formats,
    size_t format_capacity,
    SMEncodedProbeResult *result,
    char *error,
    size_t error_size);
void *sm_process_tap_start(
    const char *device_name,
    void *processor_context,
    SMProcessCallback callback,
    uint32_t replay_pcm_output,
    char *error,
    size_t error_size);
void sm_process_tap_stop(void *opaque_handle);
uint64_t sm_process_tap_callback_count(void *opaque_handle);
bool sm_process_tap_debug_summary(
    void *opaque_handle,
    char *summary,
    size_t summary_size);

}

namespace {

constexpr uint32_t kMaximumFramesPerCallback = 8192;
constexpr uint32_t kRingCapacityFrames = 32768;
constexpr uint32_t kDebugBufferCount = 4;

struct SMBufferDebugStats {
    std::atomic<uint32_t> channels{0};
    std::atomic<uint32_t> bytes{0};
    std::atomic<uint32_t> peak_bits{0};
};

struct SMProcessTapHandle {
    AudioObjectID tap_id = kAudioObjectUnknown;
    AudioObjectID aggregate_id = kAudioObjectUnknown;
    AudioDeviceIOProcID io_proc = nullptr;
    AudioUnit output_unit = nullptr;
    void *processor_context = nullptr;
    SMProcessCallback callback = nullptr;
    uint32_t channels = 0;
    double sample_rate = 0.0;
    std::vector<float> input_scratch;
    std::vector<float> output_scratch;
    std::vector<float> ring;
    std::atomic<uint64_t> ring_read_frame{0};
    std::atomic<uint64_t> ring_write_frame{0};
    std::atomic<uint64_t> callback_count{0};
    bool replay_pcm_output = true;
    std::atomic<uint32_t> uses_output_clock{0};
    std::atomic<uint32_t> input_buffer_count{0};
    std::atomic<uint32_t> input_channel_count{0};
    std::atomic<uint32_t> selected_first_channel{0};
    std::atomic<uint32_t> input_frames{0};
    std::atomic<uint32_t> diagnostic_callbacks_remaining{512};
    SMBufferDebugStats buffer_stats[kDebugBufferCount];
};

AudioObjectPropertyAddress property_address(
    AudioObjectPropertySelector selector,
    AudioObjectPropertyScope scope = kAudioObjectPropertyScopeGlobal) {
    return AudioObjectPropertyAddress{
        selector,
        scope,
        kAudioObjectPropertyElementMain,
    };
}

void set_error(char *error, size_t error_size, const std::string &message) {
    if (error == nullptr || error_size == 0) {
        return;
    }
    std::snprintf(error, error_size, "%s", message.c_str());
}

std::string status_message(const char *operation, OSStatus status) {
    char code[5] = {};
    uint32_t value = static_cast<uint32_t>(status);
    code[0] = static_cast<char>((value >> 24) & 0xff);
    code[1] = static_cast<char>((value >> 16) & 0xff);
    code[2] = static_cast<char>((value >> 8) & 0xff);
    code[3] = static_cast<char>(value & 0xff);
    bool printable = true;
    for (int index = 0; index < 4; ++index) {
        printable = printable && std::isprint(static_cast<unsigned char>(code[index]));
    }
    char message[192] = {};
    if (printable) {
        std::snprintf(message, sizeof(message), "%s failed: '%s' (%d)", operation, code, status);
    } else {
        std::snprintf(message, sizeof(message), "%s failed: %d", operation, status);
    }
    return message;
}

void update_peak_bits(std::atomic<uint32_t> &destination, float peak) {
    if (!std::isfinite(peak) || peak < 0.0f) {
        return;
    }
    uint32_t bits = 0;
    std::memcpy(&bits, &peak, sizeof(bits));
    uint32_t current = destination.load(std::memory_order_relaxed);
    while (current < bits &&
           !destination.compare_exchange_weak(
               current,
               bits,
               std::memory_order_relaxed,
               std::memory_order_relaxed)) {
    }
}

bool read_cf_string(
    AudioObjectID object_id,
    AudioObjectPropertySelector selector,
    std::string &output) {
    AudioObjectPropertyAddress address = property_address(selector);
    CFStringRef value = nullptr;
    UInt32 size = sizeof(value);
    OSStatus status = AudioObjectGetPropertyData(
        object_id,
        &address,
        0,
        nullptr,
        &size,
        &value);
    if (status != noErr || value == nullptr) {
        return false;
    }
    char buffer[1024] = {};
    bool converted = CFStringGetCString(
        value,
        buffer,
        sizeof(buffer),
        kCFStringEncodingUTF8);
    CFRelease(value);
    if (!converted) {
        return false;
    }
    output.assign(buffer);
    return true;
}

bool read_cf_string_with_retry(
    AudioObjectID object_id,
    AudioObjectPropertySelector selector,
    std::string &output) {
    for (uint32_t attempt = 0; attempt < 100; ++attempt) {
        if (read_cf_string(object_id, selector, output)) {
            return true;
        }
        usleep(20'000);
    }
    return false;
}

uint32_t stream_channel_count(
    AudioObjectID device_id,
    AudioObjectPropertyScope scope) {
    AudioObjectPropertyAddress address = property_address(
        kAudioDevicePropertyStreamConfiguration,
        scope);
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(
            device_id,
            &address,
            0,
            nullptr,
            &size) != noErr ||
        size < offsetof(AudioBufferList, mBuffers)) {
        return 0;
    }
    std::vector<uint8_t> storage(size);
    auto *buffers = reinterpret_cast<AudioBufferList *>(storage.data());
    if (AudioObjectGetPropertyData(
            device_id,
            &address,
            0,
            nullptr,
            &size,
            buffers) != noErr) {
        return 0;
    }
    uint32_t channels = 0;
    for (UInt32 index = 0; index < buffers->mNumberBuffers; ++index) {
        channels += buffers->mBuffers[index].mNumberChannels;
    }
    return channels;
}

uint32_t output_channel_count(AudioObjectID device_id) {
    return stream_channel_count(device_id, kAudioDevicePropertyScopeOutput);
}

bool nominal_sample_rate(AudioObjectID device_id, double &sample_rate) {
    AudioObjectPropertyAddress address =
        property_address(kAudioDevicePropertyNominalSampleRate);
    UInt32 size = sizeof(sample_rate);
    return AudioObjectGetPropertyData(
               device_id,
               &address,
               0,
               nullptr,
               &size,
               &sample_rate) == noErr &&
        sample_rate > 0.0;
}

bool default_output_device(AudioObjectID &device_id) {
    AudioObjectPropertyAddress address =
        property_address(kAudioHardwarePropertyDefaultOutputDevice);
    UInt32 size = sizeof(device_id);
    return AudioObjectGetPropertyData(
               kAudioObjectSystemObject,
               &address,
               0,
               nullptr,
               &size,
               &device_id) == noErr &&
        device_id != kAudioObjectUnknown;
}

bool resolve_output_device(
    const char *requested_name,
    SMDeviceInfo &info,
    std::string &error) {
    AudioObjectID selected = kAudioObjectUnknown;
    std::string selected_name;
    const bool use_default = requested_name == nullptr || requested_name[0] == '\0';
    if (use_default) {
        if (!default_output_device(selected)) {
            error = "No default Core Audio output device is available";
            return false;
        }
        read_cf_string(selected, kAudioObjectPropertyName, selected_name);
    } else {
        AudioObjectPropertyAddress address =
            property_address(kAudioHardwarePropertyDevices);
        UInt32 size = 0;
        OSStatus status = AudioObjectGetPropertyDataSize(
            kAudioObjectSystemObject,
            &address,
            0,
            nullptr,
            &size);
        if (status != noErr) {
            error = status_message("Audio device enumeration", status);
            return false;
        }
        std::vector<AudioObjectID> devices(size / sizeof(AudioObjectID));
        status = AudioObjectGetPropertyData(
            kAudioObjectSystemObject,
            &address,
            0,
            nullptr,
            &size,
            devices.data());
        if (status != noErr) {
            error = status_message("Audio device enumeration", status);
            return false;
        }
        for (AudioObjectID device_id : devices) {
            std::string name;
            if (output_channel_count(device_id) == 0 ||
                !read_cf_string(device_id, kAudioObjectPropertyName, name)) {
                continue;
            }
            if (name == requested_name) {
                selected = device_id;
                selected_name = name;
                break;
            }
        }
        if (selected == kAudioObjectUnknown) {
            error = std::string("Core Audio output device not found: ") + requested_name;
            return false;
        }
    }

    double sample_rate = 0.0;
    uint32_t channels = output_channel_count(selected);
    if (channels == 0 || !nominal_sample_rate(selected, sample_rate)) {
        error = "The selected Core Audio device has no usable output stream";
        return false;
    }
    info.sample_rate = sample_rate;
    info.channels = channels;
    info.device_id = selected;
    std::snprintf(info.name, sizeof(info.name), "%s", selected_name.c_str());
    return true;
}

bool output_streams(
    AudioObjectID device_id,
    std::vector<AudioObjectID> &streams,
    std::string &error) {
    AudioObjectPropertyAddress address = property_address(
        kAudioDevicePropertyStreams,
        kAudioDevicePropertyScopeOutput);
    UInt32 size = 0;
    OSStatus status = AudioObjectGetPropertyDataSize(
        device_id,
        &address,
        0,
        nullptr,
        &size);
    if (status != noErr) {
        error = status_message("Core Audio output stream enumeration", status);
        return false;
    }
    if (size == 0 || size % sizeof(AudioObjectID) != 0) {
        error = "The selected Core Audio device exposes no output streams";
        return false;
    }
    streams.resize(size / sizeof(AudioObjectID));
    status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        streams.data());
    if (status != noErr) {
        error = status_message("Core Audio output stream enumeration", status);
        return false;
    }
    return true;
}

bool current_physical_format(
    AudioObjectID stream_id,
    AudioStreamBasicDescription &format) {
    AudioObjectPropertyAddress address =
        property_address(kAudioStreamPropertyPhysicalFormat);
    UInt32 size = sizeof(format);
    return AudioObjectGetPropertyData(
               stream_id,
               &address,
               0,
               nullptr,
               &size,
               &format) == noErr;
}

bool available_physical_formats(
    AudioObjectID stream_id,
    std::vector<AudioStreamRangedDescription> &formats,
    std::string &error) {
    AudioObjectPropertyAddress address =
        property_address(kAudioStreamPropertyAvailablePhysicalFormats);
    UInt32 size = 0;
    OSStatus status = AudioObjectGetPropertyDataSize(
        stream_id,
        &address,
        0,
        nullptr,
        &size);
    if (status != noErr) {
        error = status_message("Core Audio physical format enumeration", status);
        return false;
    }
    if (size == 0 || size % sizeof(AudioStreamRangedDescription) != 0) {
        formats.clear();
        return true;
    }
    formats.resize(size / sizeof(AudioStreamRangedDescription));
    status = AudioObjectGetPropertyData(
        stream_id,
        &address,
        0,
        nullptr,
        &size,
        formats.data());
    if (status != noErr) {
        error = status_message("Core Audio physical format enumeration", status);
        return false;
    }
    return true;
}

bool physical_format_matches(
    const AudioStreamBasicDescription &current,
    const AudioStreamRangedDescription &candidate) {
    const AudioStreamBasicDescription &format = candidate.mFormat;
    const bool sample_rate_matches =
        current.mSampleRate >= candidate.mSampleRateRange.mMinimum - 0.5 &&
        current.mSampleRate <= candidate.mSampleRateRange.mMaximum + 0.5;
    return current.mFormatID == format.mFormatID &&
        current.mFormatFlags == format.mFormatFlags &&
        current.mChannelsPerFrame == format.mChannelsPerFrame &&
        current.mBitsPerChannel == format.mBitsPerChannel &&
        sample_rate_matches;
}

bool current_process_object(AudioObjectID &process_id, std::string &error) {
    pid_t pid = getpid();
    AudioObjectPropertyAddress address =
        property_address(kAudioHardwarePropertyTranslatePIDToProcessObject);
    UInt32 size = sizeof(process_id);
    OSStatus status = AudioObjectGetPropertyData(
        kAudioObjectSystemObject,
        &address,
        sizeof(pid),
        &pid,
        &size,
        &process_id);
    if (status != noErr || process_id == kAudioObjectUnknown) {
        error = status == noErr
            ? "Core Audio could not resolve this application process"
            : status_message("Process object lookup", status);
        return false;
    }
    return true;
}

uint32_t frames_in_buffer_list(
    const AudioBufferList *buffers,
    uint32_t fallback_channels,
    uint32_t first_channel,
    uint32_t channel_count) {
    if (buffers == nullptr || buffers->mNumberBuffers == 0) {
        return 0;
    }
    uint32_t frames = UINT32_MAX;
    uint32_t channel_offset = 0;
    uint32_t last_channel = first_channel + channel_count;
    for (UInt32 index = 0; index < buffers->mNumberBuffers; ++index) {
        const AudioBuffer &buffer = buffers->mBuffers[index];
        uint32_t channels = std::max<uint32_t>(
            1,
            buffer.mNumberChannels == 0 ? fallback_channels : buffer.mNumberChannels);
        uint32_t buffer_last_channel = channel_offset + channels;
        if (channel_offset < last_channel && buffer_last_channel > first_channel) {
            uint32_t buffer_frames =
                buffer.mDataByteSize / (sizeof(float) * channels);
            frames = std::min(frames, buffer_frames);
        }
        channel_offset = buffer_last_channel;
    }
    return frames == UINT32_MAX ? 0 : frames;
}

uint32_t channel_count_in_buffer_list(
    const AudioBufferList *buffers,
    uint32_t fallback_channels) {
    if (buffers == nullptr) {
        return 0;
    }
    uint32_t channels = 0;
    for (UInt32 index = 0; index < buffers->mNumberBuffers; ++index) {
        const AudioBuffer &buffer = buffers->mBuffers[index];
        channels += std::max<uint32_t>(
            1,
            buffer.mNumberChannels == 0 ? fallback_channels : buffer.mNumberChannels);
    }
    return channels;
}

float read_sample(
    const AudioBufferList *buffers,
    uint32_t frame,
    uint32_t channel) {
    if (buffers == nullptr) {
        return 0.0f;
    }
    uint32_t channel_offset = 0;
    for (UInt32 index = 0; index < buffers->mNumberBuffers; ++index) {
        const AudioBuffer &buffer = buffers->mBuffers[index];
        uint32_t buffer_channels = std::max<uint32_t>(1, buffer.mNumberChannels);
        if (channel < channel_offset + buffer_channels) {
            if (buffer.mData == nullptr) {
                return 0.0f;
            }
            auto *samples = static_cast<const float *>(buffer.mData);
            return samples[frame * buffer_channels + channel - channel_offset];
        }
        channel_offset += buffer_channels;
    }
    return 0.0f;
}

void write_sample(
    AudioBufferList *buffers,
    uint32_t frame,
    uint32_t channel,
    float sample) {
    if (buffers == nullptr) {
        return;
    }
    uint32_t channel_offset = 0;
    for (UInt32 index = 0; index < buffers->mNumberBuffers; ++index) {
        AudioBuffer &buffer = buffers->mBuffers[index];
        uint32_t buffer_channels = std::max<uint32_t>(1, buffer.mNumberChannels);
        if (channel < channel_offset + buffer_channels) {
            if (buffer.mData != nullptr) {
                auto *samples = static_cast<float *>(buffer.mData);
                samples[frame * buffer_channels + channel - channel_offset] = sample;
            }
            return;
        }
        channel_offset += buffer_channels;
    }
}

void ring_write(
    SMProcessTapHandle *handle,
    const float *samples,
    uint32_t frames) {
    uint64_t write = handle->ring_write_frame.load(std::memory_order_relaxed);
    uint64_t read = handle->ring_read_frame.load(std::memory_order_acquire);
    uint64_t used = std::min<uint64_t>(write - read, kRingCapacityFrames);
    uint32_t writable = static_cast<uint32_t>(
        std::min<uint64_t>(frames, kRingCapacityFrames - used));
    for (uint32_t frame = 0; frame < writable; ++frame) {
        uint64_t ring_frame = (write + frame) % kRingCapacityFrames;
        for (uint32_t channel = 0; channel < handle->channels; ++channel) {
            handle->ring[ring_frame * handle->channels + channel] =
                samples[static_cast<size_t>(frame) * handle->channels + channel];
        }
    }
    handle->ring_write_frame.store(write + writable, std::memory_order_release);
}

OSStatus render_output(
    void *client_data,
    AudioUnitRenderActionFlags *,
    const AudioTimeStamp *,
    UInt32,
    UInt32 frames,
    AudioBufferList *output) {
    auto *handle = static_cast<SMProcessTapHandle *>(client_data);
    if (handle == nullptr || output == nullptr || handle->channels == 0) {
        return noErr;
    }
    uint64_t read = handle->ring_read_frame.load(std::memory_order_relaxed);
    uint64_t write = handle->ring_write_frame.load(std::memory_order_acquire);
    uint32_t readable = static_cast<uint32_t>(
        std::min<uint64_t>(frames, std::min<uint64_t>(write - read, kRingCapacityFrames)));
    for (uint32_t frame = 0; frame < frames; ++frame) {
        for (uint32_t channel = 0; channel < handle->channels; ++channel) {
            float sample = 0.0f;
            if (frame < readable) {
                uint64_t ring_frame = (read + frame) % kRingCapacityFrames;
                sample = handle->ring[ring_frame * handle->channels + channel];
            }
            write_sample(output, frame, channel, sample);
        }
    }
    handle->ring_read_frame.store(read + readable, std::memory_order_release);
    return noErr;
}

OSStatus process_audio(
    AudioObjectID,
    const AudioTimeStamp *,
    const AudioBufferList *input,
    const AudioTimeStamp *,
    AudioBufferList *,
    const AudioTimeStamp *,
    void *client_data) {
    auto *handle = static_cast<SMProcessTapHandle *>(client_data);
    if (handle == nullptr || input == nullptr || handle->channels == 0) {
        return noErr;
    }
    uint32_t available_channels =
        channel_count_in_buffer_list(input, handle->channels);
    uint32_t first_tap_channel = available_channels > handle->channels
        ? available_channels - handle->channels
        : 0;
    uint32_t frames = frames_in_buffer_list(
        input,
        handle->channels,
        first_tap_channel,
        handle->channels);
    handle->input_buffer_count.store(
        input->mNumberBuffers,
        std::memory_order_relaxed);
    handle->input_channel_count.store(
        available_channels,
        std::memory_order_relaxed);
    handle->selected_first_channel.store(
        first_tap_channel,
        std::memory_order_relaxed);
    handle->input_frames.store(frames, std::memory_order_relaxed);
    uint32_t diagnostic_callbacks =
        handle->diagnostic_callbacks_remaining.load(std::memory_order_relaxed);
    if (diagnostic_callbacks > 0) {
        handle->diagnostic_callbacks_remaining.store(
            diagnostic_callbacks - 1,
            std::memory_order_relaxed);
        for (uint32_t index = 0;
             index < std::min<uint32_t>(input->mNumberBuffers, kDebugBufferCount);
             ++index) {
            const AudioBuffer &buffer = input->mBuffers[index];
            SMBufferDebugStats &stats = handle->buffer_stats[index];
            stats.channels.store(buffer.mNumberChannels, std::memory_order_relaxed);
            stats.bytes.store(buffer.mDataByteSize, std::memory_order_relaxed);
            float peak = 0.0f;
            if (buffer.mData != nullptr) {
                auto *samples = static_cast<const float *>(buffer.mData);
                uint32_t sample_count = buffer.mDataByteSize / sizeof(float);
                for (uint32_t sample = 0; sample < sample_count; ++sample) {
                    if (std::isfinite(samples[sample])) {
                        peak = std::max(peak, std::abs(samples[sample]));
                    }
                }
            }
            update_peak_bits(stats.peak_bits, peak);
        }
    }
    for (uint32_t offset = 0; offset < frames; offset += kMaximumFramesPerCallback) {
        uint32_t chunk_frames = std::min(
            kMaximumFramesPerCallback,
            frames - offset);
        for (uint32_t frame = 0; frame < chunk_frames; ++frame) {
            for (uint32_t channel = 0; channel < handle->channels; ++channel) {
                size_t index = static_cast<size_t>(frame) * handle->channels + channel;
                handle->input_scratch[index] =
                    read_sample(
                        input,
                        offset + frame,
                        first_tap_channel + channel);
                handle->output_scratch[index] = 0.0f;
            }
        }
        if (handle->callback != nullptr) {
            handle->callback(
                handle->processor_context,
                handle->input_scratch.data(),
                handle->output_scratch.data(),
                chunk_frames,
                handle->channels);
        } else {
            std::copy_n(
                handle->input_scratch.data(),
                static_cast<size_t>(chunk_frames) * handle->channels,
                handle->output_scratch.data());
        }
        if (handle->replay_pcm_output) {
            ring_write(handle, handle->output_scratch.data(), chunk_frames);
        }
    }
    handle->callback_count.fetch_add(1, std::memory_order_relaxed);
    return noErr;
}

bool start_output_unit(
    SMProcessTapHandle *handle,
    AudioObjectID output_device,
    std::string &error) {
    AudioComponentDescription description = {
        kAudioUnitType_Output,
        kAudioUnitSubType_HALOutput,
        kAudioUnitManufacturer_Apple,
        0,
        0,
    };
    AudioComponent component = AudioComponentFindNext(nullptr, &description);
    if (component == nullptr) {
        error = "Core Audio AUHAL component is unavailable";
        return false;
    }
    OSStatus status = AudioComponentInstanceNew(component, &handle->output_unit);
    if (status != noErr) {
        error = status_message("AUHAL creation", status);
        return false;
    }
    UInt32 enabled = 1;
    status = AudioUnitSetProperty(
        handle->output_unit,
        kAudioOutputUnitProperty_EnableIO,
        kAudioUnitScope_Output,
        0,
        &enabled,
        sizeof(enabled));
    if (status != noErr) {
        error = status_message("AUHAL output enable", status);
        return false;
    }
    UInt32 disabled = 0;
    status = AudioUnitSetProperty(
        handle->output_unit,
        kAudioOutputUnitProperty_EnableIO,
        kAudioUnitScope_Input,
        1,
        &disabled,
        sizeof(disabled));
    if (status != noErr) {
        error = status_message("AUHAL input disable", status);
        return false;
    }
    status = AudioUnitSetProperty(
        handle->output_unit,
        kAudioOutputUnitProperty_CurrentDevice,
        kAudioUnitScope_Global,
        0,
        &output_device,
        sizeof(output_device));
    if (status != noErr) {
        error = status_message("AUHAL output device selection", status);
        return false;
    }
    AudioStreamBasicDescription format = {};
    format.mSampleRate = handle->sample_rate;
    format.mFormatID = kAudioFormatLinearPCM;
    format.mFormatFlags =
        kAudioFormatFlagIsFloat |
        kAudioFormatFlagIsPacked |
        kAudioFormatFlagsNativeEndian;
    format.mBytesPerPacket = sizeof(float) * handle->channels;
    format.mFramesPerPacket = 1;
    format.mBytesPerFrame = sizeof(float) * handle->channels;
    format.mChannelsPerFrame = handle->channels;
    format.mBitsPerChannel = 32;
    status = AudioUnitSetProperty(
        handle->output_unit,
        kAudioUnitProperty_StreamFormat,
        kAudioUnitScope_Input,
        0,
        &format,
        sizeof(format));
    if (status != noErr) {
        error = status_message("AUHAL stream format", status);
        return false;
    }
    AURenderCallbackStruct render_callback = {
        render_output,
        handle,
    };
    status = AudioUnitSetProperty(
        handle->output_unit,
        kAudioUnitProperty_SetRenderCallback,
        kAudioUnitScope_Input,
        0,
        &render_callback,
        sizeof(render_callback));
    if (status != noErr) {
        error = status_message("AUHAL render callback", status);
        return false;
    }
    status = AudioUnitInitialize(handle->output_unit);
    if (status != noErr) {
        error = status_message("AUHAL initialization", status);
        return false;
    }
    status = AudioOutputUnitStart(handle->output_unit);
    if (status != noErr) {
        error = status_message("AUHAL start", status);
        return false;
    }
    return true;
}

bool create_tap_aggregate(
    SMProcessTapHandle *handle,
    NSString *tap_uid,
    NSString *output_uid,
    bool use_output_clock,
    std::string &error) {
    NSString *aggregate_uid = [NSString stringWithFormat:
        @"com.tuningexpert.process-tap.%@",
        [NSUUID UUID].UUIDString];
    NSDictionary *subtap = @{
        @kAudioSubTapUIDKey: tap_uid,
        @kAudioSubTapDriftCompensationKey: @YES,
    };
    NSMutableDictionary *description = [@{
        @kAudioAggregateDeviceNameKey: @"SoundMixer System Correction",
        @kAudioAggregateDeviceUIDKey: aggregate_uid,
        @kAudioAggregateDeviceTapListKey: @[subtap],
        @kAudioAggregateDeviceIsPrivateKey: @YES,
        @kAudioAggregateDeviceTapAutoStartKey: @YES,
    } mutableCopy];
    if (use_output_clock) {
        handle->uses_output_clock.store(1, std::memory_order_relaxed);
        description[@kAudioAggregateDeviceMainSubDeviceKey] = output_uid;
        description[@kAudioAggregateDeviceIsStackedKey] = @NO;
        description[@kAudioAggregateDeviceSubDeviceListKey] = @[
            @{
                @kAudioSubDeviceUIDKey: output_uid,
                @kAudioSubDeviceDriftCompensationKey: @NO,
            },
        ];
    } else {
        handle->uses_output_clock.store(0, std::memory_order_relaxed);
    }
    OSStatus status = AudioHardwareCreateAggregateDevice(
        (__bridge CFDictionaryRef)description,
        &handle->aggregate_id);
    if (status != noErr) {
        error = status_message("Aggregate Device creation", status);
        return false;
    }
    for (uint32_t attempt = 0; attempt < 100; ++attempt) {
        uint32_t input_channels = stream_channel_count(
            handle->aggregate_id,
            kAudioDevicePropertyScopeInput);
        if (input_channels >= handle->channels) {
            return true;
        }
        usleep(20'000);
    }
    error = "Aggregate Device did not expose the Process Tap input stream";
    return false;
}

bool start_tap_io(SMProcessTapHandle *handle, std::string &error) {
    OSStatus status = AudioDeviceCreateIOProcID(
        handle->aggregate_id,
        process_audio,
        handle,
        &handle->io_proc);
    if (status != noErr) {
        error = status_message("Core Audio IOProc creation", status);
        return false;
    }
    status = AudioDeviceStart(handle->aggregate_id, handle->io_proc);
    if (status != noErr) {
        error = status_message("Core Audio Process Tap start", status);
        AudioDeviceDestroyIOProcID(handle->aggregate_id, handle->io_proc);
        handle->io_proc = nullptr;
        return false;
    }
    return true;
}

void stop_tap_io_and_aggregate(SMProcessTapHandle *handle) {
    if (handle->aggregate_id != kAudioObjectUnknown && handle->io_proc != nullptr) {
        AudioDeviceStop(handle->aggregate_id, handle->io_proc);
        AudioDeviceDestroyIOProcID(handle->aggregate_id, handle->io_proc);
        handle->io_proc = nullptr;
    }
    if (handle->aggregate_id != kAudioObjectUnknown) {
        AudioHardwareDestroyAggregateDevice(handle->aggregate_id);
        handle->aggregate_id = kAudioObjectUnknown;
    }
}

void destroy_handle(SMProcessTapHandle *handle) {
    if (handle == nullptr) {
        return;
    }
    stop_tap_io_and_aggregate(handle);
    if (handle->output_unit != nullptr) {
        AudioOutputUnitStop(handle->output_unit);
        AudioUnitUninitialize(handle->output_unit);
        AudioComponentInstanceDispose(handle->output_unit);
        handle->output_unit = nullptr;
    }
    if (handle->tap_id != kAudioObjectUnknown) {
        AudioHardwareDestroyProcessTap(handle->tap_id);
        handle->tap_id = kAudioObjectUnknown;
    }
    delete handle;
}

}  // namespace

extern "C" bool sm_process_tap_available() {
    if (@available(macOS 14.2, *)) {
        return true;
    }
    return false;
}

extern "C" bool sm_process_tap_probe(
    const char *device_name,
    SMDeviceInfo *info,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (info == nullptr) {
            set_error(error, error_size, "Device info output is missing");
            return false;
        }
        std::string message;
        SMDeviceInfo resolved = {};
        if (!resolve_output_device(device_name, resolved, message)) {
            set_error(error, error_size, message);
            return false;
        }
        *info = resolved;
        return true;
    }
}

extern "C" bool sm_encoded_audio_probe(
    const char *device_name,
    SMEncodedFormatInfo *formats,
    size_t format_capacity,
    SMEncodedProbeResult *result,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (result == nullptr || (format_capacity > 0 && formats == nullptr)) {
            set_error(error, error_size, "Encoded format probe output is missing");
            return false;
        }
        *result = {};
        std::string message;
        SMDeviceInfo device = {};
        if (!resolve_output_device(device_name, device, message)) {
            set_error(error, error_size, message);
            return false;
        }
        std::vector<AudioObjectID> streams;
        if (!output_streams(device.device_id, streams, message)) {
            set_error(error, error_size, message);
            return false;
        }

        size_t written = 0;
        size_t total = 0;
        for (AudioObjectID stream_id : streams) {
            AudioStreamBasicDescription current = {};
            const bool has_current = current_physical_format(stream_id, current);
            std::vector<AudioStreamRangedDescription> available;
            if (!available_physical_formats(stream_id, available, message)) {
                set_error(error, error_size, message);
                return false;
            }
            total += available.size();
            for (const AudioStreamRangedDescription &candidate : available) {
                if (written >= format_capacity) {
                    continue;
                }
                const AudioStreamBasicDescription &format = candidate.mFormat;
                SMEncodedFormatInfo &destination = formats[written++];
                destination = {};
                destination.stream_id = stream_id;
                destination.format_id = format.mFormatID;
                destination.format_flags = format.mFormatFlags;
                destination.sample_rate_min = candidate.mSampleRateRange.mMinimum;
                destination.sample_rate_max = candidate.mSampleRateRange.mMaximum;
                destination.bytes_per_packet = format.mBytesPerPacket;
                destination.frames_per_packet = format.mFramesPerPacket;
                destination.bytes_per_frame = format.mBytesPerFrame;
                destination.channels_per_frame = format.mChannelsPerFrame;
                destination.bits_per_channel = format.mBitsPerChannel;
                destination.is_current =
                    has_current && physical_format_matches(current, candidate) ? 1 : 0;
            }
        }

        result->device_id = device.device_id;
        result->stream_count = static_cast<uint32_t>(streams.size());
        result->format_count = static_cast<uint32_t>(written);
        result->total_format_count = static_cast<uint32_t>(total);
        result->truncated = total > written ? 1 : 0;
        std::snprintf(result->name, sizeof(result->name), "%s", device.name);
        return true;
    }
}

extern "C" void *sm_process_tap_start(
    const char *device_name,
    void *processor_context,
    SMProcessCallback callback,
    uint32_t replay_pcm_output,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (!sm_process_tap_available()) {
            set_error(error, error_size, "Core Audio Process Tap requires macOS 14.2 or later");
            return nullptr;
        }
        SMDeviceInfo device = {};
        std::string message;
        if (!resolve_output_device(device_name, device, message)) {
            set_error(error, error_size, message);
            return nullptr;
        }
        std::string device_uid_text;
        if (!read_cf_string(
                device.device_id,
                kAudioDevicePropertyDeviceUID,
                device_uid_text)) {
            set_error(error, error_size, "Unable to read the Core Audio output device UID");
            return nullptr;
        }
        AudioObjectID process_id = kAudioObjectUnknown;
        if (!current_process_object(process_id, message)) {
            set_error(error, error_size, message);
            return nullptr;
        }

        auto *handle = new SMProcessTapHandle();
        handle->processor_context = processor_context;
        handle->callback = callback;
        handle->replay_pcm_output = replay_pcm_output != 0;

        NSString *device_uid = [NSString stringWithUTF8String:device_uid_text.c_str()];
        CATapDescription *tap_description =
            [[CATapDescription alloc]
                initExcludingProcesses:@[@(process_id)]
                andDeviceUID:device_uid
                withStream:0];
        tap_description.name = @"SoundMixer System Correction";
        NSUUID *tap_uuid = [NSUUID UUID];
        tap_description.UUID = tap_uuid;
        tap_description.privateTap = YES;
        tap_description.muteBehavior = CATapMutedWhenTapped;

        OSStatus status =
            AudioHardwareCreateProcessTap(tap_description, &handle->tap_id);
        if (status != noErr) {
            set_error(error, error_size, status_message("Process Tap creation", status));
            destroy_handle(handle);
            return nullptr;
        }
        std::string tap_uid_text;
        if (!read_cf_string_with_retry(
                handle->tap_id,
                kAudioTapPropertyUID,
                tap_uid_text)) {
            set_error(
                error,
                error_size,
                "Core Audio Process Tap UID did not become available");
            destroy_handle(handle);
            return nullptr;
        }
        NSString *tap_uid = [NSString stringWithUTF8String:tap_uid_text.c_str()];

        handle->channels = device.channels;
        handle->sample_rate = device.sample_rate;
        handle->input_scratch.resize(
            static_cast<size_t>(kMaximumFramesPerCallback) * handle->channels);
        handle->output_scratch.resize(
            static_cast<size_t>(kMaximumFramesPerCallback) * handle->channels);
        if (handle->replay_pcm_output) {
            handle->ring.resize(
                static_cast<size_t>(kRingCapacityFrames) * handle->channels);
        }
        // macOS 14/15 need a physical output clock; macOS 26 supports tap-only aggregates.
        bool use_output_clock = true;
        if (@available(macOS 26.0, *)) {
            use_output_clock = false;
        }
        if (!create_tap_aggregate(
                handle,
                tap_uid,
                device_uid,
                use_output_clock,
                message)) {
            stop_tap_io_and_aggregate(handle);
            if (use_output_clock ||
                !create_tap_aggregate(
                    handle,
                    tap_uid,
                    device_uid,
                    true,
                    message)) {
                set_error(error, error_size, message);
                destroy_handle(handle);
                return nullptr;
            }
        }
        if (!start_tap_io(handle, message)) {
            set_error(error, error_size, message);
            destroy_handle(handle);
            return nullptr;
        }
        if (handle->replay_pcm_output &&
            !start_output_unit(handle, device.device_id, message)) {
            set_error(error, error_size, message);
            destroy_handle(handle);
            return nullptr;
        }
        return handle;
    }
}

extern "C" void sm_process_tap_stop(void *opaque_handle) {
    @autoreleasepool {
        destroy_handle(static_cast<SMProcessTapHandle *>(opaque_handle));
    }
}

extern "C" uint64_t sm_process_tap_callback_count(void *opaque_handle) {
    auto *handle = static_cast<SMProcessTapHandle *>(opaque_handle);
    return handle == nullptr
        ? 0
        : handle->callback_count.load(std::memory_order_relaxed);
}

extern "C" bool sm_process_tap_debug_summary(
    void *opaque_handle,
    char *summary,
    size_t summary_size) {
    auto *handle = static_cast<SMProcessTapHandle *>(opaque_handle);
    if (handle == nullptr || summary == nullptr || summary_size == 0) {
        return false;
    }
    float peaks[kDebugBufferCount] = {};
    for (uint32_t index = 0; index < kDebugBufferCount; ++index) {
        uint32_t bits =
            handle->buffer_stats[index].peak_bits.load(std::memory_order_relaxed);
        std::memcpy(&peaks[index], &bits, sizeof(bits));
    }
    std::snprintf(
        summary,
        summary_size,
        "clock=%u buffers=%u channels=%u first=%u frames=%u "
        "b0=%u/%u/%.6f b1=%u/%u/%.6f b2=%u/%u/%.6f b3=%u/%u/%.6f",
        handle->uses_output_clock.load(std::memory_order_relaxed),
        handle->input_buffer_count.load(std::memory_order_relaxed),
        handle->input_channel_count.load(std::memory_order_relaxed),
        handle->selected_first_channel.load(std::memory_order_relaxed),
        handle->input_frames.load(std::memory_order_relaxed),
        handle->buffer_stats[0].channels.load(std::memory_order_relaxed),
        handle->buffer_stats[0].bytes.load(std::memory_order_relaxed),
        peaks[0],
        handle->buffer_stats[1].channels.load(std::memory_order_relaxed),
        handle->buffer_stats[1].bytes.load(std::memory_order_relaxed),
        peaks[1],
        handle->buffer_stats[2].channels.load(std::memory_order_relaxed),
        handle->buffer_stats[2].bytes.load(std::memory_order_relaxed),
        peaks[2],
        handle->buffer_stats[3].channels.load(std::memory_order_relaxed),
        handle->buffer_stats[3].bytes.load(std::memory_order_relaxed),
        peaks[3]);
    return true;
}
