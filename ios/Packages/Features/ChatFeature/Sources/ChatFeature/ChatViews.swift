import DesignSystem
import SwiftUI
import UIKit

public struct ChatView: View {
    @Bindable var model: ChatModel
    let myUserID: String?
    let onVerifyEmail: () -> Void
    /// Sends a friend request to a username and returns the line to show (the app wires it to
    /// FriendsFeature; features don't import each other). `nil` hides "Add friend".
    let onAddFriend: ((String) async -> String)?
    @State private var reporting: ChatLine?
    @State private var showMutes = false
    @FocusState private var focused: Bool

    public init(
        model: ChatModel, myUserID: String?, onVerifyEmail: @escaping () -> Void,
        onAddFriend: ((String) async -> String)? = nil
    ) {
        self.model = model
        self.myUserID = myUserID
        self.onVerifyEmail = onVerifyEmail
        self.onAddFriend = onAddFriend
    }

    private func copy(_ line: ChatLine) {
        UIPasteboard.general.string = line.body
        model.notice = String(localized: "Message copied.")
    }

    private func addFriend(_ line: ChatLine) {
        guard let onAddFriend else { return }
        Task { model.notice = await onAddFriend(line.username) }
    }

    private func isMine(_ l: ChatLine) -> Bool { l.userID.lowercased() == myUserID?.lowercased() }

    public var body: some View {
        VStack(spacing: 0) {
            ScrollViewReader { proxy in
                GameScroll(spacing: 10) {
                    if model.hasOlder {
                        Button("Load older messages") { Task { await model.loadOlder() } }
                            .buttonStyle(.game(wide: true))
                    }
                    if !model.loaded && model.error == nil { LoadingRows() }
                    if model.loaded && model.lines.isEmpty {
                        EmptyState("No messages yet", glyph: .chat, message: "Say hello!")
                    }
                    ForEach(model.lines) { line in
                        MessageRow(line: line, mine: isMine(line))
                            .id(line.id)
                            .contextMenu {
                                Button { copy(line) } label: { Label("Copy", systemImage: "doc.on.doc") }
                                if !isMine(line) {
                                    if onAddFriend != nil {
                                        Button { addFriend(line) } label: { Label("Add \(line.username) as a friend", systemImage: "person.badge.plus") }
                                    }
                                    Button { Task { await model.mute(line) } } label: { Label("Mute \(line.username)", systemImage: "speaker.slash") }
                                    Button(role: .destructive) { reporting = line } label: { Label("Report", systemImage: "flag") }
                                }
                            }
                            .accessibilityActions {
                                Button("Copy message") { copy(line) }
                                if !isMine(line) {
                                    if onAddFriend != nil {
                                        Button("Add \(line.username) as a friend") { addFriend(line) }
                                    }
                                    Button("Mute \(line.username)") { Task { await model.mute(line) } }
                                    Button("Report message") { reporting = line }
                                }
                            }
                    }
                }
                .defaultScrollAnchor(.bottom)
                // Drag the messages down, or tap them, to put the keyboard away. Simultaneous, so
                // buttons and the long-press menu still work.
                .simultaneousGesture(TapGesture().onEnded { focused = false })
                .onChange(of: model.lines.last?.id) { _, id in
                    if let id { withAnimation { proxy.scrollTo(id, anchor: .bottom) } }
                }
            }
            VStack(spacing: 6) {
                if let n = model.notice {
                    Text(verbatim: n).font(.game(.caption)).foregroundStyle(Palette.success)
                }
                if let e = model.error {
                    ErrorBanner(e)
                    if model.needsVerifiedEmail { Button("Verify your email", action: onVerifyEmail).buttonStyle(.game(wide: true)) }
                }
                HStack(alignment: .bottom, spacing: 8) {
                    GlyphButton("Muted players", .sound) { showMutes = true }
                    TextField("Message", text: $model.draft, prompt: Text("Message").foregroundStyle(Palette.placeholder), axis: .vertical)
                        .lineLimit(1...4)
                        .focused($focused)
                        .fieldStyle()
                        .accessibilityIdentifier("chat.input")
                    GlyphButton("Send", .send) { Task { await model.send() } }
                    .disabled(!model.canSend)
                    .accessibilityIdentifier("chat.send")
                }
                if model.draft.count > model.maxLength - 50 {
                    Text(verbatim: "\(model.draft.count)/\(model.maxLength)")
                        .font(.digits(.caption2))
                        .foregroundStyle(model.draft.count > model.maxLength ? Palette.danger : Palette.textSecondary)
                        .frame(maxWidth: .infinity, alignment: .trailing)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .frame(maxWidth: 720)
            .frame(maxWidth: .infinity)
            .background(Palette.ironDark)
        }
        .task { if !model.loaded { await model.reload() } }
        .sheet(item: $reporting) { line in ReportSheet(line: line, model: model).gameSheet([.medium, .large]) }
        .sheet(isPresented: $showMutes) { MutesSheet(model: model).gameSheet([.medium, .large]) }
    }
}

/// A note pinned to the board: the player's own are lit and sit on the right.
struct MessageRow: View {
    let line: ChatLine
    let mine: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                // User content: always verbatim (no markdown, no links; IOS §7).
                Text(verbatim: line.username).font(Typography.display(14, relativeTo: .caption))
                    .foregroundStyle(mine ? Palette.accentLight : CategoryColor.color(for: line.username))
                if let level = line.level {
                    Text("Lv \(level)").font(.digits(.caption2)).foregroundStyle(Palette.textSecondary)
                }
                Text(line.at, style: .time).font(.game(.caption2)).foregroundStyle(Palette.textSecondary)
            }
            Text(verbatim: line.body)
                // No `.textSelection`: it brings the system edit menu (Ask Siri, …). "Copy" is
                // in the message's long-press menu instead.
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .plate(mine ? .wood : .well, step: 3)
        .padding(mine ? .leading : .trailing, 40)
        .frame(maxWidth: .infinity, alignment: mine ? .trailing : .leading)
        .accessibilityElement(children: .combine)
    }
}

struct ReportSheet: View {
    let line: ChatLine
    let model: ChatModel
    @Environment(\.dismiss) private var dismiss
    @State private var reason = "spam"
    @State private var note = ""
    @State private var sending = false

    var body: some View {
        GameScreen(Text("Report message")) {
            Button("Cancel") { dismiss() }.buttonStyle(.game())
        } content: {
            GameSection(text: Text(verbatim: line.username), style: .well) {
                Text(verbatim: line.body).foregroundStyle(Palette.textSecondary)
            }
            NotchedPicker(selection: $reason, [.init("spam", "Spam"), .init("abuse", "Abuse"), .init("other", "Other")])
            TextField("Note (optional)", text: $note, prompt: Text("Note (optional)").foregroundStyle(Palette.placeholder), axis: .vertical)
                .lineLimit(2...5)
                .padding(.vertical, 10)
                .fieldStyle()
            if let e = model.error { ErrorBanner(e) }
            PrimaryButton("Send report", isLoading: sending) {
                Task {
                    sending = true
                    let ok = await model.report(line, reason: reason, note: String(note.prefix(300)))
                    sending = false
                    if ok { dismiss() }
                }
            }
        }
    }
}

struct MutesSheet: View {
    let model: ChatModel
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        GameScreen(Text("Muted players")) {
            Button("Close") { dismiss() }.buttonStyle(.game())
        } content: {
            if model.muted.isEmpty {
                EmptyState("Nobody is muted", glyph: .sound)
            }
            ForEach(model.muted, id: \.userId) { u in
                HStack {
                    Text(verbatim: u.username)
                    Spacer(minLength: 0)
                    Button("Unmute") { Task { await model.unmute(u) } }.buttonStyle(.game())
                }
                .panel(padding: 10)
            }
        }
    }
}
