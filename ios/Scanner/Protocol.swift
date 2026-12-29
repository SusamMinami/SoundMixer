import Foundation

public struct SpeakerPose: Codable, Equatable, Identifiable {
    public let id: String
    public let x, y, z, yaw: Float
    public init(id: String, x: Float, y: Float, z: Float, yaw: Float) {
        self.id = id
        self.x = x
        self.y = y
        self.z = z
        self.yaw = yaw
    }
    public var valid: Bool {
        (0.15...10).contains(hypot(x,z)) && (0.02...3.2).contains(y) && (-180...180).contains(yaw)
    }
}

public struct ScanChannel: Codable, Identifiable, Equatable {
    public let id, label: String
    public init(id: String, label: String) { self.id = id; self.label = label }
}
public struct ScanConfig: Codable, Equatable {
    public let layout: String
    public let channels: [ScanChannel]
    public init(layout: String, channels: [ScanChannel]) { self.layout = layout; self.channels = channels }
    public var valid: Bool {
        let front = ["front-left","front-right"]
        let quad = front + ["surround-left","surround-right"]
        let layouts = ["2.0":front,"2.1":front + ["subwoofer"],"4.0":quad,
                       "5.0":quad + ["center"],"5.1":quad + ["center","subwoofer"]]
        return layouts[layout]?.sorted() == channels.map(\.id).sorted()
    }
}

public struct RoomScan: Codable {
    public let type: String
    public let version: Int
    public let layout: String
    public let earHeight: Float
    public let speakers: [SpeakerPose]
    public init?(config: ScanConfig, earHeight: Float, speakers: [SpeakerPose]) {
        guard config.valid, (0.3...2.2).contains(earHeight), speakers.allSatisfy(\.valid),
              speakers.map(\.id).sorted() == config.channels.map(\.id).sorted() else { return nil }
        self.type = "room-scan"
        self.version = 1
        self.layout = config.layout
        self.earHeight = earHeight
        self.speakers = config.channels.compactMap { c in speakers.first { $0.id == c.id } }
    }
}

public enum PCM {
    // The desktop reads a 16-byte little-endian header followed by mono Float32.
    public static func packet(samples: [Float], rate: UInt32, sequence: UInt32) -> Data {
        let header: [UInt32] = [0x544d5043, sequence, rate, UInt32(samples.count)]
        var data = header.map(\.littleEndian).withUnsafeBytes { Data($0) }
        samples.withUnsafeBytes { data.append(contentsOf: $0) }
        return data
    }
}
