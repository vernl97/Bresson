/// Array- or FFI-lease-backed texel storage. Leased storage pins the Rust
/// allocation until this object deallocates, after which Metal has copied the
/// bytes into its own shared buffer (no intermediate Swift array).
public final class MetalTexelBuffer<Element>: @unchecked Sendable {
    public let count: Int
    private let pointer: UnsafeRawPointer?
    private let array: [Element]?
    private let release: (() -> Void)?

    public init(_ array: [Element]) {
        self.count = array.count
        self.pointer = nil
        self.array = array
        self.release = nil
    }

    public init(pointer: UnsafeRawPointer, count: Int, release: @escaping () -> Void) {
        self.count = count
        self.pointer = pointer
        self.array = nil
        self.release = release
    }

    public func withUnsafeBytes<R>(_ body: (UnsafeRawBufferPointer) throws -> R) rethrows -> R {
        if let pointer {
            return try body(UnsafeRawBufferPointer(start: pointer, count: count * MemoryLayout<Element>.stride))
        }
        if let array {
            return try array.withUnsafeBufferPointer { buf in
                try body(UnsafeRawBufferPointer(start: buf.baseAddress, count: buf.count * MemoryLayout<Element>.stride))
            }
        }
        return try body(UnsafeRawBufferPointer(start: nil, count: 0))
    }

    deinit { release?() }
}
