import Core
import CryptoKit
import Foundation
import UIKit

/// Fetches bytes for a URL (`URLSession` in the app, a stub in tests).
public protocol DataLoader: Sendable {
    func data(from url: URL) async throws -> Data
}

public struct URLSessionDataLoader: DataLoader {
    let session: URLSession

    public init(session: URLSession = .shared) {
        self.session = session
    }

    public func data(from url: URL) async throws -> Data {
        let (data, response) = try await session.data(from: url)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw URLError(.badServerResponse)
        }
        return data
    }
}

/// `NSCache` is thread-safe but not marked `Sendable`.
private final class MemoryCache: @unchecked Sendable {
    let images = NSCache<NSString, UIImage>()
}

/// Pixel icons by content hash (IOS §6). A hash names one immutable PNG, so a file on disk is
/// never fetched again. Order: memory → disk → bundled seed → network (one download per hash
/// at a time).
public actor AssetCache {
    public let directory: URL
    private let loader: any DataLoader
    private let seed: @Sendable (String) -> URL?
    private let maxConcurrent: Int
    private let verify: @Sendable (Data, String) -> Bool
    private nonisolated let memory = MemoryCache()
    private var inFlight: [String: Task<UIImage?, Never>] = [:]

    /// - Parameters:
    ///   - directory: e.g. `Library/Caches/icons`.
    ///   - seed: the app's bundled `<hash>.png`, for an offline first launch.
    ///   - verify: checks downloaded bytes against their hash (tests may relax it).
    public init(
        directory: URL, loader: any DataLoader, maxConcurrent: Int = 4,
        seed: @escaping @Sendable (String) -> URL? = { _ in nil },
        verify: @escaping @Sendable (Data, String) -> Bool = AssetCache.matchesHash
    ) {
        self.verify = verify
        self.directory = directory
        self.loader = loader
        self.maxConcurrent = max(1, maxConcurrent)
        self.seed = seed
        try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    }

    /// The hash is the last path component without `.png`: `…/assets/<hash>.png`.
    public static func hash(of url: URL) -> String {
        url.deletingPathExtension().lastPathComponent
    }

    /// The server names icons by the first 16 hex characters of their SHA-256 (D13). A file
    /// that doesn't match (a captive portal's image, a truncated download) is never cached.
    public static func matchesHash(_ data: Data, _ hash: String) -> Bool {
        let digest = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        return !hash.isEmpty && digest.hasPrefix(hash.lowercased())
    }

    /// Already in memory: lets views draw without a placeholder flash.
    public nonisolated func cachedImage(hash: String) -> UIImage? {
        memory.images.object(forKey: hash as NSString)
    }

    public func image(hash: String, url: URL) async -> UIImage? {
        if let hit = cachedImage(hash: hash) { return hit }
        if let local = loadLocal(hash) { return local }
        if let running = inFlight[hash] { return await running.value }
        let task = Task { await download(hash: hash, url: url) }
        inFlight[hash] = task
        let image = await task.value
        inFlight[hash] = nil
        return image
    }

    /// Downloads the icons not on disk yet, `maxConcurrent` at a time.
    public func prefetch(_ icons: [String: URL]) async {
        let missing = icons.filter { !hasLocal($0.key) }
        guard !missing.isEmpty else { return }
        Log.assets.info("prefetching \(missing.count, privacy: .public) icon(s)")
        var queue = missing.makeIterator()
        await withTaskGroup(of: Void.self) { group in
            for _ in 0..<maxConcurrent {
                guard let (hash, url) = queue.next() else { break }
                group.addTask { _ = await self.image(hash: hash, url: url) }
            }
            while await group.next() != nil {
                guard let (hash, url) = queue.next() else { continue }
                group.addTask { _ = await self.image(hash: hash, url: url) }
            }
        }
    }

    /// After a successful content sync: deletes cached icons no longer referenced.
    public func evict(keeping hashes: Set<String>) {
        let files = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        var removed = 0
        for file in files where file.pathExtension == "png" && !hashes.contains(Self.hash(of: file)) {
            try? FileManager.default.removeItem(at: file)
            memory.images.removeObject(forKey: Self.hash(of: file) as NSString)
            removed += 1
        }
        if removed > 0 {
            Log.assets.info("evicted \(removed, privacy: .public) icon(s)")
        }
    }

    // MARK: Private

    private func file(_ hash: String) -> URL {
        directory.appending(path: "\(hash).png")
    }

    private func hasLocal(_ hash: String) -> Bool {
        FileManager.default.fileExists(atPath: file(hash).path()) || seed(hash) != nil
    }

    private func loadLocal(_ hash: String) -> UIImage? {
        for url in [file(hash), seed(hash)].compactMap(\.self) {
            if let data = try? Data(contentsOf: url), let image = UIImage(data: data) {
                memory.images.setObject(image, forKey: hash as NSString)
                return image
            }
        }
        return nil
    }

    private func download(hash: String, url: URL) async -> UIImage? {
        do {
            let data = try await loader.data(from: url)
            guard verify(data, hash), let image = UIImage(data: data) else {
                Log.assets.error("icon rejected: content doesn't match its hash")
                return nil
            }
            try data.write(to: file(hash), options: .atomic)
            memory.images.setObject(image, forKey: hash as NSString)
            return image
        } catch {
            Log.assets.error("icon download failed")
            return nil
        }
    }
}
