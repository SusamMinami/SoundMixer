#import <CoreAudio/AudioHardware.h>
#import <AudioToolbox/AudioToolbox.h>
#import <Foundation/Foundation.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cctype>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <unistd.h>
#include <vector>

extern "C" {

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

struct SMEncodedPlaybackReport {
    uint32_t device_id;
    uint32_t stream_id;
    uint64_t callbacks;
    uint64_t requested_bytes;
    uint64_t bytes_written;
    uint32_t actual_duration_ms;
    uint32_t started;
    uint32_t format_restored;
    uint32_t hog_released;
};

typedef bool (*SMEncodedCarrierProvider)(
    void *context,
    uint8_t *destination,
    size_t destination_size);

struct SMEncodedStreamReport {
    uint64_t callbacks;
    uint64_t bytes_written;
    uint64_t provider_failures;
    uint32_t callback_error;
    uint32_t started;
    uint32_t format_restored;
    uint32_t hog_released;
};

bool sm_encoded_audio_play_fixture(
    const char *device_name,
    const SMEncodedFormatInfo *target_format,
    const uint8_t *carrier,
    size_t carrier_size,
    SMEncodedPlaybackReport *report,
    char *error,
    size_t error_size);
bool sm_encoded_audio_restore_format(
    const char *device_name,
    const SMEncodedFormatInfo *format,
    char *error,
    size_t error_size);
void *sm_encoded_audio_start_stream(
    const char *device_name,
    const SMEncodedFormatInfo *target_format,
    void *provider_context,
    SMEncodedCarrierProvider provider,
    char *error,
    size_t error_size);
bool sm_encoded_audio_stream_status(
    void *opaque_handle,
    SMEncodedStreamReport *report);
bool sm_encoded_audio_stop_stream(
    void *opaque_handle,
    SMEncodedStreamReport *report,
    char *error,
    size_t error_size);

}

namespace {

constexpr uint32_t kFormatChangeAttempts = 200;
constexpr useconds_t kFormatChangePollMicroseconds = 10'000;
constexpr useconds_t kPlaybackPollMicroseconds = 2'000;
constexpr uint32_t kPlaybackTimeoutMarginMilliseconds = 3'000;

struct EncodedPlaybackContext {
    std::vector<uint8_t> carrier;
    size_t stream_index = 0;
    std::atomic<uint64_t> offset{0};
    std::atomic<uint64_t> callbacks{0};
    std::atomic<uint32_t> callback_error{0};
};

struct EncodedStreamContext {
    AudioObjectID device_id = kAudioObjectUnknown;
    AudioObjectID stream_id = kAudioObjectUnknown;
    size_t stream_index = 0;
    AudioDeviceIOProcID io_proc = nullptr;
    AudioStreamBasicDescription original = {};
    bool hog_acquired = false;
    bool format_changed = false;
    bool io_started = false;
    void *provider_context = nullptr;
    SMEncodedCarrierProvider provider = nullptr;
    std::atomic<uint64_t> callbacks{0};
    std::atomic<uint64_t> bytes_written{0};
    std::atomic<uint64_t> provider_failures{0};
    std::atomic<uint32_t> callback_error{0};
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
        printable = printable &&
            std::isprint(static_cast<unsigned char>(code[index]));
    }
    char message[192] = {};
    if (printable) {
        std::snprintf(
            message,
            sizeof(message),
            "%s failed: '%s' (%d)",
            operation,
            code,
            status);
    } else {
        std::snprintf(
            message,
            sizeof(message),
            "%s failed: %d",
            operation,
            status);
    }
    return message;
}

void append_error(std::string &message, const std::string &additional) {
    if (additional.empty()) {
        return;
    }
    if (!message.empty()) {
        message += "; ";
    }
    message += additional;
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

uint32_t output_channel_count(AudioObjectID device_id) {
    AudioObjectPropertyAddress address = property_address(
        kAudioDevicePropertyStreamConfiguration,
        kAudioDevicePropertyScopeOutput);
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

bool resolve_output_device(
    const char *requested_name,
    AudioObjectID &device_id,
    std::string &error) {
    if (requested_name == nullptr || requested_name[0] == '\0') {
        error = "An explicit Core Audio output device is required";
        return false;
    }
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
    for (AudioObjectID candidate : devices) {
        std::string name;
        if (output_channel_count(candidate) == 0 ||
            !read_cf_string(candidate, kAudioObjectPropertyName, name)) {
            continue;
        }
        if (name == requested_name) {
            device_id = candidate;
            return true;
        }
    }
    error = std::string("Core Audio output device not found: ") + requested_name;
    return false;
}

bool read_output_streams(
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
        error = status_message("Output stream enumeration", status);
        return false;
    }
    if (size == 0 || size % sizeof(AudioObjectID) != 0) {
        error = "The selected device exposes no output streams";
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
        error = status_message("Output stream enumeration", status);
        return false;
    }
    return true;
}

AudioStreamBasicDescription asbd_from_native(
    const SMEncodedFormatInfo &format) {
    AudioStreamBasicDescription asbd = {};
    asbd.mSampleRate = format.sample_rate_min;
    asbd.mFormatID = format.format_id;
    asbd.mFormatFlags = format.format_flags;
    asbd.mBytesPerPacket = format.bytes_per_packet;
    asbd.mFramesPerPacket = format.frames_per_packet;
    asbd.mBytesPerFrame = format.bytes_per_frame;
    asbd.mChannelsPerFrame = format.channels_per_frame;
    asbd.mBitsPerChannel = format.bits_per_channel;
    return asbd;
}

bool format_matches(
    const AudioStreamBasicDescription &left,
    const AudioStreamBasicDescription &right) {
    return left.mFormatID == right.mFormatID &&
        left.mFormatFlags == right.mFormatFlags &&
        std::abs(left.mSampleRate - right.mSampleRate) < 0.5 &&
        left.mBytesPerPacket == right.mBytesPerPacket &&
        left.mFramesPerPacket == right.mFramesPerPacket &&
        left.mBytesPerFrame == right.mBytesPerFrame &&
        left.mChannelsPerFrame == right.mChannelsPerFrame &&
        left.mBitsPerChannel == right.mBitsPerChannel;
}

bool read_stream_format(
    AudioObjectID stream_id,
    AudioObjectPropertySelector selector,
    AudioStreamBasicDescription &format,
    std::string &error) {
    AudioObjectPropertyAddress address = property_address(selector);
    UInt32 size = sizeof(format);
    OSStatus status = AudioObjectGetPropertyData(
        stream_id,
        &address,
        0,
        nullptr,
        &size,
        &format);
    if (status != noErr) {
        error = status_message("Stream format read", status);
        return false;
    }
    return true;
}

bool target_format_is_available(
    AudioObjectID stream_id,
    const AudioStreamBasicDescription &target,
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
        error = status_message("Physical format enumeration", status);
        return false;
    }
    std::vector<AudioStreamRangedDescription> formats(
        size / sizeof(AudioStreamRangedDescription));
    status = AudioObjectGetPropertyData(
        stream_id,
        &address,
        0,
        nullptr,
        &size,
        formats.data());
    if (status != noErr) {
        error = status_message("Physical format enumeration", status);
        return false;
    }
    for (const AudioStreamRangedDescription &candidate : formats) {
        AudioStreamBasicDescription concrete = candidate.mFormat;
        concrete.mSampleRate = target.mSampleRate;
        if (target.mSampleRate >= candidate.mSampleRateRange.mMinimum - 0.5 &&
            target.mSampleRate <= candidate.mSampleRateRange.mMaximum + 0.5 &&
            format_matches(concrete, target)) {
            return true;
        }
    }
    error = "Requested encoded physical format is no longer advertised";
    return false;
}

bool set_stream_format(
    AudioObjectID stream_id,
    const AudioStreamBasicDescription &target,
    std::string &error) {
    AudioObjectPropertyAddress address =
        property_address(kAudioStreamPropertyPhysicalFormat);
    Boolean settable = false;
    OSStatus status =
        AudioObjectIsPropertySettable(stream_id, &address, &settable);
    if (status != noErr || !settable) {
        error = status == noErr
            ? "The stream physical format is not settable"
            : status_message("Physical format settable check", status);
        return false;
    }
    UInt32 size = sizeof(target);
    status = AudioObjectSetPropertyData(
        stream_id,
        &address,
        0,
        nullptr,
        size,
        &target);
    if (status != noErr) {
        error = status_message("Physical format switch", status);
        return false;
    }
    for (uint32_t attempt = 0; attempt < kFormatChangeAttempts; ++attempt) {
        AudioStreamBasicDescription actual = {};
        std::string read_error;
        if (read_stream_format(
                stream_id,
                kAudioStreamPropertyPhysicalFormat,
                actual,
                read_error) &&
            format_matches(actual, target)) {
            return true;
        }
        usleep(kFormatChangePollMicroseconds);
    }
    error = "Timed out waiting for the physical format switch";
    return false;
}

bool device_is_alive(AudioObjectID device_id, std::string &error) {
    AudioObjectPropertyAddress address =
        property_address(kAudioDevicePropertyDeviceIsAlive);
    UInt32 alive = 0;
    UInt32 size = sizeof(alive);
    OSStatus status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        &alive);
    if (status != noErr) {
        error = status_message("Device alive check", status);
        return false;
    }
    if (alive == 0) {
        error = "The selected HDMI output is not alive";
        return false;
    }
    return true;
}

bool acquire_hog_mode(
    AudioObjectID device_id,
    bool &acquired,
    std::string &error) {
    AudioObjectPropertyAddress address =
        property_address(kAudioDevicePropertyHogMode);
    pid_t owner = -1;
    UInt32 size = sizeof(owner);
    OSStatus status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        &owner);
    if (status != noErr) {
        error = status_message("Hog mode owner read", status);
        return false;
    }
    if (owner != -1) {
        error = owner == getpid()
            ? "This process already owns HDMI hog mode"
            : "Another process currently owns HDMI hog mode";
        return false;
    }
    pid_t request = getpid();
    status = AudioObjectSetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        sizeof(request),
        &request);
    if (status != noErr) {
        error = status_message("Hog mode acquisition", status);
        return false;
    }
    owner = -1;
    size = sizeof(owner);
    status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        &owner);
    if (status != noErr || owner != getpid()) {
        error = status == noErr
            ? "Core Audio did not grant HDMI hog mode"
            : status_message("Hog mode verification", status);
        return false;
    }
    acquired = true;
    return true;
}

bool release_hog_mode(
    AudioObjectID device_id,
    bool acquired,
    std::string &error) {
    if (!acquired) {
        return true;
    }
    AudioObjectPropertyAddress address =
        property_address(kAudioDevicePropertyHogMode);
    pid_t owner = -1;
    UInt32 size = sizeof(owner);
    OSStatus status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        &owner);
    if (status != noErr) {
        error = status_message("Hog mode owner read during release", status);
        return false;
    }
    if (owner == getpid()) {
        pid_t request = getpid();
        status = AudioObjectSetPropertyData(
            device_id,
            &address,
            0,
            nullptr,
            sizeof(request),
            &request);
        if (status != noErr) {
            error = status_message("Hog mode release", status);
            return false;
        }
    }
    owner = -2;
    size = sizeof(owner);
    status = AudioObjectGetPropertyData(
        device_id,
        &address,
        0,
        nullptr,
        &size,
        &owner);
    if (status != noErr || owner != -1) {
        error = status == noErr
            ? "Core Audio did not release HDMI hog mode"
            : status_message("Hog mode release verification", status);
        return false;
    }
    return true;
}

bool virtual_format_accepts_carrier(
    const AudioStreamBasicDescription &format) {
    const bool compressed =
        format.mFormatID == kAudioFormat60958AC3 ||
        format.mFormatID == kAudioFormatAC3;
    const bool bit_exact_linear_pcm =
        format.mFormatID == kAudioFormatLinearPCM &&
        (format.mFormatFlags & kAudioFormatFlagIsSignedInteger) != 0 &&
        (format.mFormatFlags & kAudioFormatFlagIsPacked) != 0 &&
        (format.mFormatFlags & kAudioFormatFlagIsBigEndian) == 0 &&
        (format.mFormatFlags & kAudioFormatFlagIsFloat) == 0;
    return (compressed || bit_exact_linear_pcm) &&
        format.mBytesPerFrame == 4 &&
        format.mChannelsPerFrame == 2 &&
        format.mBitsPerChannel == 16;
}

OSStatus encoded_output_callback(
    AudioObjectID,
    const AudioTimeStamp *,
    const AudioBufferList *,
    const AudioTimeStamp *,
    AudioBufferList *output,
    const AudioTimeStamp *,
    void *context) {
    auto *playback = static_cast<EncodedPlaybackContext *>(context);
    if (playback == nullptr || output == nullptr) {
        return kAudioHardwareUnspecifiedError;
    }
    playback->callbacks.fetch_add(1, std::memory_order_relaxed);
    for (UInt32 index = 0; index < output->mNumberBuffers; ++index) {
        AudioBuffer &buffer = output->mBuffers[index];
        if (buffer.mData != nullptr && buffer.mDataByteSize > 0) {
            std::memset(buffer.mData, 0, buffer.mDataByteSize);
        }
    }
    if (playback->stream_index >= output->mNumberBuffers) {
        playback->callback_error.store(1, std::memory_order_release);
        return kAudioHardwareUnspecifiedError;
    }
    AudioBuffer &buffer = output->mBuffers[playback->stream_index];
    if (buffer.mData == nullptr || buffer.mDataByteSize % 4 != 0) {
        playback->callback_error.store(1, std::memory_order_release);
        return kAudioHardwareUnspecifiedError;
    }
    uint64_t offset = playback->offset.load(std::memory_order_relaxed);
    if (offset >= playback->carrier.size()) {
        return noErr;
    }
    size_t remaining = playback->carrier.size() - static_cast<size_t>(offset);
    size_t copied = std::min<size_t>(remaining, buffer.mDataByteSize);
    std::memcpy(
        buffer.mData,
        playback->carrier.data() + static_cast<size_t>(offset),
        copied);
    playback->offset.store(offset + copied, std::memory_order_release);
    return noErr;
}

OSStatus encoded_stream_output_callback(
    AudioObjectID,
    const AudioTimeStamp *,
    const AudioBufferList *,
    const AudioTimeStamp *,
    AudioBufferList *output,
    const AudioTimeStamp *,
    void *context) {
    auto *stream = static_cast<EncodedStreamContext *>(context);
    if (stream == nullptr || output == nullptr) {
        return kAudioHardwareUnspecifiedError;
    }
    stream->callbacks.fetch_add(1, std::memory_order_relaxed);
    for (UInt32 index = 0; index < output->mNumberBuffers; ++index) {
        AudioBuffer &buffer = output->mBuffers[index];
        if (buffer.mData != nullptr && buffer.mDataByteSize > 0) {
            std::memset(buffer.mData, 0, buffer.mDataByteSize);
        }
    }
    if (stream->stream_index >= output->mNumberBuffers) {
        stream->callback_error.store(1, std::memory_order_release);
        return kAudioHardwareUnspecifiedError;
    }
    AudioBuffer &buffer = output->mBuffers[stream->stream_index];
    if (buffer.mData == nullptr || buffer.mDataByteSize == 0 ||
        buffer.mDataByteSize % 4 != 0 || stream->provider == nullptr) {
        stream->callback_error.store(1, std::memory_order_release);
        return kAudioHardwareUnspecifiedError;
    }
    bool filled = stream->provider(
        stream->provider_context,
        static_cast<uint8_t *>(buffer.mData),
        buffer.mDataByteSize);
    if (!filled) {
        std::memset(buffer.mData, 0, buffer.mDataByteSize);
        stream->provider_failures.fetch_add(1, std::memory_order_relaxed);
        stream->callback_error.store(1, std::memory_order_release);
        return kAudioHardwareUnspecifiedError;
    }
    stream->bytes_written.fetch_add(
        buffer.mDataByteSize,
        std::memory_order_relaxed);
    return noErr;
}

void fill_stream_report(
    const EncodedStreamContext *stream,
    SMEncodedStreamReport *report) {
    if (stream == nullptr || report == nullptr) {
        return;
    }
    report->callbacks = stream->callbacks.load(std::memory_order_acquire);
    report->bytes_written =
        stream->bytes_written.load(std::memory_order_acquire);
    report->provider_failures =
        stream->provider_failures.load(std::memory_order_acquire);
    report->callback_error =
        stream->callback_error.load(std::memory_order_acquire);
    report->started = stream->io_started ? 1 : 0;
}

bool cleanup_encoded_stream(
    EncodedStreamContext *stream,
    SMEncodedStreamReport *report,
    std::string &message) {
    if (stream == nullptr) {
        append_error(message, "Encoded stream handle is missing");
        return false;
    }
    fill_stream_report(stream, report);
    if (stream->io_started) {
        OSStatus status = AudioDeviceStop(stream->device_id, stream->io_proc);
        if (status != noErr) {
            append_error(message, status_message("Encoded stream stop", status));
        }
        stream->io_started = false;
    }
    if (stream->io_proc != nullptr) {
        OSStatus status =
            AudioDeviceDestroyIOProcID(stream->device_id, stream->io_proc);
        if (status != noErr) {
            append_error(
                message,
                status_message("Encoded stream IOProc destruction", status));
        }
        stream->io_proc = nullptr;
    }
    if (stream->format_changed) {
        std::string restore_error;
        if (set_stream_format(
                stream->stream_id,
                stream->original,
                restore_error)) {
            if (report != nullptr) {
                report->format_restored = 1;
            }
        } else {
            append_error(message, "PCM restore: " + restore_error);
        }
        stream->format_changed = false;
    }
    std::string hog_error;
    if (release_hog_mode(
            stream->device_id,
            stream->hog_acquired,
            hog_error)) {
        if (report != nullptr) {
            report->hog_released = 1;
        }
    } else {
        append_error(message, hog_error);
    }
    stream->hog_acquired = false;
    return message.empty();
}

}  // namespace

extern "C" bool sm_output_is_hdmi(const char *name) {
    AudioObjectID device = kAudioObjectUnknown;
    std::string error;
    if (!resolve_output_device(name, device, error)) return false;

    auto address = property_address(kAudioDevicePropertyTransportType);
    UInt32 transport = 0;
    UInt32 size = sizeof(transport);
    return AudioObjectGetPropertyData(device, &address, 0, nullptr, &size, &transport) == noErr
        && transport == kAudioDeviceTransportTypeHDMI;
}

extern "C" void *sm_encoded_audio_start_stream(
    const char *device_name,
    const SMEncodedFormatInfo *target_format,
    void *provider_context,
    SMEncodedCarrierProvider provider,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (target_format == nullptr || provider_context == nullptr ||
            provider == nullptr) {
            set_error(error, error_size, "Encoded stream arguments are invalid");
            return nullptr;
        }
        auto *stream = new EncodedStreamContext();
        stream->provider_context = provider_context;
        stream->provider = provider;
        std::string message;
        if (!resolve_output_device(
                device_name,
                stream->device_id,
                message) ||
            !device_is_alive(stream->device_id, message)) {
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }

        std::vector<AudioObjectID> streams;
        if (!read_output_streams(stream->device_id, streams, message)) {
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        auto selected =
            std::find(streams.begin(), streams.end(), target_format->stream_id);
        if (selected == streams.end()) {
            set_error(
                error,
                error_size,
                "The requested encoded stream no longer belongs to the device");
            delete stream;
            return nullptr;
        }
        stream->stream_index =
            static_cast<size_t>(std::distance(streams.begin(), selected));
        stream->stream_id = *selected;
        AudioStreamBasicDescription target = asbd_from_native(*target_format);
        if (target.mFormatID != kAudioFormat60958AC3 ||
            target.mSampleRate != 48'000.0 ||
            target.mBytesPerFrame != 4 ||
            target.mChannelsPerFrame != 2 ||
            target.mBitsPerChannel != 16 ||
            !target_format_is_available(stream->stream_id, target, message)) {
            if (message.empty()) {
                message =
                    "The requested format is not a 48 kHz IEC 60958 AC-3 carrier";
            }
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }

        if (!acquire_hog_mode(
                stream->device_id,
                stream->hog_acquired,
                message) ||
            !read_stream_format(
                stream->stream_id,
                kAudioStreamPropertyPhysicalFormat,
                stream->original,
                message)) {
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        if (format_matches(stream->original, target)) {
            append_error(
                message,
                "The HDMI stream was already in encoded mode before streaming");
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        if (!set_stream_format(stream->stream_id, target, message)) {
            std::string restore_error;
            if (!set_stream_format(
                    stream->stream_id,
                    stream->original,
                    restore_error)) {
                append_error(message, "PCM restore: " + restore_error);
            }
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        stream->format_changed = true;

        AudioStreamBasicDescription virtual_format = {};
        if (!read_stream_format(
                stream->stream_id,
                kAudioStreamPropertyVirtualFormat,
                virtual_format,
                message) ||
            !virtual_format_accepts_carrier(virtual_format)) {
            if (message.empty()) {
                message =
                    "The encoded stream virtual format is not bit-exact 16-bit stereo";
            }
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }

        OSStatus status = AudioDeviceCreateIOProcID(
            stream->device_id,
            encoded_stream_output_callback,
            stream,
            &stream->io_proc);
        if (status != noErr) {
            message = status_message("Encoded stream IOProc creation", status);
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        status = AudioDeviceStart(stream->device_id, stream->io_proc);
        if (status != noErr) {
            message = status_message("Encoded stream start", status);
            cleanup_encoded_stream(stream, nullptr, message);
            set_error(error, error_size, message);
            delete stream;
            return nullptr;
        }
        stream->io_started = true;
        return stream;
    }
}

extern "C" bool sm_encoded_audio_stream_status(
    void *opaque_handle,
    SMEncodedStreamReport *report) {
    auto *stream = static_cast<EncodedStreamContext *>(opaque_handle);
    if (stream == nullptr || report == nullptr) {
        return false;
    }
    *report = {};
    fill_stream_report(stream, report);
    return true;
}

extern "C" bool sm_encoded_audio_stop_stream(
    void *opaque_handle,
    SMEncodedStreamReport *report,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        auto *stream = static_cast<EncodedStreamContext *>(opaque_handle);
        if (stream == nullptr || report == nullptr) {
            set_error(error, error_size, "Encoded stream handle or report is missing");
            return false;
        }
        *report = {};
        std::string message;
        bool success = cleanup_encoded_stream(stream, report, message);
        delete stream;
        if (!success) {
            set_error(error, error_size, message);
        }
        return success;
    }
}

extern "C" bool sm_encoded_audio_play_fixture(
    const char *device_name,
    const SMEncodedFormatInfo *target_format,
    const uint8_t *carrier,
    size_t carrier_size,
    SMEncodedPlaybackReport *report,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (target_format == nullptr || carrier == nullptr ||
            carrier_size == 0 || carrier_size % 4 != 0 || report == nullptr) {
            set_error(error, error_size, "Encoded fixture arguments are invalid");
            return false;
        }
        *report = {};
        report->requested_bytes = carrier_size;
        std::string message;
        AudioObjectID device_id = kAudioObjectUnknown;
        if (!resolve_output_device(device_name, device_id, message) ||
            !device_is_alive(device_id, message)) {
            set_error(error, error_size, message);
            return false;
        }
        report->device_id = device_id;

        std::vector<AudioObjectID> streams;
        if (!read_output_streams(device_id, streams, message)) {
            set_error(error, error_size, message);
            return false;
        }
        auto stream = std::find(
            streams.begin(),
            streams.end(),
            target_format->stream_id);
        if (stream == streams.end()) {
            set_error(
                error,
                error_size,
                "The requested encoded stream no longer belongs to the device");
            return false;
        }
        size_t stream_index =
            static_cast<size_t>(std::distance(streams.begin(), stream));
        AudioObjectID stream_id = *stream;
        report->stream_id = stream_id;
        AudioStreamBasicDescription target = asbd_from_native(*target_format);
        if (target.mFormatID != kAudioFormat60958AC3 ||
            target.mSampleRate != 48'000.0 ||
            target.mBytesPerFrame != 4 ||
            target.mChannelsPerFrame != 2 ||
            target.mBitsPerChannel != 16 ||
            !target_format_is_available(stream_id, target, message)) {
            if (message.empty()) {
                message = "The requested format is not a 48 kHz IEC 60958 AC-3 carrier";
            }
            set_error(error, error_size, message);
            return false;
        }

        bool hog_acquired = false;
        bool format_changed = false;
        bool io_started = false;
        AudioDeviceIOProcID io_proc = nullptr;
        AudioStreamBasicDescription original = {};
        EncodedPlaybackContext playback;
        playback.carrier.assign(carrier, carrier + carrier_size);
        playback.stream_index = stream_index;
        auto cleanup = [&]() {
            if (io_started) {
                OSStatus status = AudioDeviceStop(device_id, io_proc);
                if (status != noErr) {
                    append_error(
                        message,
                        status_message("Encoded output stop", status));
                }
                io_started = false;
            }
            if (io_proc != nullptr) {
                OSStatus status =
                    AudioDeviceDestroyIOProcID(device_id, io_proc);
                if (status != noErr) {
                    append_error(
                        message,
                        status_message("Encoded IOProc destruction", status));
                }
                io_proc = nullptr;
            }
            if (format_changed) {
                std::string restore_error;
                if (set_stream_format(stream_id, original, restore_error)) {
                    report->format_restored = 1;
                } else {
                    append_error(message, "PCM restore: " + restore_error);
                }
                format_changed = false;
            }
            std::string hog_error;
            if (release_hog_mode(device_id, hog_acquired, hog_error)) {
                report->hog_released = 1;
            } else {
                append_error(message, hog_error);
            }
            hog_acquired = false;
        };

        if (!acquire_hog_mode(device_id, hog_acquired, message) ||
            !read_stream_format(
                stream_id,
                kAudioStreamPropertyPhysicalFormat,
                original,
                message)) {
            cleanup();
            set_error(error, error_size, message);
            return false;
        }
        if (format_matches(original, target)) {
            append_error(
                message,
                "The HDMI stream was already in encoded mode before the test");
            cleanup();
            set_error(error, error_size, message);
            return false;
        }
        if (!set_stream_format(stream_id, target, message)) {
            std::string restore_error;
            if (!set_stream_format(stream_id, original, restore_error)) {
                append_error(message, "PCM restore: " + restore_error);
            } else {
                report->format_restored = 1;
            }
            cleanup();
            set_error(error, error_size, message);
            return false;
        }
        format_changed = true;

        AudioStreamBasicDescription virtual_format = {};
        if (!read_stream_format(
                stream_id,
                kAudioStreamPropertyVirtualFormat,
                virtual_format,
                message) ||
            !virtual_format_accepts_carrier(virtual_format)) {
            if (message.empty()) {
                message = "The encoded stream virtual format is not bit-exact 16-bit stereo";
            }
            cleanup();
            set_error(error, error_size, message);
            return false;
        }

        OSStatus status = AudioDeviceCreateIOProcID(
            device_id,
            encoded_output_callback,
            &playback,
            &io_proc);
        if (status != noErr) {
            message = status_message("Encoded IOProc creation", status);
            cleanup();
            set_error(error, error_size, message);
            return false;
        }
        auto started_at = std::chrono::steady_clock::now();
        status = AudioDeviceStart(device_id, io_proc);
        if (status != noErr) {
            message = status_message("Encoded output start", status);
            cleanup();
            set_error(error, error_size, message);
            return false;
        }
        io_started = true;
        report->started = 1;

        uint64_t expected_milliseconds =
            carrier_size * 1'000ULL / (48'000ULL * 4ULL);
        auto deadline = started_at + std::chrono::milliseconds(
            expected_milliseconds + kPlaybackTimeoutMarginMilliseconds);
        while (playback.offset.load(std::memory_order_acquire) < carrier_size &&
               playback.callback_error.load(std::memory_order_acquire) == 0 &&
               std::chrono::steady_clock::now() < deadline) {
            usleep(kPlaybackPollMicroseconds);
        }
        auto finished_at = std::chrono::steady_clock::now();
        report->callbacks =
            playback.callbacks.load(std::memory_order_acquire);
        report->bytes_written =
            playback.offset.load(std::memory_order_acquire);
        report->actual_duration_ms = static_cast<uint32_t>(
            std::chrono::duration_cast<std::chrono::milliseconds>(
                finished_at - started_at)
                .count());
        if (playback.callback_error.load(std::memory_order_acquire) != 0) {
            message = "The encoded output callback received an invalid buffer layout";
        } else if (report->bytes_written != carrier_size) {
            message = "Encoded output timed out before the full fixture was written";
        }

        cleanup();
        bool success =
            message.empty() &&
            report->started != 0 &&
            report->bytes_written == carrier_size &&
            report->format_restored != 0 &&
            report->hog_released != 0;
        if (!success) {
            set_error(error, error_size, message);
        }
        return success;
    }
}

extern "C" bool sm_encoded_audio_restore_format(
    const char *device_name,
    const SMEncodedFormatInfo *format,
    char *error,
    size_t error_size) {
    @autoreleasepool {
        if (format == nullptr) {
            set_error(error, error_size, "Recovery format is missing");
            return false;
        }
        std::string message;
        AudioObjectID device_id = kAudioObjectUnknown;
        if (!resolve_output_device(device_name, device_id, message)) {
            set_error(error, error_size, message);
            return false;
        }
        std::vector<AudioObjectID> streams;
        if (!read_output_streams(device_id, streams, message) ||
            std::find(streams.begin(), streams.end(), format->stream_id) ==
                streams.end()) {
            if (message.empty()) {
                message = "Recovery stream no longer belongs to the device";
            }
            set_error(error, error_size, message);
            return false;
        }
        AudioStreamBasicDescription target = asbd_from_native(*format);
        AudioStreamBasicDescription current = {};
        if (!read_stream_format(
                format->stream_id,
                kAudioStreamPropertyPhysicalFormat,
                current,
                message)) {
            set_error(error, error_size, message);
            return false;
        }
        if (format_matches(current, target)) {
            return true;
        }
        bool hog_acquired = false;
        if (!acquire_hog_mode(device_id, hog_acquired, message)) {
            set_error(error, error_size, message);
            return false;
        }
        bool restored =
            set_stream_format(format->stream_id, target, message);
        std::string hog_error;
        if (!release_hog_mode(device_id, hog_acquired, hog_error)) {
            append_error(message, hog_error);
            restored = false;
        }
        if (!restored) {
            set_error(error, error_size, message);
        }
        return restored;
    }
}
