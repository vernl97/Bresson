import Foundation

/// Rust `RollSummary` (src/session/types.rs): per-roll details for the
/// welcome screen's recent-rolls list, loaded asynchronously.
struct WireRollSummary: Codable, Equatable, Sendable {
    var loaded: Bool = false
    var exists: Bool = true
    var info: WireRollInfo? = nil
    var count: Int = 0
    var edited: UInt64? = nil
}

extension WireRollSummary {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        loaded = try c.decodeIfPresent(Bool.self, forKey: .loaded) ?? d.loaded
        exists = try c.decodeIfPresent(Bool.self, forKey: .exists) ?? d.exists
        info = try c.decodeIfPresent(WireRollInfo.self, forKey: .info)
        count = try c.decodeIfPresent(Int.self, forKey: .count) ?? d.count
        edited = try c.decodeIfPresent(UInt64.self, forKey: .edited)
    }
}

/// Rust `ProjectRow` (src/session/snapshot.rs): one recently opened roll.
struct WireProjectRow: Codable, Equatable, Sendable {
    var dir: String = ""
    var summary: WireRollSummary? = nil
    var cover_ids: [UInt64] = []
}

extension WireProjectRow {
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let d = Self()
        dir = try c.decodeIfPresent(String.self, forKey: .dir) ?? d.dir
        summary = try c.decodeIfPresent(WireRollSummary.self, forKey: .summary)
        cover_ids = try c.decodeIfPresent([UInt64].self, forKey: .cover_ids) ?? d.cover_ids
    }
}
