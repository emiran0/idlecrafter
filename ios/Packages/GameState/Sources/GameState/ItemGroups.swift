import GameContent

/// Held items by category (content order), then by name: the inventory's grouping, also used
/// by a skill's "Items" sheet (filtered to that skill).
public struct ItemGroup: Identifiable, Equatable, Sendable {
    public let category: String
    public let items: [Stack]
    public var id: String { category }

    public struct Stack: Equatable, Sendable {
        public let key: String
        public let qty: Int64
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
