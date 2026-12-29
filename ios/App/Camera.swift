import ARKit
import AVFoundation
import Combine
import CoreVideo
import Foundation
import Scanner
import SceneKit
import simd
import SwiftUI
import UIKit

@MainActor
final class Camera: ObservableObject {
    @Published var status = "尚未启动"
    @Published var calibrated = false
    @Published var poses: [SpeakerPose] = []
    var hasDepth = false

    fileprivate let session = ARSession()

    private weak var sceneView: ARSCNView?
    private var ids: [String] = []
    private var scanner = DepthScanner()
    private var calibration: Calibration?
    private var manualPoses: [String: SpeakerPose] = [:]
    private var scannedPoses: [String: SpeakerPose] = [:]
    private var pendingLeft: PendingCorner?
    private var trackingReady = false
    private var sessionRequested = false
    private var needsRestartOnForeground = false
    private var generation = 0

    private static let depthColumns = 96
    private static let depthRows = 80
    private static let centerPoint = CGPoint(x: 0.5, y: 0.5)

    init() {
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(appDidEnterBackground),
            name: UIApplication.didEnterBackgroundNotification,
            object: nil
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(appDidBecomeActive),
            name: UIApplication.didBecomeActiveNotification,
            object: nil
        )
    }

    func start(ids: [String]) {
        generation &+= 1
        let token = generation
        session.pause()
        sessionRequested = false
        needsRestartOnForeground = false
        trackingReady = false
        pendingLeft = nil
        resetCoordinatorThrottle()

        let uniqueIDs = ids.reduce(into: [String]()) { result, id in
            if !result.contains(id) {
                result.append(id)
            }
        }
        guard !uniqueIDs.isEmpty else {
            self.ids = []
            hasDepth = false
            resetScanState(keepCalibration: false)
            status = "尚未收到声道列表"
            return
        }
        guard ARWorldTrackingConfiguration.isSupported else {
            self.ids = []
            hasDepth = false
            resetScanState(keepCalibration: false)
            status = "此设备不支持 ARKit 世界跟踪"
            return
        }

        self.ids = uniqueIDs
        resetScanState(keepCalibration: false)
        sessionRequested = true

        switch AVCaptureDevice.authorizationStatus(for: .video) {
        case .denied, .restricted:
            handlePermissionDenied()
        case .notDetermined:
            status = "正在请求相机权限…"
            AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
                Task { @MainActor [weak self] in
                    guard let self,
                          self.generation == token,
                          self.sessionRequested else {
                        return
                    }
                    if granted {
                        self.beginSession()
                    } else {
                        self.handlePermissionDenied()
                    }
                }
            }
        case .authorized:
            beginSession()
        @unknown default:
            handlePermissionDenied()
        }
    }

    func calibrate() {
        guard sessionRequested else {
            status = "请先启动 AR 扫描"
            return
        }
        guard trackingReady else {
            status = "AR 跟踪尚未就绪，请缓慢移动手机"
            return
        }
        guard let frame = currentFrame else {
            status = "等待 AR 画面"
            return
        }

        let targets: [(ARRaycastQuery.Target, ARRaycastQuery.TargetAlignment)] = [
            (.existingPlaneGeometry, .horizontal),
            (.existingPlaneInfinite, .horizontal),
            (.estimatedPlane, .horizontal),
        ]
        guard let hit = firstRaycast(in: frame, targets: targets) else {
            status = "未命中水平地面，请对准前方地面"
            return
        }

        let ground = position(of: hit.worldTransform)
        let normal = normalizedYAxis(of: hit.worldTransform)
        guard abs(normal.y) >= 0.93 else {
            status = "命中表面不是水平地面，请重新对准"
            return
        }

        let cameraPosition = position(of: frame.camera.transform)
        let dx = ground.x - cameraPosition.x
        let dz = ground.z - cameraPosition.z
        let horizontalDistance = sqrt(dx * dx + dz * dz)
        guard horizontalDistance >= 0.25 else {
            status = "请将准星对准更靠前的地面"
            return
        }
        guard cameraPosition.y - ground.y >= 0.25 else {
            status = "请将准星向下对准水平地面"
            return
        }

        let forward = SIMD3<Float>(dx / horizontalDistance, 0, dz / horizontalDistance)
        let right = SIMD3<Float>(-forward.z, 0, forward.x)
        calibration = Calibration(
            origin: SIMD3<Float>(cameraPosition.x, ground.y, cameraPosition.z),
            forward: forward,
            right: right
        )
        resetScanState(keepCalibration: true)
        calibrated = true
        status = "地面已校准，请对准音箱正面左上角"
    }

    func capture(id: String) {
        guard calibrated, let calibration else {
            status = "请先完成地面校准"
            return
        }
        guard trackingReady else {
            status = "AR 跟踪受限，请保持稳定"
            return
        }
        guard ids.contains(id) else {
            status = "当前布局不包含该声道"
            return
        }
        guard let frame = currentFrame else {
            status = "等待 AR 画面"
            return
        }

        let targets: [(ARRaycastQuery.Target, ARRaycastQuery.TargetAlignment)] = [
            (.estimatedPlane, .any),
            (.existingPlaneGeometry, .vertical),
            (.estimatedPlane, .vertical),
            (.existingPlaneGeometry, .any),
        ]

        let worldPoint: SIMD3<Float>
        let source: String
        if let hit = firstRaycast(in: frame, targets: targets) {
            worldPoint = position(of: hit.worldTransform)
            source = "射线"
        } else if let depthPoint = centerDepthWorldPoint(in: frame) {
            worldPoint = depthPoint
            source = "LiDAR 深度"
        } else {
            status = "未命中音箱角点，请靠近或改用手动录入"
            return
        }

        let point = calibration.convert(worldPoint)
        let range = sqrt(point.x * point.x + point.z * point.z)
        guard point.x.isFinite, point.y.isFinite, point.z.isFinite,
              point.y >= 0.02, point.y <= 3.2,
              range >= 0.15, range <= 10 else {
            status = "角点超出有效范围，请重新对准"
            return
        }

        if let left = pendingLeft, left.id == id {
            guard let pose = makePose(id: id, left: left.point, right: point) else {
                pendingLeft = nil
                status = "右上角无效，请重新采集左上角"
                return
            }
            pendingLeft = nil
            manualPoses[id] = pose
            publishPoses(force: true)
            status = "\(id) 已手动定位，可继续下一只"
        } else {
            pendingLeft = PendingCorner(id: id, point: point)
            status = "已记录 \(id) 左上角（\(source)），请对准右上角"
        }
    }

    func stop() {
        generation &+= 1
        sessionRequested = false
        needsRestartOnForeground = false
        session.pause()
        pendingLeft = nil
        trackingReady = false
        resetCoordinatorThrottle()
        status = "AR 采集已停止"
    }

    fileprivate func attach(_ view: ARSCNView) {
        if sceneView !== view {
            sceneView = view
        }
        if view.session !== session {
            view.session = session
        }
    }

    fileprivate func detach(_ view: ARSCNView) {
        guard sceneView === view else {
            return
        }
        sceneView = nil
        if sessionRequested {
            session.pause()
            sessionRequested = false
            trackingReady = false
            pendingLeft = nil
            status = "AR 视图已释放"
        }
    }

    fileprivate func handle(frame: ARFrame) {
        guard sessionRequested, trackingReady else {
            return
        }

        let depthData = frame.sceneDepth ?? frame.smoothedSceneDepth
        if depthData != nil && !hasDepth {
            hasDepth = true
        }

        guard calibrated,
              let calibration,
              let depthData,
              !ids.isEmpty else {
            return
        }

        let orientation = currentOrientation()
        let viewSize = sceneView?.bounds.size ?? .zero
        guard let points = makeDepthPoints(
            frame: frame,
            depthData: depthData,
            calibration: calibration,
            viewSize: viewSize,
            orientation: orientation
        ) else {
            return
        }

        scanner.observe(
            time: Double(frame.timestamp),
            points: points,
            columns: Self.depthColumns,
            rows: Self.depthRows
        )
        updateScannedPoses(scanner.candidates(ids: ids))
    }

    fileprivate func handleTracking(_ state: ARCamera.TrackingState) {
        guard sessionRequested else {
            return
        }
        switch state {
        case .normal:
            trackingReady = true
            if calibrated {
                status = pendingLeft == nil
                    ? "跟踪正常，请对准音箱正面左上角"
                    : "已记录左上角，请对准右上角"
            } else {
                status = "跟踪正常，请对准正前方地面并校准"
            }
        case .notAvailable:
            trackingReady = false
            pendingLeft = nil
            status = "AR 跟踪不可用，请重新启动扫描"
        case .limited(let reason):
            trackingReady = false
            pendingLeft = nil
            switch reason {
            case .initializing:
                status = "正在初始化 AR，请缓慢移动手机"
            case .excessiveMotion:
                status = "手机移动过快，请保持稳定"
            case .insufficientFeatures:
                status = "环境特征不足，请对准有纹理的区域"
            case .relocalizing:
                status = "正在恢复 AR 跟踪，请回到校准位置"
            @unknown default:
                status = "AR 跟踪受限，请缓慢移动手机"
            }
        @unknown default:
            trackingReady = false
            pendingLeft = nil
            status = "AR 跟踪状态未知，请保持稳定"
        }
    }

    fileprivate func handleFailure(_ message: String) {
        guard sessionRequested else {
            return
        }
        generation &+= 1
        sessionRequested = false
        needsRestartOnForeground = false
        trackingReady = false
        pendingLeft = nil
        session.pause()
        resetScanState(keepCalibration: false)
        resetCoordinatorThrottle()
        status = "AR 会话失败：\(message)"
    }

    fileprivate func handleInterruption(_ interrupted: Bool) {
        guard sessionRequested else {
            return
        }
        pendingLeft = nil
        trackingReady = false
        if interrupted {
            status = "AR 会话被中断，返回后请重新校准"
        } else {
            resetScanState(keepCalibration: false)
            status = "AR 会话已恢复，请重新校准地面"
        }
    }

    @objc private func appDidEnterBackground() {
        guard sessionRequested else {
            return
        }
        session.pause()
        trackingReady = false
        pendingLeft = nil
        needsRestartOnForeground = true
        resetCoordinatorThrottle()
        status = "应用进入后台，AR 已暂停"
    }

    @objc private func appDidBecomeActive() {
        guard sessionRequested, needsRestartOnForeground else {
            return
        }
        needsRestartOnForeground = false
        resetScanState(keepCalibration: false)
        beginSession(resuming: true)
    }

    private func beginSession(resuming: Bool = false) {
        guard sessionRequested else {
            return
        }
        guard UIApplication.shared.applicationState == .active else {
            needsRestartOnForeground = true
            status = "返回前台后启动 AR 扫描"
            return
        }

        trackingReady = false
        needsRestartOnForeground = false
        resetCoordinatorThrottle()
        let configuration = makeConfiguration()
        session.run(
            configuration,
            options: [.resetTracking, .removeExistingAnchors]
        )
        if resuming {
            status = "正在恢复 AR，请重新校准地面"
        } else {
            status = hasDepth
                ? "正在启动 LiDAR 扫描…"
                : "正在启动平面与射线扫描…"
        }
    }

    private func handlePermissionDenied() {
        sessionRequested = false
        needsRestartOnForeground = false
        trackingReady = false
        pendingLeft = nil
        session.pause()
        self.ids = []
        hasDepth = false
        resetScanState(keepCalibration: false)
        resetCoordinatorThrottle()
        status = "相机权限不可用，请手动录入摆位"
    }

    private func resetCoordinatorThrottle() {
        (sceneView?.delegate as? CameraCoordinator)?.resetThrottle()
    }

    private func makeConfiguration() -> ARWorldTrackingConfiguration {
        let configuration = ARWorldTrackingConfiguration()
        configuration.worldAlignment = .gravity
        configuration.planeDetection = [.horizontal, .vertical]

        if ARWorldTrackingConfiguration.supportsFrameSemantics(.sceneDepth) {
            configuration.frameSemantics.insert(.sceneDepth)
            hasDepth = true
        } else if ARWorldTrackingConfiguration.supportsFrameSemantics(.smoothedSceneDepth) {
            configuration.frameSemantics.insert(.smoothedSceneDepth)
            hasDepth = true
        } else {
            hasDepth = false
        }

        if ARWorldTrackingConfiguration.supportsSceneReconstruction(.meshWithClassification) {
            configuration.sceneReconstruction = .meshWithClassification
        } else if ARWorldTrackingConfiguration.supportsSceneReconstruction(.mesh) {
            configuration.sceneReconstruction = .mesh
        }

        return configuration
    }

    private func resetScanState(keepCalibration: Bool) {
        if !keepCalibration {
            calibration = nil
            calibrated = false
        }
        scanner = DepthScanner()
        manualPoses.removeAll()
        scannedPoses.removeAll()
        pendingLeft = nil
        poses.removeAll()
    }

    private var currentFrame: ARFrame? {
        sceneView?.session.currentFrame ?? session.currentFrame
    }

    private func firstRaycast(
        in frame: ARFrame,
        targets: [(ARRaycastQuery.Target, ARRaycastQuery.TargetAlignment)]
    ) -> ARRaycastResult? {
        for (target, alignment) in targets {
            let query = frame.raycastQuery(
                from: Self.centerPoint,
                allowing: target,
                alignment: alignment
            )
            if let result = session.raycast(query).first {
                return result
            }
        }
        return nil
    }

    private func makePose(
        id: String,
        left: SIMD3<Float>,
        right: SIMD3<Float>
    ) -> SpeakerPose? {
        let dx = right.x - left.x
        let dz = right.z - left.z
        let width = sqrt(dx * dx + dz * dz)
        guard width >= 0.05, width <= 2.5 else {
            return nil
        }
        guard abs(right.y - left.y) <= 0.08 else {
            return nil
        }

        let midpoint = (left + right) * 0.5
        let range = sqrt(midpoint.x * midpoint.x + midpoint.z * midpoint.z)
        guard midpoint.x.isFinite, midpoint.y.isFinite, midpoint.z.isFinite,
              midpoint.y >= 0.02, midpoint.y <= 3.2,
              range >= 0.15, range <= 10 else {
            return nil
        }

        let edge = SIMD3<Float>(dx / width, 0, dz / width)
        var yaw = atan2f(-edge.z, edge.x) * 180 / Float.pi
        if yaw > 180 {
            yaw -= 360
        } else if yaw < -180 {
            yaw += 360
        }

        return SpeakerPose(
            id: id,
            x: midpoint.x,
            y: midpoint.y,
            z: midpoint.z,
            yaw: yaw
        )
    }

    private func centerDepthWorldPoint(in frame: ARFrame) -> SIMD3<Float>? {
        guard let depthData = frame.sceneDepth ?? frame.smoothedSceneDepth else {
            return nil
        }
        return withDepthBuffers(depthData) { buffers in
            buffers.worldPoint(frame: frame, imageX: 0.5, imageY: 0.5)
        }
    }

    private func makeDepthPoints(
        frame: ARFrame,
        depthData: ARDepthData,
        calibration: Calibration,
        viewSize: CGSize,
        orientation: UIInterfaceOrientation
    ) -> [SIMD3<Float>]? {
        let columns = Self.depthColumns
        let rows = Self.depthRows
        let viewport = validViewportSize(viewSize, orientation: orientation)
        let displayToImage = frame
            .displayTransform(for: orientation, viewportSize: viewport)
            .inverted()

        return withDepthBuffers(depthData) { buffers in
            var points = [SIMD3<Float>](
                repeating: SIMD3<Float>(repeating: .nan),
                count: columns * rows
            )

            for row in 0..<rows {
                let viewY = (CGFloat(row) + 0.5) / CGFloat(rows)
                for column in 0..<columns {
                    let viewX = (CGFloat(column) + 0.5) / CGFloat(columns)
                    let imagePoint = CGPoint(x: viewX, y: viewY).applying(displayToImage)
                    guard let worldPoint = buffers.worldPoint(
                        frame: frame,
                        imageX: imagePoint.x,
                        imageY: imagePoint.y
                    ) else {
                        continue
                    }

                    let localPoint = calibration.convert(worldPoint)
                    guard localPoint.x.isFinite,
                          localPoint.y.isFinite,
                          localPoint.z.isFinite else {
                        continue
                    }
                    points[row * columns + column] = localPoint
                }
            }
            return points
        }
    }

    private func withDepthBuffers<T>(
        _ depthData: ARDepthData,
        _ body: (DepthBuffers) -> T?
    ) -> T? {
        let depthMap = depthData.depthMap
        guard let confidenceMap = depthData.confidenceMap else {
            return nil
        }

        let depthFormat = CVPixelBufferGetPixelFormatType(depthMap)
        guard depthFormat == kCVPixelFormatType_DepthFloat32
            || depthFormat == kCVPixelFormatType_OneComponent32Float else {
            return nil
        }
        guard CVPixelBufferGetPixelFormatType(confidenceMap)
            == kCVPixelFormatType_OneComponent8 else {
            return nil
        }

        let depthWidth = CVPixelBufferGetWidth(depthMap)
        let depthHeight = CVPixelBufferGetHeight(depthMap)
        let depthRowBytes = CVPixelBufferGetBytesPerRow(depthMap)
        let confidenceWidth = CVPixelBufferGetWidth(confidenceMap)
        let confidenceHeight = CVPixelBufferGetHeight(confidenceMap)
        let confidenceRowBytes = CVPixelBufferGetBytesPerRow(confidenceMap)

        guard depthWidth > 0,
              depthHeight > 0,
              confidenceWidth > 0,
              confidenceHeight > 0,
              depthRowBytes >= depthWidth * MemoryLayout<Float>.size,
              confidenceRowBytes >= confidenceWidth else {
            return nil
        }

        guard CVPixelBufferLockBaseAddress(depthMap, .readOnly) == kCVReturnSuccess else {
            return nil
        }
        defer {
            CVPixelBufferUnlockBaseAddress(depthMap, .readOnly)
        }

        guard CVPixelBufferLockBaseAddress(confidenceMap, .readOnly) == kCVReturnSuccess else {
            return nil
        }
        defer {
            CVPixelBufferUnlockBaseAddress(confidenceMap, .readOnly)
        }

        guard let depthRaw = CVPixelBufferGetBaseAddress(depthMap),
              let confidenceRaw = CVPixelBufferGetBaseAddress(confidenceMap) else {
            return nil
        }

        let depthPointer = depthRaw.assumingMemoryBound(to: Float.self)
        let confidencePointer = confidenceRaw.assumingMemoryBound(to: UInt8.self)
        let buffers = DepthBuffers(
            depth: UnsafePointer(depthPointer),
            confidence: UnsafePointer(confidencePointer),
            depthWidth: depthWidth,
            depthHeight: depthHeight,
            depthStride: depthRowBytes / MemoryLayout<Float>.stride,
            confidenceWidth: confidenceWidth,
            confidenceHeight: confidenceHeight,
            confidenceStride: confidenceRowBytes
        )
        return body(buffers)
    }

    private func updateScannedPoses(_ candidates: [SpeakerPose]) {
        let allowed = Set(ids)
        var next: [String: SpeakerPose] = [:]
        for candidate in candidates where allowed.contains(candidate.id) {
            next[candidate.id] = candidate
        }
        guard !samePoseMap(next, scannedPoses) else {
            return
        }
        scannedPoses = next
        publishPoses()
    }

    private func publishPoses(force: Bool = false) {
        var merged: [SpeakerPose] = []
        merged.reserveCapacity(ids.count)
        for id in ids {
            if let manual = manualPoses[id] {
                merged.append(manual)
            } else if let scanned = scannedPoses[id] {
                merged.append(scanned)
            }
        }

        if !force,
           merged.count == poses.count,
           zip(merged, poses).allSatisfy({ samePose($0, $1) }) {
            return
        }
        poses = merged
    }

    private func samePoseMap(
        _ lhs: [String: SpeakerPose],
        _ rhs: [String: SpeakerPose]
    ) -> Bool {
        guard lhs.count == rhs.count else {
            return false
        }
        for (id, pose) in lhs {
            guard let other = rhs[id], samePose(pose, other) else {
                return false
            }
        }
        return true
    }

    private func samePose(_ lhs: SpeakerPose, _ rhs: SpeakerPose) -> Bool {
        guard lhs.id == rhs.id,
              abs(lhs.x - rhs.x) <= 0.002,
              abs(lhs.y - rhs.y) <= 0.002,
              abs(lhs.z - rhs.z) <= 0.002 else {
            return false
        }
        var yawDelta = abs(lhs.yaw - rhs.yaw)
        if yawDelta > 180 {
            yawDelta = 360 - yawDelta
        }
        return yawDelta <= 0.25
    }

    private func validViewportSize(
        _ size: CGSize,
        orientation: UIInterfaceOrientation
    ) -> CGSize {
        if size.width > 0, size.height > 0 {
            return size
        }
        switch orientation {
        case .landscapeLeft, .landscapeRight:
            return CGSize(width: 844, height: 390)
        default:
            return CGSize(width: 390, height: 844)
        }
    }

    private func currentOrientation() -> UIInterfaceOrientation {
        let orientation = sceneView?.window?.windowScene?.interfaceOrientation ?? .portrait
        return orientation == .unknown ? .portrait : orientation
    }

    private func position(of transform: simd_float4x4) -> SIMD3<Float> {
        let column = transform.columns.3
        return SIMD3<Float>(column.x, column.y, column.z)
    }

    private func normalizedYAxis(of transform: simd_float4x4) -> SIMD3<Float> {
        let column = transform.columns.1
        let axis = SIMD3<Float>(column.x, column.y, column.z)
        let length = simd_length(axis)
        return length > 0 ? axis / length : SIMD3<Float>(0, 1, 0)
    }
}

@MainActor
struct CameraView: UIViewRepresentable {
    @ObservedObject var camera: Camera

    func makeCoordinator() -> CameraCoordinator {
        CameraCoordinator(camera: camera)
    }

    func makeUIView(context: Context) -> ARSCNView {
        let view = ARSCNView(frame: .zero)
        view.backgroundColor = .black
        view.automaticallyUpdatesLighting = true
        view.session = camera.session
        view.delegate = context.coordinator
        camera.attach(view)
        return view
    }

    func updateUIView(_ uiView: ARSCNView, context: Context) {
        context.coordinator.camera = camera
        camera.attach(uiView)
    }

    static func dismantleUIView(
        _ uiView: ARSCNView,
        coordinator: CameraCoordinator
    ) {
        uiView.delegate = nil
        coordinator.camera?.detach(uiView)
    }
}

final class CameraCoordinator: NSObject, ARSCNViewDelegate {
    weak var camera: Camera?

    private let frameLock = NSLock()
    private var lastSubmittedTimestamp: TimeInterval = -.infinity
    private let minimumFrameInterval: TimeInterval = 0.1

    init(camera: Camera) {
        self.camera = camera
    }

    func resetThrottle() {
        frameLock.lock()
        lastSubmittedTimestamp = -.infinity
        frameLock.unlock()
    }

    func renderer(_ renderer: SCNSceneRenderer, updateAtTime time: TimeInterval) {
        guard let view = renderer as? ARSCNView,
              let frame = view.session.currentFrame else {
            return
        }

        frameLock.lock()
        let shouldSubmit = frame.timestamp - lastSubmittedTimestamp >= minimumFrameInterval
        if shouldSubmit {
            lastSubmittedTimestamp = frame.timestamp
        }
        frameLock.unlock()

        guard shouldSubmit else {
            return
        }
        Task { @MainActor [weak self] in
            self?.camera?.handle(frame: frame)
        }
    }

    func session(
        _ session: ARSession,
        cameraDidChangeTrackingState camera: ARCamera
    ) {
        let state = camera.trackingState
        Task { @MainActor [weak self] in
            self?.camera?.handleTracking(state)
        }
    }

    func session(_ session: ARSession, didFailWithError error: Error) {
        let message = error.localizedDescription
        Task { @MainActor [weak self] in
            self?.camera?.handleFailure(message)
        }
    }

    func sessionWasInterrupted(_ session: ARSession) {
        Task { @MainActor [weak self] in
            self?.camera?.handleInterruption(true)
        }
    }

    func sessionInterruptionEnded(_ session: ARSession) {
        Task { @MainActor [weak self] in
            self?.camera?.handleInterruption(false)
        }
    }
}

private struct Calibration {
    let origin: SIMD3<Float>
    let forward: SIMD3<Float>
    let right: SIMD3<Float>

    func convert(_ worldPoint: SIMD3<Float>) -> SIMD3<Float> {
        let delta = worldPoint - origin
        return SIMD3<Float>(
            simd_dot(delta, right),
            delta.y,
            -simd_dot(delta, forward)
        )
    }
}

private struct PendingCorner {
    let id: String
    let point: SIMD3<Float>
}

private struct DepthBuffers {
    let depth: UnsafePointer<Float>
    let confidence: UnsafePointer<UInt8>
    let depthWidth: Int
    let depthHeight: Int
    let depthStride: Int
    let confidenceWidth: Int
    let confidenceHeight: Int
    let confidenceStride: Int

    func worldPoint(
        frame: ARFrame,
        imageX: CGFloat,
        imageY: CGFloat
    ) -> SIMD3<Float>? {
        guard imageX >= 0, imageX < 1, imageY >= 0, imageY < 1 else {
            return nil
        }

        let depthX = pixelIndex(imageX, size: depthWidth)
        let depthY = pixelIndex(imageY, size: depthHeight)
        let confidenceX = pixelIndex(imageX, size: confidenceWidth)
        let confidenceY = pixelIndex(imageY, size: confidenceHeight)

        let confidenceRaw = confidence[confidenceY * confidenceStride + confidenceX]
        guard let confidenceLevel = ARConfidenceLevel(rawValue: Int(confidenceRaw)),
              confidenceLevel == .medium || confidenceLevel == .high else {
            return nil
        }

        let depthValue = depth[depthY * depthStride + depthX]
        guard depthValue.isFinite, depthValue > 0.05, depthValue < 20 else {
            return nil
        }

        let imageResolution = frame.camera.imageResolution
        guard imageResolution.width > 0, imageResolution.height > 0 else {
            return nil
        }
        let scaleX = Float(depthWidth) / Float(imageResolution.width)
        let scaleY = Float(depthHeight) / Float(imageResolution.height)
        let intrinsics = frame.camera.intrinsics
        let fx = intrinsics[0][0] * scaleX
        let fy = intrinsics[1][1] * scaleY
        let principalX = intrinsics[2][0] * scaleX
        let principalY = intrinsics[2][1] * scaleY
        guard fx.isFinite, fy.isFinite, fx != 0, fy != 0 else {
            return nil
        }

        let pixelX = Float(depthX) + 0.5
        let pixelY = Float(depthY) + 0.5
        let cameraRay = SIMD3<Float>(
            (pixelX - principalX) / fx,
            -(pixelY - principalY) / fy,
            -1
        ) * depthValue
        let world = frame.camera.transform * SIMD4<Float>(cameraRay, 1)
        let point = SIMD3<Float>(world.x, world.y, world.z)
        guard point.x.isFinite, point.y.isFinite, point.z.isFinite else {
            return nil
        }
        return point
    }

    private func pixelIndex(_ normalized: CGFloat, size: Int) -> Int {
        min(size - 1, max(0, Int(normalized * CGFloat(size))))
    }
}
