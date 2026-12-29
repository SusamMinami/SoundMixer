import SwiftUI
import VisionKit
import AVFoundation
import Scanner

@main
struct TunerApp: App {
    var body: some Scene { WindowGroup { Console() } }
}

@MainActor
struct Console: View {
    @StateObject private var peer = Pairing()
    @StateObject private var mic = Microphone()
    @Environment(\.scenePhase) private var phase
    @State private var link = ""
    @State private var reading = false
    @State private var scanning = false
    @State private var authorized = false
    @State private var notice = ""

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    Label(peer.status, systemImage: peer.connected ? "link" : "desktopcomputer")
                        .foregroundStyle(.secondary)
                    if !peer.connected {
                        Button {
                            Task {
                                if await AVCaptureDevice.requestAccess(for: .video), DataScannerViewController.isAvailable {
                                    reading = true
                                } else { notice = "请允许使用相机或粘贴配对链接" }
                            }
                        } label: { Label("扫描电脑配对码", systemImage: "qrcode.viewfinder") }
                        .disabled(!DataScannerViewController.isSupported)
                        SecureField("或粘贴配对链接", text: $link)
                            .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                        if let url = URL(string: link), url.scheme == "https", let host = url.host {
                            Text("请确认二维码来自自己的电脑").font(.footnote)
                            Button("连接 " + host) {
                                notice = ""
                                peer.connect(url)
                                link = ""
                            }
                        }
                    } else {
                        if let config = peer.config, config.valid, !mic.enabled {
                            Divider()
                            Text(config.layout + " · 房间扫描").font(.title2.bold())
                            Button("开始环扫") { scanning = true }
                        }
                        if !authorized {
                            Button("以游客身份继续") {
                                do { try peer.sendText(["type":"guest-session"]) }
                                catch { notice = error.localizedDescription }
                            }
                        } else if !mic.enabled {
                            Button("开启麦克风并传送测量音频") {
                                Task { await mic.start(peer) }
                            }
                        }
                        Button("结束连接", role: .destructive) { disconnect() }
                    }
                    if !mic.status.isEmpty { Text(mic.status) }
                    if !notice.isEmpty { Text(notice).foregroundStyle(.secondary) }
                }.frame(maxWidth: .infinity, alignment: .leading).padding()
            }
            .navigationTitle("调音大师")
            .buttonStyle(.borderedProminent).buttonBorderShape(.roundedRectangle(radius: 0))
            .controlSize(.large)
        }
        .sheet(isPresented: $reading) {
            QRReader { text in
                reading = false
                link = text
                notice = text.hasPrefix("https://") ? "" : "无法读取配对码，请粘贴链接"
            }
        }
        .fullScreenCover(isPresented: $scanning) {
            if let config = peer.config {
                ScanScreen(config: config) { room in
                    try peer.send(room)
                    notice = "摆位已发送，请在电脑核对，再开启麦克风"
                }
            }
        }
        .onAppear {
            peer.onCommand = { command in
                if command["type"] as? String == "auth-context" {
                    authorized = command["signedIn"] as? Bool == true || command["isGuest"] as? Bool == true
                    if let error = command["error"] as? String { notice = error }
                }
                mic.handle(command)
            }
        }
        .onChange(of: peer.config) { _ in scanning = false }
        .onChange(of: peer.connected) { connected in
            if !connected { mic.stop(); authorized = false; scanning = false }
        }
        .onChange(of: phase) { if $0 == .background { disconnect() } }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)) { _ in
            if mic.enabled { disconnect(); notice = "音频中断，请重新配对" }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification)) { event in
            let reason = event.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt
            if mic.enabled && (reason == 1 || reason == 2) {
                disconnect()
                notice = "音频设备已更换，请重新配对"
            }
        }
    }

    private func disconnect() {
        mic.stop()
        peer.close()
        notice = ""
        scanning = false
        authorized = false
    }
}

@MainActor
struct ScanScreen: View {
    let config: ScanConfig
    let submit: (RoomScan) throws -> Void
    @Environment(\.dismiss) private var dismiss
    @StateObject private var camera = Camera()
    @State private var selected: String?
    @State private var ear = 115
    @State private var review: [SpeakerPose]?
    @State private var error = ""

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            CameraView(camera: camera).ignoresSafeArea()
            if review == nil {
                Color.clear.ignoresSafeArea().overlay {
                    Image(systemName: "plus.circle").font(.title).foregroundColor(.white).shadow(radius: 2)
                }
            }
            VStack {
                HStack {
                    Button("取消") { dismiss() }
                    Spacer()
                    Text("\(camera.poses.count) / \(config.channels.count)").monospacedDigit()
                }.padding().background(.black.opacity(0.68))
                Spacer()
                VStack(alignment: .leading, spacing: 12) {
                    if let review {
                        Text("核对摆位 · 点选重测").font(.headline)
                        ForEach(config.channels) { channel in
                            if let p = review.first(where: { $0.id == channel.id }) {
                                Button {
                                    selected = channel.id
                                    self.review = nil
                                } label: {
                                    HStack {
                                        Text(channel.label)
                                        Spacer()
                                        Text(String(format:"距 %.2f · 高 %.2f m · %.0f°", hypot(p.x,p.z),p.y,p.yaw))
                                    }.font(.footnote)
                                }
                            }
                        }
                        Stepper("耳高 \(ear) cm", value: $ear, in: 30...220)
                        Button("发送到电脑") {
                            guard let room = RoomScan(config: config, earHeight: Float(ear)/100, speakers: review) else {
                                error = "坐标超出范围，请重新采集"; return
                            }
                            do { try submit(room); dismiss() } catch { self.error = error.localizedDescription }
                        }.buttonStyle(.borderedProminent)
                        if !error.isEmpty { Text(error) }
                    } else {
                        Text(camera.status).font(.subheadline)
                        if !camera.calibrated {
                            Button("确认听音位正前方地面") { camera.calibrate() }.buttonStyle(.borderedProminent)
                        } else {
                            if camera.hasDepth { Text("缓慢环扫，保持箱顶和两侧入镜").font(.caption) }
                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack {
                                    ForEach(config.channels) { c in
                                        Button((camera.poses.contains { $0.id == c.id } ? "✓ " : "") + c.label) {
                                            selected = c.id
                                        }.padding(7).background(selected == c.id ? Color.blue : Color.gray.opacity(0.4))
                                    }
                                }
                            }
                            if let id = selected {
                                Button("采集正面上角 · 先左后右") { camera.capture(id: id) }.buttonStyle(.bordered)
                            }
                            if camera.poses.count == config.channels.count {
                                Button("核对结果") { review = camera.poses }.buttonStyle(.borderedProminent)
                            }
                        }
                    }
                }.frame(maxWidth:.infinity,alignment:.leading).padding().background(.black.opacity(0.82))
            }.foregroundColor(.white).buttonBorderShape(.roundedRectangle(radius: 0))
        }
        .onAppear { camera.start(ids: config.channels.map(\.id)) }
        .onChange(of: camera.poses.map(\.id)) { ids in
            if selected == nil || ids.contains(selected ?? "") {
                selected = config.channels.first { !ids.contains($0.id) }?.id
            }
        }
        .onChange(of: camera.calibrated) { if !$0 { review = nil; selected = nil } else { selected = config.channels.first?.id } }
        .onDisappear { camera.stop() }
    }
}
