import Foundation

public final class DepthScanner {
    private struct Face {
        var x: Float
        var y: Float
        var z: Float
        var yaw: Float
        var width: Float
        var row: Int
        var count: Int
        var height: Float
    }

    private struct Track {
        var x: Float
        var y: Float
        var z: Float
        var yaw: Float
        var width: Float
        var height: Float
        var hits: Int
        var time: Double
    }

    private let lock = NSLock()
    private var tracks: [Track] = []
    private var lastTime = -Double.infinity

    public init() {}

    public func observe(time: Double, points: [SIMD3<Float>], columns: Int, rows: Int) {
        lock.lock()
        defer { lock.unlock() }

        guard time.isFinite,
              columns > 0,
              rows > 0,
              rows <= Int.max / columns,
              points.count == columns * rows
        else { return }

        guard time - lastTime >= 0.18 else { return }
        lastTime = time

        guard rows >= 3, columns >= 6,
              let viewAxis = horizontalViewAxis(points: points, columns: columns, rows: rows)
        else { return }

        var depths = [Float](repeating: .nan, count: points.count)
        for index in points.indices {
            let point = points[index]
            guard point.x.isFinite, point.y.isFinite, point.z.isFinite else { continue }
            depths[index] = point.x * viewAxis.x + point.z * viewAxis.z
        }

        var faces: [Face] = []
        for row in 2..<rows {
            let base = row * columns
            var a = 1

            while a < columns - 4 {
                let start = depths[base + a]
                guard start > 0.4,
                      start < 7,
                      depths[base + a - 1] > start + 0.11
                else {
                    a += 1
                    continue
                }

                var b = a
                while b < columns - 1,
                      abs(depths[base + b + 1] - depths[base + b]) < 0.08 {
                    b += 1
                }

                let end = depths[base + b]
                guard b - a >= 3,
                      b < columns - 1,
                      depths[base + b + 1] > end + 0.11
                else {
                    a += 1
                    continue
                }

                let center = (start + end) / 2
                let mid = (a + b) >> 1
                guard !(abs(depths[base + mid] - center) > 0.07) else {
                    a += 1
                    continue
                }

                let left = points[base + a]
                let right = points[base + b]
                let actualWidth = Float(
                    hypot(Double(right.x - left.x), Double(right.z - left.z))
                )

                // Extend the measured face by one pixel boundary when the
                // neighbouring rays are consistent with a pinhole projection.
                let rayLeft = rayBoundary(
                    points: points,
                    depths: depths,
                    first: base + a - 1,
                    second: base + a,
                    depth: start
                )
                let rayRight = rayBoundary(
                    points: points,
                    depths: depths,
                    first: base + b,
                    second: base + b + 1,
                    depth: end
                )
                var width = actualWidth
                if let rayLeft, let rayRight {
                    let extrapolatedWidth = Float(
                        hypot(
                            Double(rayRight.x - rayLeft.x),
                            Double(rayRight.z - rayLeft.z)
                        )
                    )
                    if extrapolatedWidth >= actualWidth,
                       extrapolatedWidth - actualWidth <= 0.2 {
                        width = extrapolatedWidth
                    }
                }

                let dx = right.x - left.x
                guard width >= 0.12,
                      width <= 1.25,
                      abs(left.y - right.y) <= 0.15
                else {
                    a += 1
                    continue
                }

                let x = (left.x + right.x) / 2
                let y = (left.y + right.y) / 2
                let z = (left.z + right.z) / 2
                let yaw = Float(
                    atan2(Double(left.z - right.z), Double(dx)) * 180 / Double.pi
                )

                if let index = faces.firstIndex(where: {
                    $0.row == row - 1
                        && Float(hypot(Double(x - $0.x), Double(z - $0.z))) < 0.12
                        && abs($0.width - width) < 0.14
                }) {
                    faces[index].row = row
                    faces[index].height = faces[index].y - y
                    faces[index].count += 1
                    let delta = angleDifference(yaw, from: faces[index].yaw)
                    faces[index].yaw += delta / Float(faces[index].count)
                } else {
                    let above = depths[base + mid - columns * 2]
                    guard above > center + 0.09,
                          y >= 0.15,
                          y <= 3
                    else {
                        a += 1
                        continue
                    }
                    faces.append(
                        Face(
                            x: x,
                            y: y,
                            z: z,
                            yaw: yaw,
                            width: width,
                            row: row,
                            count: 1,
                            height: 0
                        )
                    )
                }

                a = b + 1
            }
        }

        for face in faces {
            guard face.count >= 5,
                  face.height >= 0.14,
                  Float(hypot(Double(face.x), Double(face.z))) >= 0.45
            else { continue }

            if let index = tracks.firstIndex(where: { track in
                let dx = track.x - face.x
                let dy = track.y - face.y
                let dz = track.z - face.z
                let distance = sqrt(Double(dx * dx + dy * dy + dz * dz))
                let yawDifference = (Double(face.yaw) - Double(track.yaw)) * Double.pi / 180
                return distance < 0.16 && cos(yawDifference) > 0.94
            }) {
                guard tracks[index].time != time else { continue }
                tracks[index].hits += 1
                tracks[index].time = time
                let hits = Float(tracks[index].hits)
                tracks[index].x += (face.x - tracks[index].x) / hits
                tracks[index].y += (face.y - tracks[index].y) / hits
                tracks[index].z += (face.z - tracks[index].z) / hits
                tracks[index].width += (face.width - tracks[index].width) / hits
                tracks[index].height = max(tracks[index].height, face.height)
                let delta = angleDifference(face.yaw, from: tracks[index].yaw)
                tracks[index].yaw += delta / hits
            } else if tracks.count < 128 {
                tracks.append(
                    Track(
                        x: face.x,
                        y: face.y,
                        z: face.z,
                        yaw: face.yaw,
                        width: face.width,
                        height: face.height,
                        hits: 1,
                        time: time
                    )
                )
            }
        }
    }

    public func candidates(ids: [String]) -> [SpeakerPose] {
        lock.lock()
        defer { lock.unlock() }

        let bearings: [String: Double] = [
            "front-left": -30,
            "front-right": 30,
            "center": 0,
            "surround-left": -110,
            "surround-right": 110
        ]

        var used = Set<Int>()
        var result: [SpeakerPose] = []

        for id in ids {
            var matches: [Int] = []

            for (index, track) in tracks.enumerated() {
                guard !used.contains(index),
                      track.hits >= 4,
                      track.yaw.isFinite,
                      Float(hypot(Double(track.x), Double(track.z))) <= 10
                else { continue }

                let bearing = atan2(Double(track.x), Double(-track.z)) * 180 / Double.pi

                if id == "subwoofer" {
                    let aspect = track.height / track.width
                    guard track.y < 0.85,
                          track.width > 0.24,
                          aspect > 0.55,
                          aspect < 1.65
                    else { continue }
                } else {
                    guard let expected = bearings[id] else { continue }
                    let limit = id == "center" ? 13.0 : id.hasPrefix("front") ? 16.0 : 30.0
                    guard abs(bearing - expected) < limit else { continue }

                    if id == "center" {
                        guard track.width > 0.33,
                              track.height < track.width * 0.85
                        else { continue }
                    } else {
                        guard track.height > track.width * 1.1 else { continue }
                    }
                }

                matches.append(index)
            }

            guard let best = matches.max(by: {
                tracks[$0].hits < tracks[$1].hits
            }) else { continue }

            let ambiguous = matches.contains {
                $0 != best && Double(tracks[$0].hits) >= Double(tracks[best].hits) * 0.75
            }
            guard !ambiguous else { continue }

            used.insert(best)
            let track = tracks[best]
            result.append(
                SpeakerPose(
                    id: id,
                    x: track.x,
                    y: track.y,
                    z: track.z,
                    yaw: normalizedYaw(track.yaw)
                )
            )
        }

        return result
    }

    private func horizontalViewAxis(
        points: [SIMD3<Float>],
        columns: Int,
        rows: Int
    ) -> SIMD3<Float>? {
        var anyValid = false
        var centralSum = SIMD3<Float>(repeating: 0)
        let rowStart = max(0, rows * 2 / 5)
        let rowEnd = min(rows - 1, rows * 3 / 5)
        let columnStart = max(0, columns * 2 / 5)
        let columnEnd = min(columns - 1, columns * 3 / 5)

        for row in rowStart...rowEnd {
            let base = row * columns
            for column in columnStart...columnEnd {
                let point = points[base + column]
                guard isFinite(point) else { continue }
                anyValid = true
                let horizontalLength = Float(
                    hypot(Double(point.x), Double(point.z))
                )
                guard horizontalLength > 1e-4 else { continue }
                centralSum.x += point.x / horizontalLength
                centralSum.z += point.z / horizontalLength
            }
        }

        if horizontalLength(centralSum) > 1e-4 {
            return normalizeHorizontal(centralSum)
        }

        var allSum = SIMD3<Float>(repeating: 0)
        for point in points where isFinite(point) {
            let horizontalLength = Float(
                hypot(Double(point.x), Double(point.z))
            )
            guard horizontalLength > 1e-4 else { continue }
            allSum.x += point.x / horizontalLength
            allSum.z += point.z / horizontalLength
        }

        if horizontalLength(allSum) > 1e-4 {
            return normalizeHorizontal(allSum)
        }
        return anyValid ? SIMD3<Float>(0, 0, -1) : nil
    }

    private func rayBoundary(
        points: [SIMD3<Float>],
        depths: [Float],
        first: Int,
        second: Int,
        depth: Float
    ) -> SIMD3<Float>? {
        let firstDepth = depths[first]
        let secondDepth = depths[second]
        guard firstDepth.isFinite,
              secondDepth.isFinite,
              abs(firstDepth) > 1e-4,
              abs(secondDepth) > 1e-4
        else { return nil }

        let p1 = points[first]
        let p2 = points[second]
        let x = (p1.x / firstDepth + p2.x / secondDepth) * 0.5 * depth
        let z = (p1.z / firstDepth + p2.z / secondDepth) * 0.5 * depth
        guard x.isFinite, z.isFinite else { return nil }
        return SIMD3<Float>(x, 0, z)
    }

    private func isFinite(_ point: SIMD3<Float>) -> Bool {
        point.x.isFinite && point.y.isFinite && point.z.isFinite
    }

    private func horizontalLength(_ vector: SIMD3<Float>) -> Float {
        Float(hypot(Double(vector.x), Double(vector.z)))
    }

    private func normalizeHorizontal(_ vector: SIMD3<Float>) -> SIMD3<Float> {
        let magnitude = horizontalLength(vector)
        return SIMD3<Float>(vector.x / magnitude, 0, vector.z / magnitude)
    }

    private func angleDifference(_ angle: Float, from reference: Float) -> Float {
        let radians = Double(angle - reference) * Double.pi / 180
        return Float(atan2(sin(radians), cos(radians)) * 180 / Double.pi)
    }

    private func normalizedYaw(_ yaw: Float) -> Float {
        var value = (yaw + 540).truncatingRemainder(dividingBy: 360)
        if value < 0 { value += 360 }
        return value - 180
    }
}
