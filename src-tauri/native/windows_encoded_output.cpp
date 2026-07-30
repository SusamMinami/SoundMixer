#define NOMINMAX
#include <Windows.h>
#include <propkeydef.h>
#include <Audioclient.h>
#include <Functiondiscoverykeys_devpkey.h>
#include <Ksmedia.h>
#include <Mmdeviceapi.h>
#include <Propvarutil.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <cstdio>
#include <cstdint>
#include <cstring>
#include <cwctype>
#include <memory>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace {

constexpr uint32_t kCodecAc3 = 0;
constexpr uint32_t kCodecEac3 = 1;
constexpr uint32_t kCodecDts = 2;
constexpr uint32_t kCarrierChannels = 2;
constexpr uint32_t kCarrierBits = 16;
constexpr uint32_t kCarrierBlockAlign = 4;
constexpr REFERENCE_TIME kRequestedBufferDuration = 200000; // 20 ms

using CarrierProvider = bool (*)(void *, uint8_t *, size_t);

struct ProbeReport {
    uint32_t supports_ac3;
    uint32_t supports_eac3;
    uint32_t supports_dts;
    char device_name[256];
};

struct PlaybackReport {
    uint64_t callbacks;
    uint64_t bytes_written;
    uint32_t actual_duration_ms;
    uint32_t started;
    uint32_t format_restored;
    uint32_t hog_released;
};

struct StreamReport {
    uint64_t callbacks;
    uint64_t bytes_written;
    uint64_t provider_failures;
    uint32_t callback_error;
    uint32_t started;
    uint32_t format_restored;
    uint32_t hog_released;
};

template <typename T> void release_com(T *&value) {
    if (value != nullptr) {
        value->Release();
        value = nullptr;
    }
}

void write_error(char *destination, size_t size, const std::string &message) {
    if (destination == nullptr || size == 0) {
        return;
    }
    const size_t count = std::min(size - 1, message.size());
    std::memcpy(destination, message.data(), count);
    destination[count] = '\0';
}

std::string hresult_message(const char *operation, HRESULT result) {
    char system_message[512] = {};
    FormatMessageA(
        FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS, nullptr,
        static_cast<DWORD>(result), 0, system_message,
        static_cast<DWORD>(sizeof(system_message)), nullptr);
    std::string message(operation);
    message += " failed (0x";
    char code[16] = {};
    std::snprintf(code, sizeof(code), "%08lx",
                  static_cast<unsigned long>(result));
    message += code;
    message += ")";
    if (system_message[0] != '\0') {
        message += ": ";
        message += system_message;
    }
    return message;
}

std::wstring utf8_to_wide(const char *value) {
    if (value == nullptr || value[0] == '\0') {
        return {};
    }
    const int length =
        MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value, -1, nullptr, 0);
    if (length <= 1) {
        return {};
    }
    std::wstring output(static_cast<size_t>(length), L'\0');
    MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, value, -1,
                        output.data(), length);
    output.pop_back();
    return output;
}

std::string wide_to_utf8(const wchar_t *value) {
    if (value == nullptr || value[0] == L'\0') {
        return {};
    }
    const int length =
        WideCharToMultiByte(CP_UTF8, 0, value, -1, nullptr, 0, nullptr, nullptr);
    if (length <= 1) {
        return {};
    }
    std::string output(static_cast<size_t>(length), '\0');
    WideCharToMultiByte(CP_UTF8, 0, value, -1, output.data(), length, nullptr,
                        nullptr);
    output.pop_back();
    return output;
}

std::wstring lowercase(std::wstring value) {
    std::transform(value.begin(), value.end(), value.begin(),
                   [](wchar_t character) {
                       return static_cast<wchar_t>(std::towlower(character));
                   });
    return value;
}

bool endpoint_matches(const std::wstring &actual,
                      const std::wstring &requested) {
    if (requested.empty()) {
        return false;
    }
    const std::wstring actual_lower = lowercase(actual);
    const std::wstring requested_lower = lowercase(requested);
    return actual_lower == requested_lower ||
           actual_lower.find(requested_lower) != std::wstring::npos;
}

std::string device_friendly_name(IMMDevice *device) {
    IPropertyStore *properties = nullptr;
    if (FAILED(device->OpenPropertyStore(STGM_READ, &properties))) {
        return {};
    }
    PROPVARIANT value;
    PropVariantInit(&value);
    std::string name;
    if (SUCCEEDED(properties->GetValue(PKEY_Device_FriendlyName, &value)) &&
        value.vt == VT_LPWSTR) {
        name = wide_to_utf8(value.pwszVal);
    }
    PropVariantClear(&value);
    release_com(properties);
    return name;
}

HRESULT find_render_device(const char *requested_id, IMMDevice **result,
                           std::string &friendly_name) {
    *result = nullptr;
    IMMDeviceEnumerator *enumerator = nullptr;
    HRESULT status = CoCreateInstance(
        __uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
        __uuidof(IMMDeviceEnumerator), reinterpret_cast<void **>(&enumerator));
    if (FAILED(status)) {
        return status;
    }

    const std::wstring requested = utf8_to_wide(requested_id);
    if (requested.empty()) {
        status = enumerator->GetDefaultAudioEndpoint(eRender, eMultimedia, result);
        if (SUCCEEDED(status) && *result != nullptr) {
            friendly_name = device_friendly_name(*result);
        }
        release_com(enumerator);
        return status;
    }

    IMMDeviceCollection *devices = nullptr;
    status = enumerator->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &devices);
    if (FAILED(status)) {
        release_com(enumerator);
        return status;
    }
    UINT count = 0;
    devices->GetCount(&count);
    status = E_NOTFOUND;
    for (UINT index = 0; index < count; ++index) {
        IMMDevice *device = nullptr;
        if (FAILED(devices->Item(index, &device)) || device == nullptr) {
            continue;
        }
        LPWSTR endpoint_id = nullptr;
        const HRESULT id_status = device->GetId(&endpoint_id);
        const bool matches =
            SUCCEEDED(id_status) && endpoint_matches(endpoint_id, requested);
        CoTaskMemFree(endpoint_id);
        if (matches) {
            *result = device;
            friendly_name = device_friendly_name(device);
            status = S_OK;
            break;
        }
        release_com(device);
    }
    release_com(devices);
    release_com(enumerator);
    return status;
}

GUID wave_subtype(WORD format_tag) {
    return GUID{format_tag,
                0x0000,
                0x0010,
                {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
}

GUID eac3_subtype() {
    return GUID{0x0000000a,
                0x0cea,
                0x0010,
                {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
}

uint32_t carrier_sample_rate(uint32_t codec) {
    return codec == kCodecEac3 ? 192000u : 48000u;
}

uint32_t carrier_bytes_per_second(uint32_t codec) {
    return carrier_sample_rate(codec) * kCarrierBlockAlign;
}

struct FormatBuffer {
    std::vector<uint8_t> bytes;

    WAVEFORMATEX *format() {
        return reinterpret_cast<WAVEFORMATEX *>(bytes.data());
    }
};

FormatBuffer extensible_format(uint32_t codec) {
    FormatBuffer buffer;
    buffer.bytes.resize(sizeof(WAVEFORMATEXTENSIBLE_IEC61937), 0);
    auto *format = reinterpret_cast<WAVEFORMATEXTENSIBLE_IEC61937 *>(
        buffer.bytes.data());
    format->FormatExt.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    format->FormatExt.Format.nChannels = kCarrierChannels;
    format->FormatExt.Format.nSamplesPerSec = carrier_sample_rate(codec);
    format->FormatExt.Format.nAvgBytesPerSec =
        carrier_bytes_per_second(codec);
    format->FormatExt.Format.nBlockAlign = kCarrierBlockAlign;
    format->FormatExt.Format.wBitsPerSample = kCarrierBits;
    format->FormatExt.Format.cbSize =
        sizeof(WAVEFORMATEXTENSIBLE_IEC61937) - sizeof(WAVEFORMATEX);
    format->FormatExt.Samples.wValidBitsPerSample = kCarrierBits;
    format->FormatExt.dwChannelMask = KSAUDIO_SPEAKER_5POINT1;
    if (codec == kCodecEac3) {
        format->FormatExt.SubFormat = eac3_subtype();
    } else {
        const WORD tag =
            codec == kCodecDts ? WAVE_FORMAT_DTS
                               : WAVE_FORMAT_DOLBY_AC3_SPDIF;
        format->FormatExt.SubFormat = wave_subtype(tag);
    }
    format->dwEncodedSamplesPerSec = 48000;
    format->dwEncodedChannelCount = 6;
    format->dwAverageBytesPerSec =
        codec == kCodecEac3 ? 128000 : codec == kCodecDts ? 176400 : 80000;
    return buffer;
}

FormatBuffer legacy_format(uint32_t codec) {
    FormatBuffer buffer;
    buffer.bytes.resize(sizeof(WAVEFORMATEX), 0);
    auto *format = buffer.format();
    format->wFormatTag =
        codec == kCodecDts ? WAVE_FORMAT_DTS : WAVE_FORMAT_DOLBY_AC3_SPDIF;
    format->nChannels = kCarrierChannels;
    format->nSamplesPerSec = carrier_sample_rate(codec);
    format->nAvgBytesPerSec = carrier_bytes_per_second(codec);
    format->nBlockAlign = kCarrierBlockAlign;
    format->wBitsPerSample = kCarrierBits;
    format->cbSize = 0;
    return buffer;
}

std::vector<FormatBuffer> candidate_formats(uint32_t codec) {
    std::vector<FormatBuffer> formats;
    formats.push_back(extensible_format(codec));
    if (codec != kCodecEac3) {
        formats.push_back(legacy_format(codec));
    }
    return formats;
}

HRESULT activate_audio_client(IMMDevice *device, IAudioClient **client) {
    *client = nullptr;
    return device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                            reinterpret_cast<void **>(client));
}

bool codec_supported(IMMDevice *device, uint32_t codec) {
    IAudioClient *client = nullptr;
    if (FAILED(activate_audio_client(device, &client))) {
        return false;
    }
    bool supported = false;
    for (auto &candidate : candidate_formats(codec)) {
        if (client->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,
                                      candidate.format(), nullptr) == S_OK) {
            supported = true;
            break;
        }
    }
    release_com(client);
    return supported;
}

struct WindowsEncodedStream {
    std::string endpoint_id;
    uint32_t codec = kCodecAc3;
    void *provider_context = nullptr;
    CarrierProvider provider = nullptr;
    std::thread worker;
    std::mutex startup_mutex;
    std::condition_variable startup_condition;
    bool startup_finished = false;
    std::string error;
    std::atomic<bool> stop_requested{false};
    std::atomic<bool> started{false};
    std::atomic<bool> callback_error{false};
    std::atomic<bool> restored{false};
    std::atomic<uint64_t> callbacks{0};
    std::atomic<uint64_t> bytes_written{0};
    std::atomic<uint64_t> provider_failures{0};
};

void complete_startup(WindowsEncodedStream *stream, const std::string &error) {
    {
        std::lock_guard<std::mutex> guard(stream->startup_mutex);
        stream->error = error;
        stream->startup_finished = true;
    }
    stream->startup_condition.notify_all();
}

void run_stream(WindowsEncodedStream *stream) {
    const HRESULT com_status =
        CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool uninitialize_com = SUCCEEDED(com_status);
    if (FAILED(com_status) && com_status != RPC_E_CHANGED_MODE) {
        complete_startup(stream, hresult_message("CoInitializeEx", com_status));
        return;
    }

    IMMDevice *device = nullptr;
    IAudioClient *client = nullptr;
    IAudioRenderClient *render = nullptr;
    std::string friendly_name;
    HRESULT status =
        find_render_device(stream->endpoint_id.c_str(), &device, friendly_name);
    if (FAILED(status)) {
        complete_startup(stream,
                         hresult_message("find HDMI endpoint", status));
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }
    status = activate_audio_client(device, &client);
    if (FAILED(status)) {
        complete_startup(stream, hresult_message("activate IAudioClient", status));
        release_com(device);
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }

    FormatBuffer selected;
    bool found_format = false;
    for (auto &candidate : candidate_formats(stream->codec)) {
        if (client->IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE,
                                      candidate.format(), nullptr) == S_OK) {
            selected = std::move(candidate);
            found_format = true;
            break;
        }
    }
    if (!found_format) {
        complete_startup(
            stream,
            stream->codec == kCodecDts
                ? "所选 HDMI 驱动未公开 DTS IEC 61937 独占格式"
                : stream->codec == kCodecEac3
                      ? "所选 HDMI 驱动未公开 Dolby Digital Plus IEC 61937 独占格式"
                      : "所选 HDMI 驱动未公开 AC-3 IEC 61937 独占格式");
        release_com(client);
        release_com(device);
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }

    status = client->Initialize(
        AUDCLNT_SHAREMODE_EXCLUSIVE, 0, kRequestedBufferDuration,
        kRequestedBufferDuration, selected.format(), nullptr);
    if (status == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) {
        UINT32 aligned_frames = 0;
        const HRESULT size_status = client->GetBufferSize(&aligned_frames);
        if (SUCCEEDED(size_status) && aligned_frames > 0) {
            const REFERENCE_TIME aligned_duration =
                static_cast<REFERENCE_TIME>(
                    (10000000.0 * aligned_frames /
                     carrier_sample_rate(stream->codec)) +
                    0.5);
            release_com(client);
            status = activate_audio_client(device, &client);
            if (SUCCEEDED(status)) {
                status = client->Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE, 0, aligned_duration,
                    aligned_duration, selected.format(), nullptr);
            }
        }
    }
    if (FAILED(status)) {
        complete_startup(
            stream,
            status == AUDCLNT_E_DEVICE_IN_USE
                ? "HDMI 端点正被共享音频占用；请先把 Windows/播放器输出切换到所选立体声源"
                : hresult_message("initialize exclusive HDMI stream", status));
        release_com(client);
        release_com(device);
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }

    UINT32 buffer_frames = 0;
    status = client->GetBufferSize(&buffer_frames);
    if (SUCCEEDED(status)) {
        status = client->GetService(
            __uuidof(IAudioRenderClient), reinterpret_cast<void **>(&render));
    }
    if (FAILED(status) || render == nullptr || buffer_frames == 0) {
        complete_startup(stream, hresult_message("prepare HDMI render buffer",
                                                 FAILED(status) ? status : E_FAIL));
        release_com(render);
        release_com(client);
        release_com(device);
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }

    BYTE *initial_buffer = nullptr;
    status = render->GetBuffer(buffer_frames, &initial_buffer);
    if (SUCCEEDED(status)) {
        const size_t initial_bytes =
            static_cast<size_t>(buffer_frames) * kCarrierBlockAlign;
        const bool filled =
            stream->provider(stream->provider_context, initial_buffer,
                             initial_bytes);
        if (!filled) {
            std::memset(initial_buffer, 0, initial_bytes);
            stream->provider_failures.fetch_add(1, std::memory_order_relaxed);
        }
        status = render->ReleaseBuffer(buffer_frames, 0);
        if (SUCCEEDED(status)) {
            stream->callbacks.fetch_add(1, std::memory_order_relaxed);
            stream->bytes_written.fetch_add(initial_bytes,
                                            std::memory_order_relaxed);
        }
    }
    if (SUCCEEDED(status)) {
        status = client->Start();
    }
    if (FAILED(status)) {
        complete_startup(stream, hresult_message("start exclusive HDMI stream",
                                                 status));
        release_com(render);
        release_com(client);
        release_com(device);
        if (uninitialize_com) {
            CoUninitialize();
        }
        return;
    }

    stream->started.store(true, std::memory_order_release);
    complete_startup(stream, {});
    while (!stream->stop_requested.load(std::memory_order_acquire)) {
        UINT32 padding = 0;
        status = client->GetCurrentPadding(&padding);
        if (FAILED(status)) {
            stream->error = hresult_message("read HDMI buffer padding", status);
            stream->callback_error.store(true, std::memory_order_release);
            break;
        }
        const UINT32 available =
            padding < buffer_frames ? buffer_frames - padding : 0;
        if (available == 0) {
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
            continue;
        }
        BYTE *destination = nullptr;
        status = render->GetBuffer(available, &destination);
        if (FAILED(status)) {
            stream->error = hresult_message("acquire HDMI render buffer", status);
            stream->callback_error.store(true, std::memory_order_release);
            break;
        }
        const size_t destination_bytes =
            static_cast<size_t>(available) * kCarrierBlockAlign;
        const bool filled =
            stream->provider(stream->provider_context, destination,
                             destination_bytes);
        if (!filled) {
            std::memset(destination, 0, destination_bytes);
            stream->provider_failures.fetch_add(1, std::memory_order_relaxed);
        }
        status = render->ReleaseBuffer(available, 0);
        if (FAILED(status)) {
            stream->error = hresult_message("release HDMI render buffer", status);
            stream->callback_error.store(true, std::memory_order_release);
            break;
        }
        stream->callbacks.fetch_add(1, std::memory_order_relaxed);
        stream->bytes_written.fetch_add(destination_bytes,
                                        std::memory_order_relaxed);
    }

    client->Stop();
    client->Reset();
    stream->restored.store(true, std::memory_order_release);
    release_com(render);
    release_com(client);
    release_com(device);
    if (uninitialize_com) {
        CoUninitialize();
    }
}

void fill_stream_report(const WindowsEncodedStream *stream,
                        StreamReport *report, bool stopped) {
    if (report == nullptr) {
        return;
    }
    report->callbacks = stream->callbacks.load(std::memory_order_acquire);
    report->bytes_written =
        stream->bytes_written.load(std::memory_order_acquire);
    report->provider_failures =
        stream->provider_failures.load(std::memory_order_acquire);
    report->callback_error =
        stream->callback_error.load(std::memory_order_acquire) ? 1u : 0u;
    report->started = stream->started.load(std::memory_order_acquire) ? 1u : 0u;
    report->format_restored =
        (stopped && stream->restored.load(std::memory_order_acquire)) ? 1u : 0u;
    report->hog_released = report->format_restored;
}

struct FixtureProvider {
    const uint8_t *data = nullptr;
    size_t size = 0;
    std::atomic<size_t> offset{0};
};

bool fill_fixture(void *context, uint8_t *destination, size_t size) {
    auto *fixture = static_cast<FixtureProvider *>(context);
    if (fixture == nullptr || destination == nullptr || size == 0) {
        return false;
    }
    const size_t offset = fixture->offset.load(std::memory_order_relaxed);
    const size_t remaining = offset < fixture->size ? fixture->size - offset : 0;
    const size_t copied = std::min(size, remaining);
    if (copied > 0) {
        std::memcpy(destination, fixture->data + offset, copied);
        fixture->offset.fetch_add(copied, std::memory_order_release);
    }
    if (copied < size) {
        std::memset(destination + copied, 0, size - copied);
    }
    return true;
}

} // namespace

extern "C" bool sm_windows_encoded_probe(const char *endpoint_id,
                                          ProbeReport *report, char *error,
                                          size_t error_size) {
    if (report == nullptr) {
        write_error(error, error_size, "Windows encoded probe report is null");
        return false;
    }
    std::memset(report, 0, sizeof(*report));
    const HRESULT com_status = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    const bool uninitialize_com = SUCCEEDED(com_status);
    if (FAILED(com_status) && com_status != RPC_E_CHANGED_MODE) {
        write_error(error, error_size,
                    hresult_message("CoInitializeEx", com_status));
        return false;
    }
    IMMDevice *device = nullptr;
    std::string friendly_name;
    const HRESULT status =
        find_render_device(endpoint_id, &device, friendly_name);
    if (FAILED(status) || device == nullptr) {
        write_error(error, error_size,
                    hresult_message("find HDMI endpoint", status));
        if (uninitialize_com) {
            CoUninitialize();
        }
        return false;
    }
    report->supports_ac3 = codec_supported(device, kCodecAc3) ? 1u : 0u;
    report->supports_eac3 = codec_supported(device, kCodecEac3) ? 1u : 0u;
    report->supports_dts = codec_supported(device, kCodecDts) ? 1u : 0u;
    const size_t name_size =
        std::min(sizeof(report->device_name) - 1, friendly_name.size());
    std::memcpy(report->device_name, friendly_name.data(), name_size);
    report->device_name[name_size] = '\0';
    release_com(device);
    if (uninitialize_com) {
        CoUninitialize();
    }
    return true;
}

extern "C" void *sm_windows_encoded_start_stream(
    const char *endpoint_id, uint32_t codec, void *provider_context,
    CarrierProvider provider, char *error, size_t error_size) {
    if (endpoint_id == nullptr || endpoint_id[0] == '\0' ||
        provider_context == nullptr || provider == nullptr ||
        (codec != kCodecAc3 && codec != kCodecEac3 &&
         codec != kCodecDts)) {
        write_error(error, error_size,
                    "Windows encoded stream received invalid arguments");
        return nullptr;
    }
    auto stream = std::make_unique<WindowsEncodedStream>();
    stream->endpoint_id = endpoint_id;
    stream->codec = codec;
    stream->provider_context = provider_context;
    stream->provider = provider;
    stream->worker = std::thread(run_stream, stream.get());
    {
        std::unique_lock<std::mutex> lock(stream->startup_mutex);
        if (!stream->startup_condition.wait_for(
                lock, std::chrono::seconds(5),
                [&stream] { return stream->startup_finished; })) {
            stream->error = "Windows HDMI 独占输出启动超时";
        }
    }
    if (!stream->started.load(std::memory_order_acquire)) {
        stream->stop_requested.store(true, std::memory_order_release);
        if (stream->worker.joinable()) {
            stream->worker.join();
        }
        write_error(error, error_size,
                    stream->error.empty() ? "Windows HDMI 独占输出启动失败"
                                          : stream->error);
        return nullptr;
    }
    return stream.release();
}

extern "C" bool sm_windows_encoded_stream_status(void *handle,
                                                 StreamReport *report) {
    if (handle == nullptr || report == nullptr) {
        return false;
    }
    auto *stream = static_cast<WindowsEncodedStream *>(handle);
    fill_stream_report(stream, report, false);
    return true;
}

extern "C" bool sm_windows_encoded_stop_stream(void *handle,
                                               StreamReport *report,
                                               char *error,
                                               size_t error_size) {
    if (handle == nullptr) {
        write_error(error, error_size, "Windows encoded stream handle is null");
        return false;
    }
    std::unique_ptr<WindowsEncodedStream> stream(
        static_cast<WindowsEncodedStream *>(handle));
    stream->stop_requested.store(true, std::memory_order_release);
    if (stream->worker.joinable()) {
        stream->worker.join();
    }
    fill_stream_report(stream.get(), report, true);
    if (!stream->restored.load(std::memory_order_acquire)) {
        write_error(error, error_size,
                    stream->error.empty()
                        ? "Windows HDMI 独占输出未确认释放"
                        : stream->error);
        return false;
    }
    return true;
}

extern "C" bool sm_windows_encoded_play_fixture(
    const char *endpoint_id, uint32_t codec, const uint8_t *carrier,
    size_t carrier_size, PlaybackReport *report, char *error,
    size_t error_size) {
    if (carrier == nullptr || carrier_size == 0 || report == nullptr) {
        write_error(error, error_size,
                    "Windows encoded fixture arguments are invalid");
        return false;
    }
    std::memset(report, 0, sizeof(*report));
    FixtureProvider fixture;
    fixture.data = carrier;
    fixture.size = carrier_size;
    auto *handle = static_cast<WindowsEncodedStream *>(
        sm_windows_encoded_start_stream(endpoint_id, codec, &fixture,
                                        fill_fixture, error, error_size));
    if (handle == nullptr) {
        return false;
    }
    const auto started_at = std::chrono::steady_clock::now();
    const auto timeout =
        std::chrono::milliseconds(carrier_size * 1000 /
                                      carrier_bytes_per_second(codec) +
                                  3000);
    while (fixture.offset.load(std::memory_order_acquire) < carrier_size &&
           std::chrono::steady_clock::now() - started_at < timeout &&
           !handle->callback_error.load(std::memory_order_acquire)) {
        std::this_thread::sleep_for(std::chrono::milliseconds(5));
    }
    std::this_thread::sleep_for(std::chrono::milliseconds(100));
    StreamReport stream_report{};
    const bool stopped = sm_windows_encoded_stop_stream(
        handle, &stream_report, error, error_size);
    report->callbacks = stream_report.callbacks;
    report->bytes_written = std::min(
        carrier_size, fixture.offset.load(std::memory_order_acquire));
    report->actual_duration_ms = static_cast<uint32_t>(
        std::chrono::duration_cast<std::chrono::milliseconds>(
            std::chrono::steady_clock::now() - started_at)
            .count());
    report->started = stream_report.started;
    report->format_restored = stream_report.format_restored;
    report->hog_released = stream_report.hog_released;
    if (!stopped || report->bytes_written != carrier_size) {
        if (stopped) {
            write_error(error, error_size,
                        "Windows HDMI 测试码流未完整写入");
        }
        return false;
    }
    return true;
}
