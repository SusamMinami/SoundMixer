import Foundation
import XCTest
@testable import Scanner

final class DepthTests: XCTestCase {
    private let columns = 96
    private let rows = 80

    func testSilhouettesRequireRepeatableObservationsAndPreserveMetricScale() {
        let scan = DepthScanner()
        let frame = makeFrame { column, row in
            let u = (Float(column) + 0.5) / Float(columns)
            let v = (Float(row) + 0.5) / Float(rows)
            let target = v > 0.5 && v < 0.78 && abs(abs(u - 0.5) - 0.29) < 0.04
            return target ? 2 : 4
        }

        for index in 0..<3 {
            scan.observe(
                time: Double(index) * 0.2,
                points: frame,
                columns: columns,
                rows: rows
            )
        }
        XCTAssertTrue(scan.candidates(ids: ["front-left", "front-right"]).isEmpty)

        scan.observe(time: 0.6, points: frame, columns: columns, rows: rows)
        let speakers = scan.candidates(ids: ["front-left", "front-right"])

        XCTAssertEqual(speakers.map(\.id), ["front-left", "front-right"])
        XCTAssertEqual(speakers[0].x, -1.1667, accuracy: 0.05)
        XCTAssertEqual(speakers[1].x, 1.1667, accuracy: 0.05)
        XCTAssertEqual(speakers[0].y, 1.2, accuracy: 0.05)
        XCTAssertEqual(speakers[0].z, -2, accuracy: 0.001)
        XCTAssertEqual(speakers[1].z, -2, accuracy: 0.001)
        XCTAssertEqual(speakers[0].yaw, 0, accuracy: 0.01)
        XCTAssertEqual(speakers[1].yaw, 0, accuracy: 0.01)
    }

    func testEmptyDepthAndFlatWallAreNotSpeakers() {
        for depth in [Float.nan, 2, 4] {
            let scan = DepthScanner()
            let frame = makeFrame { _, _ in depth }
            for index in 0..<8 {
                scan.observe(
                    time: Double(index) * 0.2,
                    points: frame,
                    columns: columns,
                    rows: rows
                )
            }
            XCTAssertTrue(scan.candidates(ids: ["front-left", "front-right"]).isEmpty)
        }
    }

    func testRotatedObservationCarriesSurfaceNormalIntoListenerCoordinates() {
        let scan = DepthScanner()
        let frame = makeFrame(cameraYawDegrees: 30) { column, row in
            let u = (Float(column) + 0.5) / Float(columns)
            let v = (Float(row) + 0.5) / Float(rows)
            let target = v > 0.5 && v < 0.78 && abs(u - 0.5) < 0.04
            return target ? 2 : 4
        }

        for index in 0..<5 {
            scan.observe(
                time: Double(index) * 0.2,
                points: frame,
                columns: columns,
                rows: rows
            )
        }

        let speakers = scan.candidates(ids: ["front-left", "front-right"])
        XCTAssertEqual(speakers.count, 1)
        XCTAssertEqual(speakers[0].id, "front-left")
        XCTAssertEqual(speakers[0].x, -1, accuracy: 0.02)
        XCTAssertEqual(speakers[0].z, -1.732, accuracy: 0.02)
        XCTAssertEqual(speakers[0].yaw, 30, accuracy: 0.02)
    }

    func testChannelShapeAndBearingFilters() {
        let centerScan = scanned(
            ids: ["center"],
            frame: makeFrame { column, row in
                let u = (Float(column) + 0.5) / Float(columns)
                let v = (Float(row) + 0.5) / Float(rows)
                return v > 0.47 && v < 0.59 && abs(u - 0.5) < 0.08 ? 2 : 4
            }
        )
        XCTAssertEqual(centerScan.map(\.id), ["center"])
        XCTAssertEqual(centerScan[0].x, 0, accuracy: 0.01)

        let subwooferScan = scanned(
            ids: ["subwoofer"],
            frame: makeFrame { column, row in
                let u = (Float(column) + 0.5) / Float(columns)
                let v = (Float(row) + 0.5) / Float(rows)
                return v > 0.62 && v < 0.74 && abs(u - 0.35) < 0.05 ? 2 : 4
            }
        )
        XCTAssertEqual(subwooferScan.map(\.id), ["subwoofer"])
        XCTAssertLessThan(subwooferScan[0].y, 0.85)

        let surroundScan = scanned(
            ids: ["surround-left"],
            frame: makeFrame(cameraYawDegrees: 110) { column, row in
                let u = (Float(column) + 0.5) / Float(columns)
                let v = (Float(row) + 0.5) / Float(rows)
                return v > 0.5 && v < 0.78 && abs(u - 0.5) < 0.04 ? 2 : 4
            }
        )
        XCTAssertEqual(surroundScan.map(\.id), ["surround-left"])
        XCTAssertEqual(surroundScan[0].yaw, 110, accuracy: 0.05)
    }

    func testAmbiguousTracksAreNotAssignedToAChannel() {
        let first = scanned(
            ids: ["front-left"],
            frame: makeFrame { column, row in
                let u = (Float(column) + 0.5) / Float(columns)
                let v = (Float(row) + 0.5) / Float(rows)
                return v > 0.5 && v < 0.78 && abs(u - 0.20) < 0.025 ? 2 : 4
            }
        )
        let second = scanned(
            ids: ["front-left"],
            frame: makeFrame { column, row in
                let u = (Float(column) + 0.5) / Float(columns)
                let v = (Float(row) + 0.5) / Float(rows)
                return v > 0.5 && v < 0.78 && abs(u - 0.32) < 0.025 ? 2 : 4
            }
        )
        XCTAssertEqual(first.map(\.id), ["front-left"])
        XCTAssertEqual(second.map(\.id), ["front-left"])

        let scan = DepthScanner()
        let frame = makeFrame { column, row in
            let u = (Float(column) + 0.5) / Float(columns)
            let v = (Float(row) + 0.5) / Float(rows)
            let target = v > 0.5 && v < 0.78
                && (abs(u - 0.20) < 0.025 || abs(u - 0.32) < 0.025)
            return target ? 2 : 4
        }

        for index in 0..<5 {
            scan.observe(
                time: Double(index) * 0.2,
                points: frame,
                columns: columns,
                rows: rows
            )
        }

        XCTAssertTrue(scan.candidates(ids: ["front-left"]).isEmpty)
    }

    func testInvalidGridsAndSubFrameIntervalsAreIgnored() {
        let scan = DepthScanner()
        let frame = makeFrame(cameraYawDegrees: 30) { column, row in
            let u = (Float(column) + 0.5) / Float(columns)
            let v = (Float(row) + 0.5) / Float(rows)
            return v > 0.5 && v < 0.78 && abs(u - 0.5) < 0.04 ? 2 : 4
        }

        scan.observe(time: 0, points: Array(frame.dropLast()), columns: columns, rows: rows)
        scan.observe(time: 0, points: frame, columns: columns, rows: rows)
        scan.observe(time: 0.1, points: frame, columns: columns, rows: rows)
        scan.observe(time: 0.2, points: frame, columns: columns, rows: rows)
        scan.observe(time: 0.3, points: frame, columns: columns, rows: rows)
        scan.observe(time: 0.4, points: frame, columns: columns, rows: rows)
        scan.observe(time: 0.5, points: frame, columns: columns, rows: rows)
        XCTAssertTrue(scan.candidates(ids: ["front-left"]).isEmpty)

        scan.observe(time: 0.6, points: frame, columns: columns, rows: rows)
        XCTAssertEqual(scan.candidates(ids: ["front-left"]).map(\.id), ["front-left"])
    }

    private func scanned(ids: [String], frame: [SIMD3<Float>]) -> [SpeakerPose] {
        let scan = DepthScanner()
        for index in 0..<5 {
            scan.observe(
                time: Double(index) * 0.2,
                points: frame,
                columns: columns,
                rows: rows
            )
        }
        return scan.candidates(ids: ids)
    }

    private func makeFrame(
        cameraYawDegrees: Float = 0,
        depth: (Int, Int) -> Float
    ) -> [SIMD3<Float>] {
        let yaw = Double(cameraYawDegrees) * Double.pi / 180
        let right = SIMD3<Float>(Float(cos(yaw)), 0, -Float(sin(yaw)))
        let forward = SIMD3<Float>(-Float(sin(yaw)), 0, -Float(cos(yaw)))
        let cameraHeight: Float = 1.2
        var points: [SIMD3<Float>] = []
        points.reserveCapacity(columns * rows)

        for row in 0..<rows {
            let v = (Float(row) + 0.5) / Float(rows)
            for column in 0..<columns {
                let d = depth(column, row)
                guard d.isFinite else {
                    points.append(SIMD3<Float>(repeating: .nan))
                    continue
                }
                let u = (Float(column) + 0.5) / Float(columns)
                let cameraX = (2 * u - 1) * d
                let cameraY = (1 - 2 * v) * d
                points.append(
                    SIMD3<Float>(
                        right.x * cameraX + forward.x * d,
                        cameraHeight + cameraY,
                        right.z * cameraX + forward.z * d
                    )
                )
            }
        }

        return points
    }
}
