import Foundation

struct DetectCropReply: Decodable {
    var crop: [Float]
    var straighten: Float
}
