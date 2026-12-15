import simd

/// Curve/look tables (Rust `ViewData`): `tables` = TABLE_LEN float4s, `look` =
/// strength/saturation/has-tables/identity, `out` = 3 output rows (luminance
/// weights in w), `localK` = print tone per stop of dodge & burn.
public struct MetalViewInput: Sendable {
    public var id: UInt64; public var tables: MetalTexelBuffer<SIMD4<Float>>; public var look: SIMD4<Float>
    public var out: [SIMD4<Float>]; public var localK: Float; public var lutMin: Float; public var lutMax: Float; public var lutSize: Float
    public init(id: UInt64, tables: [SIMD4<Float>], look: SIMD4<Float> = SIMD4(0, 1, 0, 1),
                out: [SIMD4<Float>] = [SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0)],
                localK: Float = 0, lutMin: Float = -0.5, lutMax: Float = 4.5, lutSize: Float = 8192) {
        self.init(id: id, tables: MetalTexelBuffer(tables), look: look, out: out, localK: localK,
                  lutMin: lutMin, lutMax: lutMax, lutSize: lutSize)
    }
    public init(id: UInt64, tables: MetalTexelBuffer<SIMD4<Float>>, look: SIMD4<Float> = SIMD4(0, 1, 0, 1),
                out: [SIMD4<Float>] = [SIMD4(1, 0, 0, 0), SIMD4(0, 1, 0, 0), SIMD4(0, 0, 1, 0)],
                localK: Float = 0, lutMin: Float = -0.5, lutMax: Float = 4.5, lutSize: Float = 8192) {
        self.id = id; self.tables = tables; self.look = look; self.out = out; self.localK = localK
        self.lutMin = lutMin; self.lutMax = lutMax; self.lutSize = lutSize
    }
}
