import DesignSystem
import GameContent
import GameState
import SwiftUI

/// The Items tab of a skill: what it has made, by type, with search, a type filter and sorting.
struct SkillItems: View {
    let category: String
    let snapshot: PlayerSnapshot
    let onOpen: (String) -> Void
    @Environment(ContentStore.self) private var content
    @State private var search = ""
    @State private var tag: String?
    @AppStorage("skill.items.order") private var order = ItemOrder.name

    var body: some View {
        let all = ItemGroups.types(snapshot, content: content, category: category)
        if all.isEmpty {
            EmptyState("No items yet", glyph: .bag, message: "What this skill makes shows up here.")
        } else {
            let found = ItemGroups.types(snapshot, content: content, category: category, search: search, order: order)
            // A type that ran out while it was chosen no longer filters.
            let chosen = all.contains { $0.tag == tag } ? tag : nil
            let shown = found.filter { chosen == nil || $0.tag == chosen }
            SearchField("Search items", text: $search)
            if all.count > 1 { filter(all, chosen) }
            AdaptiveStack(spacing: 10) {
                Text("Sort by").font(.game(.callout)).foregroundStyle(Palette.textSecondary)
                NotchedPicker(selection: $order, [.init(.name, "Name"), .init(.amount, "Amount"), .init(.value, "Value")])
                    .accessibilityIdentifier("skill.items.order")
            }
            if shown.isEmpty {
                EmptyState("Nothing found", glyph: .search)
            }
            ForEach(shown) { type in
                GameSection(text: Self.title(type.tag)) {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 76), spacing: 8, alignment: .top)], spacing: 12) {
                        ForEach(type.items, id: \.key) { item in
                            Button { onOpen(item.key) } label: { ItemSlot(key: item.key, qty: item.qty) }
                                .buttonStyle(.card)
                                .accessibilityIdentifier("skill.item.\(item.key)")
                                .tutorialHighlight("sell_items", "use_items", subjects: [item.key])
                        }
                    }
                }
            }
        }
    }

    private func filter(_ types: [ItemType], _ chosen: String?) -> some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                chip(Text("All"), on: chosen == nil) { tag = nil }
                ForEach(types) { t in
                    chip(Self.title(t.tag), on: chosen == t.tag) { tag = chosen == t.tag ? nil : t.tag }
                }
            }
        }
        .scrollIndicators(.hidden)
        .accessibilityIdentifier("skill.items.types")
    }

    private func chip(_ title: Text, on: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) { title }
            .buttonStyle(.game(on ? .primary : .secondary))
            .accessibilityAddTraits(on ? .isSelected : [])
    }

    /// Tags are the content's own words ("ore", "quest_material").
    static func title(_ tag: String) -> Text {
        if tag.isEmpty { return Text("Other") }
        let words = tag.replacingOccurrences(of: "_", with: " ")
        return Text(verbatim: words.prefix(1).uppercased() + words.dropFirst())
    }
}
