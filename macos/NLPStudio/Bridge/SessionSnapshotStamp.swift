import Foundation

struct SessionSnapshotStamp: Equatable, Sendable {
    var revision: UInt64
    var previewEpoch: UInt64
}
