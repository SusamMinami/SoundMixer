import Combine
import Foundation
import Scanner
@preconcurrency import WebRTC

@MainActor
final class Pairing: NSObject, ObservableObject {
    @Published var config: ScanConfig?
    @Published var status: String = "未连接"
    @Published var connected: Bool = false

    var onCommand: (([String: Any]) -> Void)?

    private let factory = RTCPeerConnectionFactory()
    private var peerConnection: RTCPeerConnection?
    private var dataChannel: RTCDataChannel?
    private var httpSession: URLSession?
    private var connectTask: Task<Void, Never>?
    private var generation: UInt64 = 0
    private var activeLayout: String?
    private var activeChannelIDs: Set<String> = []

    func connect(_ url: URL) {
        let endpoint: PairingEndpoint
        do {
            endpoint = try PairingEndpoint(qrURL: url)
        } catch {
            resetSession(status: "配对失败：\(message(for: error))")
            return
        }

        resetSession(status: "正在获取配对信息")
        let token = generation
        let session = makeHTTPSession()
        httpSession = session

        connectTask = Task { [weak self] in
            guard let self else { return }
            await self.establish(endpoint: endpoint, using: session, token: token)
        }
    }

    func send(_ scan: RoomScan) throws {
        let channel = try openChannel()
        guard let layout = activeLayout, !activeChannelIDs.isEmpty else {
            throw PairingError.noScanConfig
        }

        let payload: Data
        do {
            payload = try JSONEncoder().encode(scan)
        } catch {
            throw PairingError.invalidRoomScan("无法编码房间扫描")
        }
        guard payload.count <= ProtocolRules.maximumTextBytes else {
            throw PairingError.messageTooLarge
        }

        let wire: WireRoomScan
        do {
            wire = try JSONDecoder().decode(WireRoomScan.self, from: payload)
        } catch {
            throw PairingError.invalidRoomScan("缺少必要字段")
        }
        try validate(wire, layout: layout, channelIDs: activeChannelIDs)
        try transmit(payload, isBinary: false, on: channel)
        status = "已发送房间扫描"
    }

    func sendText(_ values: [String: Any]) throws {
        let channel = try openChannel()
        guard
            let type = values["type"] as? String,
            !type.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            throw PairingError.invalidText("消息缺少 type")
        }

        let payload: Data
        do {
            payload = try JSONSerialization.data(withJSONObject: values, options: [])
        } catch {
            throw PairingError.invalidText("消息不是有效 JSON")
        }
        guard payload.count <= ProtocolRules.maximumTextBytes else {
            throw PairingError.messageTooLarge
        }
        try transmit(payload, isBinary: false, on: channel)
    }

    func sendPCM(_ data: Data) throws {
        let channel = try openChannel()
        guard !data.isEmpty else {
            throw PairingError.emptyPCM
        }
        guard channel.bufferedAmount <= ProtocolRules.maximumBufferedBytes else {
            throw PairingError.bufferedAmountExceeded
        }
        try transmit(data, isBinary: true, on: channel)
    }

    func close() {
        resetSession(status: "已断开")
    }

    private func establish(
        endpoint: PairingEndpoint,
        using session: URLSession,
        token: UInt64
    ) async {
        do {
            let record = try await fetchPairRecord(endpoint: endpoint, session: session)
            guard isCurrent(token) else { return }
            guard let offer = record.offer else {
                throw PairingError.offerUnavailable
            }
            try validate(offer, expectedType: "offer")

            let rtcConfiguration = RTCConfiguration()
            rtcConfiguration.sdpSemantics = .unifiedPlan
            rtcConfiguration.continualGatheringPolicy = .gatherOnce
            if endpoint.useSTUN {
                rtcConfiguration.iceServers = [
                    RTCIceServer(urlStrings: [ProtocolRules.stunURL])
                ]
            }

            let constraints = RTCMediaConstraints(
                mandatoryConstraints: nil,
                optionalConstraints: nil
            )
            guard let connection = factory.peerConnection(
                with: rtcConfiguration,
                constraints: constraints,
                delegate: self
            ) else {
                throw PairingError.peerCreationFailed
            }
            peerConnection = connection

            let remoteDescription = RTCSessionDescription(
                type: .offer,
                sdp: offer.sdp
            )
            try await setRemoteDescription(remoteDescription, on: connection)
            guard isCurrent(token) else { return }

            let answer = try await createAnswer(on: connection, constraints: constraints)
            guard isCurrent(token) else { return }
            try await setLocalDescription(answer, on: connection)
            guard isCurrent(token) else { return }

            await waitForIceGathering(on: connection, timeout: 5)
            guard isCurrent(token) else { return }
            guard let localDescription = connection.localDescription else {
                throw PairingError.answerUnavailable
            }
            guard localDescription.type == .answer else {
                throw PairingError.answerUnavailable
            }
            try validate(
                WireSessionDescription(
                    type: "answer",
                    sdp: localDescription.sdp
                ),
                expectedType: "answer"
            )

            let patch = AnswerPatch(answer: WireSessionDescription(
                type: "answer",
                sdp: localDescription.sdp
            ))
            let body: Data
            do {
                body = try JSONEncoder().encode(patch)
            } catch {
                throw PairingError.answerUnavailable
            }

            _ = try await sendPairPatch(
                endpoint: endpoint,
                body: body,
                session: session
            )
            guard isCurrent(token) else { return }

            if !connected {
                status = "等待桌面端连接"
            }
            httpSession?.finishTasksAndInvalidate()
            httpSession = nil
        } catch is CancellationError {
            return
        } catch let error as URLError where error.code == .cancelled {
            return
        } catch {
            fail(error, token: token)
        }
    }

    private func fetchPairRecord(
        endpoint: PairingEndpoint,
        session: URLSession
    ) async throws -> PairRecord {
        var request = URLRequest(url: endpoint.url)
        request.httpMethod = "GET"
        request.cachePolicy = .reloadIgnoringLocalAndRemoteCacheData
        request.timeoutInterval = 10
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("no-store", forHTTPHeaderField: "Cache-Control")

        let data = try await perform(request, using: session)
        do {
            return try JSONDecoder().decode(PairRecord.self, from: data)
        } catch {
            throw PairingError.invalidPairResponse
        }
    }

    private func sendPairPatch(
        endpoint: PairingEndpoint,
        body: Data,
        session: URLSession
    ) async throws -> Data {
        var request = URLRequest(url: endpoint.url)
        request.httpMethod = "PUT"
        request.cachePolicy = .reloadIgnoringLocalAndRemoteCacheData
        request.timeoutInterval = 10
        request.httpBody = body
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.setValue("application/json", forHTTPHeaderField: "Accept")
        request.setValue("no-store", forHTTPHeaderField: "Cache-Control")
        return try await perform(request, using: session)
    }

    private func perform(_ request: URLRequest, using session: URLSession) async throws -> Data {
        let data: Data
        let response: URLResponse
        do {
            (data, response) = try await session.data(for: request)
        } catch is CancellationError {
            throw CancellationError()
        } catch let error as URLError {
            if error.code == .cancelled {
                throw error
            }
            throw PairingError.network(error.localizedDescription)
        } catch {
            throw PairingError.network(error.localizedDescription)
        }

        guard let httpResponse = response as? HTTPURLResponse else {
            throw PairingError.invalidPairResponse
        }
        guard httpResponse.statusCode == 200 else {
            throw PairingError.httpStatus(httpResponse.statusCode)
        }
        guard data.count <= ProtocolRules.maximumPairResponseBytes else {
            throw PairingError.invalidPairResponse
        }
        return data
    }

    private func makeHTTPSession() -> URLSession {
        let configuration = URLSessionConfiguration.ephemeral
        configuration.requestCachePolicy = .reloadIgnoringLocalAndRemoteCacheData
        configuration.urlCache = nil
        configuration.httpCookieStorage = nil
        configuration.httpShouldSetCookies = false
        configuration.timeoutIntervalForRequest = 10
        configuration.timeoutIntervalForResource = 20
        configuration.waitsForConnectivity = false
        return URLSession(configuration: configuration)
    }

    private func setRemoteDescription(
        _ description: RTCSessionDescription,
        on connection: RTCPeerConnection
    ) async throws {
        let _: Void = try await runCallback { completion in
            connection.setRemoteDescription(description) { error in
                if let error {
                    completion(.failure(error))
                } else {
                    completion(.success(()))
                }
            }
        }
    }

    private func createAnswer(
        on connection: RTCPeerConnection,
        constraints: RTCMediaConstraints
    ) async throws -> RTCSessionDescription {
        try await runCallback { completion in
            connection.answer(for: constraints) { description, error in
                if let error {
                    completion(.failure(error))
                } else if let description {
                    completion(.success(description))
                } else {
                    completion(.failure(PairingError.answerUnavailable))
                }
            }
        }
    }

    private func setLocalDescription(
        _ description: RTCSessionDescription,
        on connection: RTCPeerConnection
    ) async throws {
        let _: Void = try await runCallback { completion in
            connection.setLocalDescription(description) { error in
                if let error {
                    completion(.failure(error))
                } else {
                    completion(.success(()))
                }
            }
        }
    }

    private func runCallback<Value>(
        _ start: (@escaping (Result<Value, Error>) -> Void) -> Void
    ) async throws -> Value {
        let gate = CallbackGate<Value>()
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { continuation in
                gate.install(continuation)
                start { gate.resolve($0) }
            }
        } onCancel: {
            gate.cancel()
        }
    }

    private func waitForIceGathering(
        on connection: RTCPeerConnection,
        timeout: TimeInterval
    ) async {
        let deadline = Date().addingTimeInterval(timeout)
        while connection.iceGatheringState != .complete {
            guard !Task.isCancelled, Date() < deadline else { return }
            do {
                try await Task.sleep(nanoseconds: 50_000_000)
            } catch {
                return
            }
        }
    }

    private func validate(
        _ description: WireSessionDescription,
        expectedType: String
    ) throws {
        guard description.type == expectedType else {
            if expectedType == "offer" {
                throw PairingError.invalidOffer
            }
            throw PairingError.answerUnavailable
        }
        guard
            !description.sdp.isEmpty,
            description.sdp.utf8.count <= ProtocolRules.maximumSDPBytes
        else {
            if expectedType == "offer" {
                throw PairingError.invalidOffer
            }
            throw PairingError.answerUnavailable
        }
    }

    private func validate(
        _ scan: WireRoomScan,
        layout: String,
        channelIDs: Set<String>
    ) throws {
        guard scan.type == "room-scan" else {
            throw PairingError.invalidRoomScan("type 必须为 room-scan")
        }
        guard scan.version == 1 else {
            throw PairingError.invalidRoomScan("version 必须为 1")
        }
        guard scan.layout == layout else {
            throw PairingError.invalidRoomScan("布局与当前扫描配置不一致")
        }
        guard
            scan.earHeight.isFinite,
            (0.3 ... 2.2).contains(scan.earHeight)
        else {
            throw PairingError.invalidRoomScan("耳高超出范围")
        }
        guard scan.speakers.count == channelIDs.count else {
            throw PairingError.invalidRoomScan("声道数量不一致")
        }

        var seen = Set<String>()
        for speaker in scan.speakers {
            guard channelIDs.contains(speaker.id), seen.insert(speaker.id).inserted else {
                throw PairingError.invalidRoomScan("声道 ID 无效或重复")
            }
            guard speaker.x.isFinite, (-10.0 ... 10.0).contains(speaker.x) else {
                throw PairingError.invalidRoomScan("x 超出范围")
            }
            guard
                speaker.y.isFinite,
                (0.02 ... 3.2).contains(speaker.y)
            else {
                throw PairingError.invalidRoomScan("y 超出范围")
            }
            guard speaker.z.isFinite, (-10.0 ... 10.0).contains(speaker.z) else {
                throw PairingError.invalidRoomScan("z 超出范围")
            }
            let horizontalRange = (speaker.x * speaker.x + speaker.z * speaker.z).squareRoot()
            guard horizontalRange.isFinite, (0.15 ... 10.0).contains(horizontalRange) else {
                throw PairingError.invalidRoomScan("水平距离超出范围")
            }
            guard
                speaker.yaw.isFinite,
                (-180.0 ... 180.0).contains(speaker.yaw)
            else {
                throw PairingError.invalidRoomScan("yaw 超出范围")
            }
        }
        guard seen == channelIDs else {
            throw PairingError.invalidRoomScan("声道集合不完整")
        }
    }

    private func installScanConfig(from values: [String: Any]) throws {
        let data = try JSONSerialization.data(withJSONObject: values, options: [])
        let raw: WireScanConfig
        do {
            raw = try JSONDecoder().decode(WireScanConfig.self, from: data)
        } catch {
            throw PairingError.invalidScanConfig
        }

        let layout = raw.layout.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let expectedIDs = ProtocolRules.expectedChannelIDs[layout] else {
            throw PairingError.invalidScanConfig
        }
        guard raw.channels.count == expectedIDs.count else {
            throw PairingError.invalidScanConfig
        }

        var seen = Set<String>()
        var channels: [NormalizedScanChannel] = []
        channels.reserveCapacity(raw.channels.count)
        for channel in raw.channels {
            let id = channel.id.trimmingCharacters(in: .whitespacesAndNewlines)
            let rawLabel = (channel.label ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard
                !id.isEmpty,
                expectedIDs.contains(id),
                seen.insert(id).inserted
            else {
                throw PairingError.invalidScanConfig
            }
            let label = rawLabel.isEmpty ? id : rawLabel
            guard label.utf8.count <= ProtocolRules.maximumChannelLabelBytes else {
                throw PairingError.invalidScanConfig
            }
            channels.append(NormalizedScanChannel(id: id, label: label))
        }
        guard seen == expectedIDs else {
            throw PairingError.invalidScanConfig
        }

        let normalizedData: Data
        do {
            normalizedData = try JSONEncoder().encode(NormalizedScanConfig(
                layout: layout,
                channels: channels
            ))
        } catch {
            throw PairingError.invalidScanConfig
        }
        let parsed: ScanConfig
        do {
            parsed = try JSONDecoder().decode(ScanConfig.self, from: normalizedData)
        } catch {
            throw PairingError.invalidScanConfig
        }

        config = parsed
        activeLayout = layout
        activeChannelIDs = seen
        status = "已连接，已接收扫描配置"
    }

    private func handleCommand(_ values: [String: Any]) {
        switch values["type"] as? String {
        case "scan-config":
            do {
                try installScanConfig(from: values)
            } catch {
                config = nil
                activeLayout = nil
                activeChannelIDs = []
                if connected {
                    status = "扫描配置无效"
                }
            }
        case "scan-config-cancel":
            config = nil
            activeLayout = nil
            activeChannelIDs = []
            if connected {
                status = "已连接，等待扫描配置"
            }
        default:
            break
        }
        onCommand?(values)
    }

    private func adopt(_ channel: RTCDataChannel, from connection: RTCPeerConnection) {
        guard connection === peerConnection else {
            channel.close()
            return
        }
        guard channel.label == ProtocolRules.dataChannelLabel else {
            channel.close()
            return
        }

        dataChannel?.delegate = nil
        dataChannel?.close()
        dataChannel = channel
        channel.delegate = self
        handleDataChannelState(channel)
    }

    private func handleDataChannelState(_ channel: RTCDataChannel) {
        guard channel === dataChannel else { return }
        switch channel.readyState {
        case .open:
            connected = true
            status = "已连接"
        case .connecting:
            connected = false
        case .closing:
            connected = false
            config = nil
            activeLayout = nil
            activeChannelIDs = []
            status = "正在断开"
        case .closed:
            resetSession(status: "连接已断开")
        @unknown default:
            connected = false
        }
    }

    private func handlePeerState(
        _ state: RTCPeerConnectionState,
        connection: RTCPeerConnection
    ) {
        guard connection === peerConnection else { return }
        switch state {
        case .disconnected, .failed, .closed:
            resetSession(status: "连接已断开")
        default:
            break
        }
    }

    private func handleICEState(
        _ state: RTCIceConnectionState,
        connection: RTCPeerConnection
    ) {
        guard connection === peerConnection else { return }
        switch state {
        case .disconnected, .failed, .closed:
            resetSession(status: "连接已断开")
        default:
            break
        }
    }

    private func openChannel() throws -> RTCDataChannel {
        guard
            connected,
            let channel = dataChannel,
            channel.readyState == .open
        else {
            throw PairingError.notConnected
        }
        return channel
    }

    private func transmit(
        _ data: Data,
        isBinary: Bool,
        on channel: RTCDataChannel
    ) throws {
        let buffer = RTCDataBuffer(data: data, isBinary: isBinary)
        guard channel.sendData(buffer) else {
            throw PairingError.sendFailed
        }
    }

    private func resetSession(status: String) {
        generation &+= 1
        connectTask?.cancel()
        connectTask = nil
        httpSession?.invalidateAndCancel()
        httpSession = nil
        dataChannel?.delegate = nil
        peerConnection?.delegate = nil
        dataChannel?.close()
        peerConnection?.close()
        dataChannel = nil
        peerConnection = nil
        config = nil
        activeLayout = nil
        activeChannelIDs = []
        connected = false
        self.status = status
    }

    private func fail(_ error: Error, token: UInt64) {
        guard isCurrent(token) else { return }
        resetSession(status: "连接失败：\(message(for: error))")
    }

    private func isCurrent(_ token: UInt64) -> Bool {
        token == generation
    }

    private func message(for error: Error) -> String {
        if let pairingError = error as? PairingError {
            return pairingError.errorDescription ?? "未知错误"
        }
        return error.localizedDescription
    }
}

extension Pairing: RTCPeerConnectionDelegate {
    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didChange stateChanged: RTCSignalingState
    ) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didAdd stream: RTCMediaStream
    ) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didRemove stream: RTCMediaStream
    ) {}

    nonisolated func peerConnectionShouldNegotiate(_ peerConnection: RTCPeerConnection) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didChange newState: RTCIceConnectionState
    ) {
        Task { @MainActor [weak self] in
            self?.handleICEState(newState, connection: peerConnection)
        }
    }

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didChange newState: RTCIceGatheringState
    ) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didGenerate candidate: RTCIceCandidate
    ) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didRemove candidates: [RTCIceCandidate]
    ) {}

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didOpen dataChannel: RTCDataChannel
    ) {
        dataChannel.delegate = self
        Task { @MainActor [weak self] in
            self?.adopt(dataChannel, from: peerConnection)
        }
    }

    nonisolated func peerConnection(
        _ peerConnection: RTCPeerConnection,
        didChange newState: RTCPeerConnectionState
    ) {
        Task { @MainActor [weak self] in
            self?.handlePeerState(newState, connection: peerConnection)
        }
    }
}

extension Pairing: RTCDataChannelDelegate {
    nonisolated func dataChannelDidChangeState(_ dataChannel: RTCDataChannel) {
        Task { @MainActor [weak self] in
            self?.handleDataChannelState(dataChannel)
        }
    }

    nonisolated func dataChannel(
        _ dataChannel: RTCDataChannel,
        didReceiveMessageWith buffer: RTCDataBuffer
    ) {
        guard
            !buffer.isBinary,
            !buffer.data.isEmpty,
            buffer.data.count <= ProtocolRules.maximumTextBytes,
            let object = try? JSONSerialization.jsonObject(with: buffer.data),
            let values = object as? [String: Any]
        else {
            return
        }
        Task { @MainActor [weak self] in
            guard let self, dataChannel === self.dataChannel else { return }
            self.handleCommand(values)
        }
    }

    nonisolated func dataChannel(
        _ dataChannel: RTCDataChannel,
        didChangeBufferedAmount amount: UInt64
    ) {}
}

private struct PairingEndpoint {
    let url: URL
    let useSTUN: Bool

    init(qrURL: URL) throws {
        guard
            let components = URLComponents(url: qrURL, resolvingAgainstBaseURL: false),
            components.scheme?.lowercased() == "https",
            let host = components.host,
            !host.isEmpty,
            components.user == nil,
            components.password == nil
        else {
            throw PairingError.invalidPairingURL
        }

        let pairValues = (components.queryItems ?? []).filter { $0.name == "pair" }
        guard pairValues.count == 1, let code = pairValues[0].value else {
            throw PairingError.invalidPairingCode
        }
        guard PairingEndpoint.isValidCode(code) else {
            throw PairingError.invalidPairingCode
        }

        var endpoint = components
        endpoint.path = "/api/pair/\(code)"
        endpoint.queryItems = nil
        endpoint.fragment = nil
        guard let url = endpoint.url else {
            throw PairingError.invalidPairingURL
        }

        self.url = url
        self.useSTUN = PairingEndpoint.shouldUseSTUN(host: host)
    }

    private static func isValidCode(_ code: String) -> Bool {
        let bytes = Array(code.utf8)
        guard (16 ... 96).contains(bytes.count) else { return false }
        return bytes.allSatisfy { byte in
            (byte >= 48 && byte <= 57)
                || (byte >= 65 && byte <= 90)
                || (byte >= 97 && byte <= 122)
                || byte == 45
                || byte == 95
        }
    }

    private static func shouldUseSTUN(host: String) -> Bool {
        let normalized = host
            .lowercased()
            .trimmingCharacters(in: CharacterSet(charactersIn: "[]"))
        if normalized == "localhost" || normalized.hasSuffix(".local") {
            return false
        }
        if normalized == "::1" {
            return false
        }
        if normalized.contains(":")
            && (normalized.hasPrefix("fe80:")
                || normalized.hasPrefix("fc")
                || normalized.hasPrefix("fd")) {
            return false
        }

        let octets = normalized.split(separator: ".", omittingEmptySubsequences: false)
        if octets.count == 4,
           let first = UInt8(octets[0]),
           let second = UInt8(octets[1]),
           UInt8(octets[2]) != nil,
           UInt8(octets[3]) != nil {
            if first == 10 || first == 127 {
                return false
            }
            if first == 172, (16 ... 31).contains(Int(second)) {
                return false
            }
            if first == 192, second == 168 {
                return false
            }
            if first == 169, second == 254 {
                return false
            }
            if first == 100, (64 ... 127).contains(Int(second)) {
                return false
            }
        }
        return true
    }
}

private enum ProtocolRules {
    static let dataChannelLabel = "measurement"
    static let stunURL = "stun:stun.cloudflare.com:3478"
    static let maximumTextBytes = 128 * 1024
    static let maximumSDPBytes = 128 * 1024
    static let maximumPairResponseBytes = 256 * 1024
    static let maximumChannelLabelBytes = 256
    static let maximumBufferedBytes: UInt64 = 2 * 1024 * 1024

    static let expectedChannelIDs: [String: Set<String>] = [
        "2.0": ["front-left", "front-right"],
        "2.1": ["front-left", "front-right", "subwoofer"],
        "4.0": ["front-left", "front-right", "surround-left", "surround-right"],
        "5.0": ["front-left", "front-right", "center", "surround-left", "surround-right"],
        "5.1": [
            "front-left",
            "front-right",
            "center",
            "subwoofer",
            "surround-left",
            "surround-right",
        ],
    ]
}

private struct PairRecord: Decodable {
    let offer: WireSessionDescription?
}

private final class CallbackGate<Value>: @unchecked Sendable {
    private let lock = NSLock()
    private var continuation: CheckedContinuation<Value, Error>?
    private var pendingResult: Result<Value, Error>?
    private var cancelled = false

    func install(_ continuation: CheckedContinuation<Value, Error>) {
        lock.lock()
        if cancelled {
            lock.unlock()
            continuation.resume(throwing: CancellationError())
        } else if let pendingResult {
            self.pendingResult = nil
            lock.unlock()
            continuation.resume(with: pendingResult)
        } else {
            self.continuation = continuation
            lock.unlock()
        }
    }

    func resolve(_ result: Result<Value, Error>) {
        lock.lock()
        if let continuation {
            self.continuation = nil
            lock.unlock()
            continuation.resume(with: result)
        } else if !cancelled {
            pendingResult = result
            lock.unlock()
        } else {
            lock.unlock()
        }
    }

    func cancel() {
        lock.lock()
        cancelled = true
        pendingResult = nil
        if let continuation {
            self.continuation = nil
            lock.unlock()
            continuation.resume(throwing: CancellationError())
        } else {
            lock.unlock()
        }
    }
}

private struct WireSessionDescription: Codable {
    let type: String
    let sdp: String
}

private struct AnswerPatch: Encodable {
    let answer: WireSessionDescription
}

private struct WireScanConfig: Decodable {
    let layout: String
    let channels: [WireScanChannel]
}

private struct WireScanChannel: Decodable {
    let id: String
    let label: String?
}

private struct NormalizedScanConfig: Encodable {
    let layout: String
    let channels: [NormalizedScanChannel]
}

private struct NormalizedScanChannel: Encodable {
    let id: String
    let label: String
}

private struct WireRoomScan: Decodable {
    let type: String
    let version: Int
    let layout: String
    let earHeight: Double
    let speakers: [WireRoomSpeaker]
}

private struct WireRoomSpeaker: Decodable {
    let id: String
    let x: Double
    let y: Double
    let z: Double
    let yaw: Double
}

private enum PairingError: LocalizedError {
    case invalidPairingURL
    case invalidPairingCode
    case invalidPairResponse
    case invalidOffer
    case offerUnavailable
    case answerUnavailable
    case peerCreationFailed
    case noScanConfig
    case invalidScanConfig
    case invalidRoomScan(String)
    case invalidText(String)
    case messageTooLarge
    case emptyPCM
    case bufferedAmountExceeded
    case notConnected
    case sendFailed
    case httpStatus(Int)
    case network(String)

    var errorDescription: String? {
        switch self {
        case .invalidPairingURL:
            return "二维码地址无效或不是 HTTPS"
        case .invalidPairingCode:
            return "配对码无效"
        case .invalidPairResponse:
            return "配对服务响应无效"
        case .invalidOffer:
            return "桌面端 offer 无效"
        case .offerUnavailable:
            return "桌面端尚未准备好，请重新扫码"
        case .answerUnavailable:
            return "无法生成 WebRTC 应答"
        case .peerCreationFailed:
            return "无法创建 WebRTC 连接"
        case .noScanConfig:
            return "尚未收到扫描配置"
        case .invalidScanConfig:
            return "扫描配置无效"
        case let .invalidRoomScan(reason):
            return "房间扫描无效：\(reason)"
        case let .invalidText(reason):
            return "文本消息无效：\(reason)"
        case .messageTooLarge:
            return "消息超过大小限制"
        case .emptyPCM:
            return "PCM 数据为空"
        case .bufferedAmountExceeded:
            return "PCM 发送缓冲已超过 2 MB"
        case .notConnected:
            return "手机测量端尚未连接"
        case .sendFailed:
            return "WebRTC 数据发送失败"
        case let .httpStatus(code):
            switch code {
            case 400:
                return "配对码无效"
            case 404:
                return "配对服务不存在"
            case 410:
                return "配对会话已过期，请重新扫码"
            default:
                return "配对服务返回 HTTP \(code)"
            }
        case let .network(reason):
            return "网络错误：\(reason)"
        }
    }
}
