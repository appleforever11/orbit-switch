import FSKit
import Foundation

@main struct OrbitExtension: UnaryFileSystemExtension {
  let fileSystem = OrbitSystem()
}

final class OrbitSystem: FSUnaryFileSystem, FSUnaryFileSystemOperations {
  let id = FSContainerIdentifier()
  func probeResource(resource: FSResource) async throws -> FSProbeResult {
    guard let channel = Channel(resource) else { return .notRecognized }
    return .recognized(name: channel.volumeName, containerID: id)
  }
  func loadResource(resource: FSResource, options: FSTaskOptions) async throws -> FSVolume {
    guard let channel = Channel(resource) else { throw POSIXError(.EINVAL) }
    let volume = try Volume(channel, id.volumeIdentifier)
    containerStatus = .ready
    return volume
  }
  func unloadResource(resource: FSResource, options: FSTaskOptions) async throws {}
}

struct Entry: Codable {
  let name: String
  let folder: Bool
  var size: UInt64
}

final class Node: FSItem {
  let path: [String]
  let id: FSItem.Identifier
  let parentID: FSItem.Identifier
  var pending = false
  var failed = false
  var entry: Entry
  let time = timespec(tv_sec: Darwin.time(nil), tv_nsec: 0)
  init(_ entry: Entry, _ id: FSItem.Identifier, _ parent: Node?) {
    self.path = (parent?.path ?? []) + (parent == nil ? [] : [entry.name])
    self.entry = entry
    self.id = id
    self.parentID = parent?.id ?? .parentOfRoot
    super.init()
  }
  var type: FSItem.ItemType { entry.folder ? .directory : .file }
  var attrs: FSItem.Attributes {
    let a = FSItem.Attributes()
    a.fileID = id
    a.parentID = parentID
    a.uid = getuid()
    a.gid = getgid()
    a.type = type
    a.mode = entry.folder ? 0o755 : 0o644
    a.linkCount = entry.folder ? 2 : 1
    a.size = entry.size
    a.allocSize = (entry.size + 4095) & ~4095
    a.modifyTime = time
    a.changeTime = time
    a.accessTime = time
    a.birthTime = time
    a.flags = 0
    return a
  }
}

final class Volume: FSVolume, FSVolume.Operations, FSVolume.ReadWriteOperations, FSVolume
    .OpenCloseOperations
{
  let channel: Channel
  let root = Node(Entry(name: "", folder: true, size: 0), .rootDirectory, nil)
  let maximumLinkCount = 1
  let maximumNameLength = 255
  let restrictsOwnershipChanges = true
  let truncatesLongNames = false
  let volumeStatistics = FSStatFSResult(fileSystemTypeName: "orbitfs")
  let supportedVolumeCapabilities = FSVolume.SupportedCapabilities()
  private let lock = NSLock()
  private var serial: UInt64 = 16
  private var nodes: [[String]: Node] = [:]
  private var cache: [[String]: (Date, [Node])] = [:]

  init(_ channel: Channel, _ id: FSVolume.Identifier) throws {
    self.channel = channel
    super.init(volumeID: id, volumeName: FSFileName(string: channel.volumeName))
    let info = try JSONDecoder().decode([UInt64].self, from: channel.call("info", []))
    guard info.count == 2 else { throw POSIXError(.EIO) }
    volumeStatistics.blockSize = 4096
    volumeStatistics.ioSize = 1_048_576
    volumeStatistics.totalBytes = info[0]
    volumeStatistics.availableBytes = info[1]
    volumeStatistics.freeBytes = info[1]
    volumeStatistics.usedBytes = info[0] - info[1]
    supportedVolumeCapabilities.caseFormat = .insensitiveCasePreserving
    supportedVolumeCapabilities.doesNotSupportSettingFilePermissions = true
    supportedVolumeCapabilities.supports64BitObjectIDs = true
  }
  func activate(options: FSTaskOptions) async throws -> FSItem { root }
  func deactivate(options: FSDeactivateOptions) async throws {}
  func mount(options: FSTaskOptions) async throws {}
  func unmount() async {}
  func synchronize(flags: FSSyncFlags) async throws {}
  func reclaimItem(_ item: FSItem) async throws {}
  func node(_ item: FSItem) throws -> Node {
    guard let n = item as? Node else { throw POSIXError(.EINVAL) }
    return n
  }
  func children(_ item: FSItem) throws -> [Node] {
    let parent = try node(item)
    guard parent.entry.folder else { throw POSIXError(.ENOTDIR) }
    if let cached = cache[parent.path], cached.0.timeIntervalSinceNow > -2 { return cached.1 }
    let rows = try JSONDecoder().decode([Entry].self, from: channel.call("list", parent.path))
    let list = rows.map { entry -> Node in
      let path = parent.path + [entry.name]
      if let old = nodes[path], old.entry.folder == entry.folder {
        old.entry = entry
        return old
      }
      serial += 1
      let child = Node(entry, FSItem.Identifier(rawValue: serial)!, parent)
      nodes[path] = child
      return child
    }
    let result =
      list + nodes.values.filter { $0.pending && $0.parentID == parent.id && !list.contains($0) }
    cache[parent.path] = (Date(), result)
    return result
  }
  func attributes(_ request: FSItem.GetAttributesRequest, of item: FSItem) async throws
    -> FSItem.Attributes
  {
    try lock.withLock { try node(item).attrs }
  }
  func lookupItem(named name: FSFileName, inDirectory dir: FSItem) async throws -> (
    FSItem, FSFileName
  ) {
    try lock.withLock {
      guard let s = name.string, !s.hasPrefix("."),
        let child = try children(dir).first(where: {
          $0.entry.name.caseInsensitiveCompare(s) == .orderedSame
        })
      else { throw POSIXError(.ENOENT) }
      return (child, FSFileName(string: child.entry.name))
    }
  }
  func enumerateDirectory(
    _ dir: FSItem, startingAt cookie: FSDirectoryCookie, verifier: FSDirectoryVerifier,
    attributes: FSItem.GetAttributesRequest?, packer: FSDirectoryEntryPacker
  ) async throws -> FSDirectoryVerifier {
    try lock.withLock {
      for (i, child) in try children(dir).enumerated() where UInt64(i) >= cookie.rawValue {
        if !packer.packEntry(
          name: FSFileName(string: child.entry.name), itemType: child.type, itemID: child.id,
          nextCookie: FSDirectoryCookie(UInt64(i + 1)),
          attributes: attributes == nil ? nil : child.attrs)
        {
          break
        }
      }
      return FSDirectoryVerifier(1)
    }
  }
  func read(from item: FSItem, at offset: off_t, length: Int, into buffer: FSMutableFileDataBuffer)
    async throws -> Int
  {
    try lock.withLock {
      let n = try node(item)
      guard offset >= 0, length >= 0 else { throw POSIXError(.EINVAL) }
      let data = try channel.call("read", n.path, offset, min(length, 4_194_304))
      return buffer.withUnsafeMutableBytes { data.copyBytes(to: $0) }
    }
  }
  func openItem(_ item: FSItem, modes: FSVolume.OpenModes) async throws {
    try lock.withLock {
      let n = try node(item)
      if modes.contains(.write) {
        guard n.pending else { throw POSIXError(.EACCES) }
      }
    }
  }
  func closeItem(_ item: FSItem, modes: FSVolume.OpenModes) async throws {
    try lock.withLock {
      let n = try node(item)
      guard n.pending, !modes.contains(.write) else { return }
      defer { cache.removeAll() }
      if n.failed || n.entry.size == 0 {
        _ = try? channel.call("discard", n.path)
        nodes.removeValue(forKey: n.path)
        n.pending = false
        if n.failed { throw POSIXError(.EIO) }
        return
      }
      _ = try channel.call("commit", n.path, Int64(n.entry.size))
      n.pending = false
    }
  }
  func write(contents: Data, to item: FSItem, at offset: off_t) async throws -> Int {
    try lock.withLock {
      let n = try node(item)
      guard n.pending, !n.failed, offset >= 0 else { throw POSIXError(.EACCES) }
      do {
        for index in stride(from: 0, to: contents.count, by: 4_194_304) {
          let part = contents.subdata(in: index..<min(index + 4_194_304, contents.count))
          _ = try channel.call("write", n.path, offset + Int64(index), body: part)
        }
        n.entry.size = max(n.entry.size, UInt64(offset) + UInt64(contents.count))
        return contents.count
      } catch {
        n.failed = true
        throw error
      }
    }
  }
  func setAttributes(_ attrs: FSItem.SetAttributesRequest, on item: FSItem) async throws
    -> FSItem.Attributes
  {
    try lock.withLock {
      let n = try node(item)
      if attrs.isValid(.size) {
        guard attrs.size == n.entry.size else { throw POSIXError(.EACCES) }
        attrs.consumedAttributes.insert(.size)
      }
      return n.attrs
    }
  }
  func createItem(
    named name: FSFileName, type: FSItem.ItemType, inDirectory dir: FSItem,
    attributes: FSItem.SetAttributesRequest
  ) async throws -> (FSItem, FSFileName) {
    try lock.withLock {
      let parent = try node(dir)
      guard let s = name.string, !s.isEmpty, !s.hasPrefix("."), !s.lowercased().hasSuffix(".keys"),
        !s.contains("/"), !s.contains(":"), !s.contains("\\"), type == .file || type == .directory
      else { throw POSIXError(.EACCES) }
      guard
        try !children(dir).contains(where: {
          $0.entry.name.caseInsensitiveCompare(s) == .orderedSame
        })
      else { throw POSIXError(.EEXIST) }
      serial += 1
      let child = Node(
        Entry(name: s, folder: type == .directory, size: 0), FSItem.Identifier(rawValue: serial)!,
        parent)
      if type == .directory {
        _ = try channel.call("mkdir", child.path)
      } else {
        child.pending = true
      }
      nodes[child.path] = child
      cache.removeValue(forKey: parent.path)
      return (child, name)
    }
  }
  func removeItem(_ item: FSItem, named name: FSFileName, fromDirectory dir: FSItem) async throws {
    throw POSIXError(.EROFS)
  }
  func renameItem(
    _ item: FSItem, inDirectory dir: FSItem, named name: FSFileName, to newName: FSFileName,
    inDirectory dest: FSItem, overItem old: FSItem?
  ) async throws -> FSFileName { throw POSIXError(.EROFS) }
  func createLink(to item: FSItem, named name: FSFileName, inDirectory dir: FSItem) async throws
    -> FSFileName
  { throw POSIXError(.ENOTSUP) }
  func readSymbolicLink(_ item: FSItem) async throws -> FSFileName { throw POSIXError(.ENOTSUP) }
  func createSymbolicLink(
    named name: FSFileName, inDirectory dir: FSItem, attributes: FSItem.SetAttributesRequest,
    linkContents: FSFileName
  ) async throws -> (FSItem, FSFileName) { throw POSIXError(.ENOTSUP) }
}
