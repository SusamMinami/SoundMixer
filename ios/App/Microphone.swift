import AVFoundation
import Scanner

@MainActor
final class Microphone: ObservableObject {
    @Published private(set) var enabled = false
    @Published private(set) var status = ""
    private var engine: AVAudioEngine?
    private var monitoring = false
    private var capture: Int?
    private var sequence: UInt32 = 0
    private var generation = 0
    private weak var peer: Pairing?

    func start(_ peer: Pairing) async {
        guard !enabled, peer.connected else { return }
        generation += 1
        let token = generation
        let session = AVAudioSession.sharedInstance()
        let granted = await withCheckedContinuation { continuation in
            session.requestRecordPermission { continuation.resume(returning: $0) }
        }
        guard token == generation, peer.connected else { return }
        guard granted else { status = "请在设置中允许麦克风"; return }
        self.peer = peer
        do {
            try session.setCategory(.record, mode: .measurement)
            try session.setPreferredSampleRate(48000)
            try session.setActive(true)
            let audio = AVAudioEngine()
            let input = audio.inputNode
            let format = input.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0,
                  format.commonFormat == .pcmFormatFloat32, !format.isInterleaved else {
                throw NSError(domain: "AudioFormat", code: 1)
            }
            let rate = UInt32(format.sampleRate)
            input.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, _ in
                guard let ptr = buffer.floatChannelData?[0] else { return }
                let samples = Array(UnsafeBufferPointer(start: ptr, count: Int(buffer.frameLength)))
                DispatchQueue.main.async {
                    guard let self, self.generation == token else { return }
                    self.deliver(samples, rate: rate)
                }
            }
            engine = audio
            try audio.start()
            try peer.sendText(["type":"microphone-ready", "sampleRate":rate])
            enabled = true
            status = "麦克风就绪 · \(rate) Hz"
        } catch { fail("麦克风启动失败，请重新配对") }
    }

    private func deliver(_ samples: [Float], rate: UInt32) {
        guard enabled, monitoring || capture != nil, let peer else { return }
        do {
            for i in stride(from: 0, to: samples.count, by: 1024) {
                let chunk = Array(samples[i..<min(i+1024, samples.count)])
                try peer.sendPCM(PCM.packet(samples: chunk, rate: rate, sequence: sequence))
                sequence &+= 1
            }
        } catch { fail("音频传输中断，请重新配对并复测") }
    }

    func handle(_ command: [String:Any]) {
        guard enabled else { return }
        switch command["type"] as? String {
        case "start-monitor":
            monitoring = true
            status = "正在向电脑传送实时音频"
        case "stop-monitor":
            monitoring = false
            if capture == nil { status = "麦克风待命" }
        case "start-measurement":
            guard let id = command["captureId"] as? Int, capture == nil else { return }
            capture = id
            status = "正在测量"
        case "stop-measurement":
            guard let id = command["captureId"] as? Int, capture == id else { return }
            capture = nil
            do {
                try peer?.sendText(["type":"measurement-stopped","captureId":id])
                status = monitoring ? "正在向电脑传送实时音频" : "麦克风待命"
            } catch { fail("发送失败，请重新配对") }
        default: break
        }
    }

    func fail(_ reason: String) {
        let connection = peer
        stop()
        connection?.close()
        status = reason
    }

    func stop() {
        generation += 1
        engine?.inputNode.removeTap(onBus: 0)
        engine?.stop()
        if peer != nil { try? AVAudioSession.sharedInstance().setActive(false) }
        engine = nil
        peer = nil
        capture = nil
        enabled = false
        monitoring = false
        sequence = 0
        status = ""
    }
}
