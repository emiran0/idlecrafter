import Core
import Foundation
import Observation

/// `GET /v1/content`: `{ version, config, entries: { <kind>: [...] }, icons: { <key>: url } }`.
public struct ContentBundle: Sendable, Codable, Equatable {
    public let version: String
    public let config: JSONValue
    public let entries: [String: [JSONValue]]
    public let icons: [String: URL]
}

/// One content entry (an item, a category, a monster…), looked up by key.
public struct ContentEntry: Sendable, Equatable {
    public let kind: String
    public let key: String
    public let raw: JSONValue

    public var name: String? { raw["name"]?.stringValue }
    public var category: String? { raw["category"]?.stringValue }
}

public enum ContentFetchResult: Sendable {
    case notModified
    case bundle(Data, etag: String?)
}

/// Fetches the bundle, sending the last `ETag` as `If-None-Match`. Supplied by the app.
public typealias ContentFetcher = @Sendable (_ etag: String?) async throws -> ContentFetchResult

/// Game content for every screen (IOS §5). Loads the cached bundle from disk first, then
/// refreshes it from the server. No game data lives in app code: everything is looked up here.
@MainActor
@Observable
public final class ContentStore {
    public private(set) var bundle: ContentBundle?
    @ObservationIgnored private var index: [String: ContentEntry] = [:]
    @ObservationIgnored private var etag: String?
    @ObservationIgnored private let directory: URL
    @ObservationIgnored private let fetcher: ContentFetcher

    public init(directory: URL, fetcher: @escaping ContentFetcher) {
        self.directory = directory
        self.fetcher = fetcher
    }

    private var bundleFile: URL { directory.appending(path: "content.json") }
    private var etagFile: URL { directory.appending(path: "content.etag") }

    public var version: String? { bundle?.version }

    /// The bundle from the last successful sync, if any.
    public func loadCached() {
        guard bundle == nil, let data = try? Data(contentsOf: bundleFile) else { return }
        do {
            apply(try JSONDecoder().decode(ContentBundle.self, from: data))
            etag = try? String(contentsOf: etagFile, encoding: .utf8)
        } catch {
            Log.content.error("cached content unreadable; will refetch")
            try? FileManager.default.removeItem(at: bundleFile)
            try? FileManager.default.removeItem(at: etagFile)
        }
    }

    /// Returns `true` when a new bundle arrived.
    @discardableResult
    public func refresh() async throws -> Bool {
        loadCached()
        switch try await fetcher(bundle == nil ? nil : etag) {
        case .notModified:
            return false
        case .bundle(let data, let newTag):
            let decoded = try JSONDecoder().decode(ContentBundle.self, from: data)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try data.write(to: bundleFile, options: .atomic)
            if let newTag {
                try newTag.write(to: etagFile, atomically: true, encoding: .utf8)
            } else {
                try? FileManager.default.removeItem(at: etagFile)
            }
            etag = newTag
            apply(decoded)
            Log.content.info("content \(decoded.version, privacy: .public) loaded")
            return true
        }
    }

    private func apply(_ b: ContentBundle) {
        var idx: [String: ContentEntry] = [:]
        // Sorted, so a key shared by two kinds resolves the same way every time.
        for kind in b.entries.keys.sorted() {
            for raw in b.entries[kind] ?? [] {
                guard let key = raw["key"]?.stringValue, idx[key] == nil else { continue }
                idx[key] = ContentEntry(kind: kind, key: key, raw: raw)
            }
        }
        index = idx
        bundle = b
    }

    // MARK: Lookups

    /// By key. Icon keys of some kinds carry the kind as a prefix (`category.mining`), so that
    /// form resolves too.
    public func entry(_ key: String) -> ContentEntry? {
        if let e = index[key] { return e }
        guard let dot = key.firstIndex(of: ".") else { return nil }
        let (kind, rest) = (String(key[..<dot]), String(key[key.index(after: dot)...]))
        return index[rest].flatMap { $0.kind == kind ? $0 : nil }
    }

    public func entries(kind: String) -> [ContentEntry] {
        (bundle?.entries[kind] ?? []).compactMap { raw in
            raw["key"]?.stringValue.map { ContentEntry(kind: kind, key: $0, raw: raw) }
        }
    }

    /// Display name, or the key itself when unknown.
    public func name(_ key: String) -> String { entry(key)?.name ?? key }

    public func iconURL(_ key: String) -> URL? { bundle?.icons[key] }

    /// Every icon by hash (for prefetch and eviction).
    public var iconsByHash: [String: URL] {
        Dictionary(
            (bundle?.icons.values ?? [:].values).map { ($0.deletingPathExtension().lastPathComponent, $0) },
            uniquingKeysWith: { a, _ in a })
    }
}
