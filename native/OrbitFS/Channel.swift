import FSKit
import Foundation

// A per-mount local binary channel. Only loopback addresses are accepted.
struct Channel {
  let port: UInt16
  let key: String
  let volumeName: String
  init?(_ resource: FSResource) {
    guard let url = (resource as? FSGenericURLResource)?.url,
      url.scheme == "orbitfs", url.host == "127.0.0.1",
      let value = url.port, let port = UInt16(exactly: value), port > 1024,
      url.lastPathComponent.count == 48, url.lastPathComponent.allSatisfy({ $0.isHexDigit })
    else { return nil }
    self.port = port
    key = url.lastPathComponent
    switch url.deletingLastPathComponent().lastPathComponent {
    case "1": volumeName = "Switch microSD"
    case "2": volumeName = "Switch 2 microSD"
    default: volumeName = "Orbit microSD"
    }
  }
  func call(
    _ op: String, _ path: [String], _ offset: Int64 = 0, _ count: Int = 0, body: Data = Data()
  ) throws -> Data {
    let fd = socket(AF_INET, SOCK_STREAM, 0)
    guard fd >= 0 else { throw POSIXError(.EIO) }
    let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
    defer { try? file.close() }
    var one: Int32 = 1
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, 4)
    var timeout = timeval(tv_sec: 120, tv_usec: 0)
    // Export and verified upload may each take minutes. The USB session
    // handles stalled transfers. A disconnected host closes this socket.
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
    if op != "read" && op != "commit" {
      setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout<timeval>.size))
    }
    var addr = sockaddr_in()
    addr.sin_family = sa_family_t(AF_INET)
    addr.sin_port = port.bigEndian
    addr.sin_addr.s_addr = INADDR_LOOPBACK.bigEndian
    let rc = withUnsafePointer(to: &addr) { p in
      p.withMemoryRebound(to: sockaddr.self, capacity: 1) {
        connect(fd, $0, socklen_t(MemoryLayout<sockaddr_in>.size))
      }
    }
    guard rc == 0 else { throw POSIXError(.ENXIO) }
    let request: [String: Any] = [
      "op": op, "path": path, "key": key, "offset": offset, "count": count, "bytes": body.count,
    ]
    var data = try JSONSerialization.data(withJSONObject: request)
    data.append(10)
    try file.write(contentsOf: data)
    if !body.isEmpty { try file.write(contentsOf: body) }
    func receive(_ size: Int) throws -> Data {
      var result = Data()
      while result.count < size {
        guard let chunk = try file.read(upToCount: size - result.count), !chunk.isEmpty else {
          throw POSIXError(.EIO)
        }
        result.append(chunk)
      }
      return result
    }
    let length = try receive(4).withUnsafeBytes {
      Int32(bigEndian: $0.loadUnaligned(as: Int32.self))
    }
    guard length >= 0, length <= 16_777_216 else {
      throw POSIXError(POSIXErrorCode(rawValue: -max(length, -255)) ?? .EIO)
    }
    return try receive(Int(length))
  }
}
