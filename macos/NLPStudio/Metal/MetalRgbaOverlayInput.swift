/// RGBA8 overlay texture (clipping / burn mask / spot visualization).
public struct MetalRgbaOverlayInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<UInt8>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [UInt8]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<UInt8>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
}
