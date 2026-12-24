import GameContent

/// Held items by category (content order), then by name: the inventory's grouping, also used
/// by a skill's Items tab (filtered to that skill).
public struct ItemGroup: Identifiable, Equatable, Sendable {
    public let category: String
    public let items: [Stack]
    public var id: String { category }

    public struct Stack: Equatable, Sendable {
        public let key: String
        public let qty: Int64

        public init(key: String, qty: Int64) {
            self.key = key
            self.qty = qty
        }
    }
}

@MainActor
public enum ItemGroups {
    /// Non-empty stacks by category; only `category` when given.
    public static func groups(_ snapshot: PlayerSnapshot, content: ContentStore, category: String? = nil) -> [ItemGroup] {
        let held = snapshot.inventory.filter { $0.value > 0 }
        let order = content.categories.map(\.key)
        let byCat = Dictionary(grouping: held.keys) { content.categoryOf($0) }
        return byCat.keys
            .filter { category == nil || $0 == category }
            .sorted { (order.firstIndex(of: $0) ?? .max, $0) < (order.firstIndex(of: $1) ?? .max, $1) }
            .map { cat in
                ItemGroup(
                    category: cat,
                    items: (byCat[cat] ?? []).sorted { content.name($0) < content.name($1) }
                        .map { ItemGroup.Stack(key: $0, qty: held[$0] ?? 0) })
            }
    }
}

/// One skill's items, by type (their first content tag: ore, bar, gem…). Types come from the
/// content, so new ones need no app change.
public struct ItemType: Identifiable, Equatable, Sendable {
    /// The tag, `""` for items without one.
    public let tag: String
    public let items: [ItemGroup.Stack]
    public var id: String { tag }
}

public enum ItemOrder: String, CaseIterable, Sendable {
    case name, amount, value
}

extension ItemGroups {
    /// The held items of `category` whose name contains `search`, by type (in the order the
    /// content lists them), each type sorted by `order`.
    public static func types(
        _ snapshot: PlayerSnapshot, content: ContentStore, category: String, search: String = "", order: ItemOrder = .name
    ) -> [ItemType] {
        let defs = content.items.filter { $0.category == category }
        var tags: [String] = []
        var byTag: [String: [ItemDef]] = [:]
        for d in defs {
            let tag = d.tags.first ?? ""
            if byTag[tag] == nil { tags.append(tag) }
            guard snapshot.qty(d.key) > 0, search.isEmpty || d.name.localizedCaseInsensitiveContains(search) else {
                byTag[tag, default: []] += []
                continue
            }
            byTag[tag, default: []].append(d)
        }
        return tags.compactMap { tag in
            let items = (byTag[tag] ?? []).sorted { a, b in
                switch order {
                case .name: a.name < b.name
                case .amount: (snapshot.qty(b.key), a.name) < (snapshot.qty(a.key), b.name)
                case .value: (b.goldValue, a.name) < (a.goldValue, b.name)
                }
            }
            return items.isEmpty ? nil : ItemType(tag: tag, items: items.map { .init(key: $0.key, qty: snapshot.qty($0.key)) })
        }
    }
}
