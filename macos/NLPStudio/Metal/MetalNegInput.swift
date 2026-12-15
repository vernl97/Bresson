/// RGBA32F negative densities, row-major top-to-bottom (Rust `NegData`).
public struct MetalNegInput: Sendable {
    public var id: UInt64; public var width: UInt32; public var height: UInt32; public var texels: MetalTexelBuffer<Float>
    public init(id: UInt64, width: UInt32, height: UInt32, texels: [Float]) { self.id = id; self.width = width; self.height = height; self.texels = MetalTexelBuffer(texels) }
    public init(id: UInt64, width: UInt32, height: UInt32, texels: MetalTexelBuffer<Float>) { self.id = id; self.width = width; self.height = height; self.texels = texels }
}
