import Foundation
import Synchronization
import Testing

@testable import GameContent

private let sample = Data(
    #"""
    {"version":"v1","config":{"energy":{"max":100}},
     "entries":{"item":[{"key":"mining.stone","name":"Stone","category":"mining"}],
                "category":[{"key":"mining","name":"Mining"}]},
     "icons":{"mining.stone":"http://localhost:8080/assets/abc.png"}}
    """#.utf8)

private func dir() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "content-\(UUID().uuidString)")
}

@MainActor
struct ContentStoreTests {
    @Test func fetchesCachesAndLooksUp() async throws {
        let d = dir()
        let sentTags = Mutex<[String?]>([])
        let store = ContentStore(directory: d) { tag in
            sentTags.withLock { $0.append(tag) }
            return .bundle(sample, etag: "\"t1\"")
        }
        #expect(try await store.refresh())
        #expect(store.version == "v1")
        #expect(store.name("mining.stone") == "Stone")
        #expect(store.entry("mining.stone")?.category == "mining")
        #expect(store.entry("mining")?.kind == "category")
        #expect(store.name("category.mining") == "Mining", "icon keys carry the kind")
        #expect(store.entry("item.mining") == nil, "the prefix must match the kind")
        #expect(store.name("unknown.key") == "unknown.key")
        #expect(store.iconsByHash["abc"]?.lastPathComponent == "abc.png")
        #expect(store.entries(kind: "item").count == 1)
        #expect(sentTags.withLock { $0 } == [nil])

        // Next launch: disk first, then a conditional request; 304 keeps the cache.
        let next = ContentStore(directory: d) { tag in
            sentTags.withLock { $0.append(tag) }
            return .notModified
        }
        next.loadCached()
        #expect(next.version == "v1")
        #expect(try await !next.refresh())
        #expect(next.name("mining.stone") == "Stone")
        #expect(sentTags.withLock { $0 } == [nil, "\"t1\""])
    }

    @Test func noCacheMeansNoConditionalRequest() async throws {
        let d = dir()
        let first = ContentStore(directory: d) { _ in .bundle(sample, etag: "\"t1\"") }
        try await first.refresh()
        try FileManager.default.removeItem(at: d.appending(path: "content.json"))
        let seen = Mutex<String??>(.none)
        let store = ContentStore(directory: d) { tag in
            seen.withLock { $0 = .some(tag) }
            return .bundle(sample, etag: nil)
        }
        try await store.refresh()
        #expect(seen.withLock { $0 } == .some(nil))
    }

    @Test func corruptCacheIsDropped() async throws {
        let d = dir()
        try FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
        try Data("not json".utf8).write(to: d.appending(path: "content.json"))
        let store = ContentStore(directory: d) { _ in .notModified }
        store.loadCached()
        #expect(store.bundle == nil)
        #expect(!FileManager.default.fileExists(atPath: d.appending(path: "content.json").path()))
    }
}
