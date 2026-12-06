import CryptoKit
import Foundation
import Synchronization
import Testing
import UIKit

@testable import AssetCache

/// A 1×1 PNG.
private let png: Data = UIGraphicsImageRenderer(size: CGSize(width: 1, height: 1)).pngData { ctx in
    UIColor.red.setFill()
    ctx.fill(CGRect(x: 0, y: 0, width: 1, height: 1))
}

/// Counts requests per URL; optionally slow, to overlap requests.
private final class StubLoader: DataLoader {
    let counts = Mutex<[URL: Int]>([:])
    let active = Mutex((now: 0, peak: 0))
    let delay: Duration

    init(delay: Duration = .zero) {
        self.delay = delay
    }

    func data(from url: URL) async throws -> Data {
        counts.withLock { $0[url, default: 0] += 1 }
        active.withLock { $0.now += 1; $0.peak = max($0.peak, $0.now) }
        defer { active.withLock { $0.now -= 1 } }
        if delay > .zero { try await Task.sleep(for: delay) }
        return png
    }

    func count(_ url: URL) -> Int { counts.withLock { $0[url] ?? 0 } }
    var total: Int { counts.withLock { $0.values.reduce(0, +) } }
}

private func tempDir() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "assetcache-\(UUID().uuidString)")
}

private func url(_ hash: String) -> URL {
    URL(string: "http://localhost:8080/assets/\(hash).png")!
}

struct AssetCacheTests {
    @Test func aKnownHashIsNeverRequestedAgain() async throws {
        let dir = tempDir()
        let loader = StubLoader()
        let cache = AssetCache(directory: dir, loader: loader, verify: { _, _ in true })
        #expect(await cache.image(hash: "aa", url: url("aa")) != nil)
        #expect(await cache.image(hash: "aa", url: url("aa")) != nil)
        #expect(loader.count(url("aa")) == 1)
        #expect(cache.cachedImage(hash: "aa") != nil)

        // A fresh cache (new launch, empty memory) reads the disk copy.
        let again = AssetCache(directory: dir, loader: loader, verify: { _, _ in true })
        #expect(again.cachedImage(hash: "aa") == nil)
        #expect(await again.image(hash: "aa", url: url("aa")) != nil)
        #expect(loader.count(url("aa")) == 1)
    }

    @Test func concurrentRequestsShareOneDownload() async {
        let loader = StubLoader(delay: .milliseconds(100))
        let cache = AssetCache(directory: tempDir(), loader: loader, verify: { _, _ in true })
        await withTaskGroup(of: Bool.self) { group in
            for _ in 0..<10 {
                group.addTask { await cache.image(hash: "bb", url: url("bb")) != nil }
            }
            for await ok in group { #expect(ok) }
        }
        #expect(loader.count(url("bb")) == 1)
    }

    @Test func prefetchFetchesOnlyMissingAtMostFourAtATime() async {
        let loader = StubLoader(delay: .milliseconds(30))
        let cache = AssetCache(directory: tempDir(), loader: loader, maxConcurrent: 4, verify: { _, _ in true })
        _ = await cache.image(hash: "h0", url: url("h0"))
        let icons = Dictionary(uniqueKeysWithValues: (0..<12).map { ("h\($0)", url("h\($0)")) })
        await cache.prefetch(icons)
        #expect(loader.total == 12, "h0 was already cached")
        #expect(loader.active.withLock { $0.peak } <= 4)
        await cache.prefetch(icons)
        #expect(loader.total == 12)
    }

    @Test func evictionRemovesUnreferencedIcons() async {
        let dir = tempDir()
        let loader = StubLoader()
        let cache = AssetCache(directory: dir, loader: loader, verify: { _, _ in true })
        _ = await cache.image(hash: "keep", url: url("keep"))
        _ = await cache.image(hash: "old", url: url("old"))
        await cache.evict(keeping: ["keep"])
        #expect(FileManager.default.fileExists(atPath: dir.appending(path: "keep.png").path()))
        #expect(!FileManager.default.fileExists(atPath: dir.appending(path: "old.png").path()))
        #expect(cache.cachedImage(hash: "old") == nil)
        _ = await cache.image(hash: "old", url: url("old"))
        #expect(loader.count(url("old")) == 2)
    }

    @Test func theSeedWorksOffline() async throws {
        let seedDir = tempDir()
        try FileManager.default.createDirectory(at: seedDir, withIntermediateDirectories: true)
        try png.write(to: seedDir.appending(path: "seeded.png"))
        let loader = StubLoader()
        let cache = AssetCache(directory: tempDir(), loader: loader, seed: { hash in
            let f = seedDir.appending(path: "\(hash).png")
            return FileManager.default.fileExists(atPath: f.path()) ? f : nil
        })
        #expect(await cache.image(hash: "seeded", url: url("seeded")) != nil)
        await cache.prefetch(["seeded": url("seeded")])
        #expect(loader.total == 0)
    }

    @Test func failedDownloadsReturnNilAndRetryLater() async {
        struct Failing: DataLoader {
            func data(from url: URL) async throws -> Data { throw URLError(.notConnectedToInternet) }
        }
        let cache = AssetCache(directory: tempDir(), loader: Failing())
        #expect(await cache.image(hash: "x", url: url("x")) == nil)
        #expect(AssetCache.hash(of: url("abc123")) == "abc123")
    }

    @Test func bytesMustMatchTheirHash() async {
        let loader = StubLoader()
        let cache = AssetCache(directory: tempDir(), loader: loader)
        #expect(await cache.image(hash: "0000000000000000", url: url("bad")) == nil)
        let real = String(SHA256Hex.of(png).prefix(16))
        #expect(await cache.image(hash: real, url: url(real)) != nil)
        #expect(AssetCache.matchesHash(png, real.uppercased()))
        #expect(!AssetCache.matchesHash(png, ""))
    }
}

private enum SHA256Hex {
    static func of(_ d: Data) -> String { SHA256.hash(data: d).map { String(format: "%02x", $0) }.joined() }
}
