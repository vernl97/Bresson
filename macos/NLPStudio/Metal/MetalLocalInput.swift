/// R32F dodge & burn stops (Rust `LocalData`); `.none` is the 1x1 id 0 map.
public struct MetalLocalInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<Float>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [Float]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<Float>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
    public static let none = MetalLocalInput(id: 0, width: 1, height: 1, texels: [0])
}
