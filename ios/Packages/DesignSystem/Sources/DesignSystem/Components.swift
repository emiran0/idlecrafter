import SwiftUI

/// The main call to action of a screen.
public struct PrimaryButton: View {
    let title: LocalizedStringKey
    let isLoading: Bool
    let action: () -> Void

    public init(_ title: LocalizedStringKey, isLoading: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.isLoading = isLoading
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            ZStack {
                Text(title).opacity(isLoading ? 0 : 1)
                if isLoading { ProgressView() }
            }
            .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.glassProminent)
        .tint(Palette.accent)
        .disabled(isLoading)
        .accessibilityLabel(Text(title))
    }
}

/// An inline error message.
public struct ErrorBanner: View {
    let message: String

    public init(_ message: String) {
        self.message = message
    }

    public var body: some View {
        Label {
            Text(verbatim: message)
        } icon: {
            Image(systemName: "exclamationmark.triangle.fill")
        }
        .font(.callout)
        .foregroundStyle(Palette.danger)
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .background(Palette.danger.opacity(0.12), in: .rect(cornerRadius: 12))
        .accessibilityElement(children: .combine)
    }
}

/// A neutral notice ("Code sent", "Password changed").
public struct NoticeBanner: View {
    let message: LocalizedStringKey

    public init(_ message: LocalizedStringKey) {
        self.message = message
    }

    public var body: some View {
        Label(message, systemImage: "checkmark.circle.fill")
            .font(.callout)
            .foregroundStyle(Palette.success)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .background(Palette.success.opacity(0.12), in: .rect(cornerRadius: 12))
    }
}

/// Text fields on auth and settings forms.
public struct FieldStyle: ViewModifier {
    public init() {}

    public func body(content: Content) -> some View {
        content
            .padding(.horizontal, 14)
            .frame(minHeight: 48)
            .background(Palette.surfaceRaised, in: .rect(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.textSecondary.opacity(0.25)))
    }
}

extension View {
    public func fieldStyle() -> some View { modifier(FieldStyle()) }
}
