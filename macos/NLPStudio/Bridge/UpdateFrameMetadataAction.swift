import Foundation

struct UpdateFrameMetadataAction: Encodable {
    var kind = "update_frame_metadata"
    var index: Int
    var metadata: WireFilmMetadata
}
