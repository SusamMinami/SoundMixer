import XCTest
@testable import Scanner

final class ProtocolTests: XCTestCase {
    func testContract() throws {
        let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let fixture = try Data(contentsOf: root.appendingPathComponent("scripts/fixtures/arkit-room-scan-5.0.json"))
        let ref = try JSONDecoder().decode(RoomScan.self, from: fixture)
        let config = ScanConfig(layout: "5.0", channels: ref.speakers.map { ScanChannel(id: $0.id, label: $0.id) })
        let room = try XCTUnwrap(RoomScan(config: config, earHeight: ref.earHeight, speakers: ref.speakers.reversed()))
        XCTAssertEqual(room.speakers, ref.speakers)
        XCTAssertEqual(room.type, "room-scan")
        XCTAssertEqual(room.version, 1)
        XCTAssertNil(RoomScan(config: config, earHeight: 1, speakers: Array(ref.speakers.dropLast())))
        XCTAssertNil(RoomScan(config: config, earHeight: .nan, speakers: ref.speakers))
        XCTAssertFalse(SpeakerPose(id: "center", x: 0, y: 1, z: .nan, yaw: 0).valid)
    }
    func testPCM() {
        XCTAssertEqual(Array(PCM.packet(samples: [1], rate: 48000, sequence: 2)),
                       [67,80,77,84,2,0,0,0,128,187,0,0,1,0,0,0,0,0,128,63])
    }
}
