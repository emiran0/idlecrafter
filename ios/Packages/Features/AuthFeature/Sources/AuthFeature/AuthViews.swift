import DesignSystem
import SwiftUI

extension EnvironmentValues {
    /// Whether new-password fields ask iOS for a strong password (default). UI tests turn it
    /// off: the "Use Strong Password?" panel can reopen and swallow typed text (D45). iOS offers
    /// it for any secure field after a username field, so with this off the field is plain text.
    @Entry public var suggestsStrongPasswords = true
}

/// A new-password field: secure, with iOS's strong-password suggestion, unless UI tests turned
/// that off (`suggestsStrongPasswords`).
struct NewPasswordField: View {
    let title: LocalizedStringKey
    @Binding var text: String
    @Environment(\.suggestsStrongPasswords) private var suggestsStrongPasswords

    var body: some View {
        if suggestsStrongPasswords {
            SecureField(title, text: $text)
                .textContentType(.newPassword)
        } else {
            TextField(title, text: $text)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
        }
    }
}

/// Entry point before sign-in: login, with register and password reset pushed on top.
public struct AuthFlowView: View {
    @Bindable var model: AuthModel

    public init(model: AuthModel) {
        self.model = model
    }

    public var body: some View {
        NavigationStack(path: $model.path) {
            LoginView(model: model)
                .navigationDestination(for: AuthModel.Screen.self) { screen in
                    switch screen {
                    case .register: RegisterView(model: model)
                    case .forgot: ForgotPasswordView(model: model)
                    case .reset: ResetPasswordView(model: model)
                    }
                }
        }
        .tint(Palette.accent)
        .onChange(of: model.path) { model.clearError() }
    }
}

private struct FormScreen<Content: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder let content: Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text(title)
                    .font(Typography.display(30))
                    .foregroundStyle(Palette.textPrimary)
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, 8)
                content
            }
            .padding(24)
            .frame(maxWidth: 480)
            .frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Palette.surface.ignoresSafeArea())
    }
}

struct LoginView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "IdleCrafter") {
            if model.didResetPassword {
                NoticeBanner("Password changed. Log in with your new password.")
            }
            TextField("Email or username", text: $model.identifier)
                .textContentType(.username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.next)
                .fieldStyle()
                .accessibilityIdentifier("login.identifier")
            SecureField("Password", text: $model.password)
                .textContentType(.password)
                .submitLabel(.go)
                .onSubmit { Task { await model.logIn() } }
                .fieldStyle()
                .accessibilityIdentifier("login.password")
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Log in", isLoading: model.isBusy) {
                Task { await model.logIn() }
            }
            .disabled(!model.canLogIn)
            .accessibilityIdentifier("login.submit")
            HStack {
                Button("Forgot password?") { model.path.append(.forgot) }
                Spacer()
                Button("Create account") { model.path.append(.register) }
                    .accessibilityIdentifier("login.register")
            }
            .font(.callout)
        }
        .toolbar(.hidden, for: .navigationBar)
    }
}

struct RegisterView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "Create account") {
            TextField("Username", text: $model.username)
                .textContentType(.username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .fieldStyle()
                .accessibilityIdentifier("register.username")
            Text("3–20 characters: a–z, 0–9 and _")
                .font(.footnote)
                .foregroundStyle(Palette.textSecondary)
            TextField("Email", text: $model.email)
                .textContentType(.emailAddress)
                .keyboardType(.emailAddress)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .fieldStyle()
                .accessibilityIdentifier("register.email")
            NewPasswordField(title: "Password", text: $model.password)
                .fieldStyle()
                .accessibilityIdentifier("register.password")
            Text("At least 10 characters")
                .font(.footnote)
                .foregroundStyle(Palette.textSecondary)
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Create account", isLoading: model.isBusy) {
                Task { await model.register() }
            }
            .accessibilityIdentifier("register.submit")
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct ForgotPasswordView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "Reset password") {
            Text("We'll email you a 6-digit code.")
                .foregroundStyle(Palette.textSecondary)
            TextField("Email", text: $model.email)
                .textContentType(.emailAddress)
                .keyboardType(.emailAddress)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .fieldStyle()
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Send code", isLoading: model.isBusy) {
                Task { await model.requestReset() }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct ResetPasswordView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "New password") {
            Text("If an account exists for that email, a code is on its way.")
                .foregroundStyle(Palette.textSecondary)
            TextField("6-digit code", text: $model.code)
                .textContentType(.oneTimeCode)
                .keyboardType(.numberPad)
                .fieldStyle()
            NewPasswordField(title: "New password", text: $model.newPassword)
                .fieldStyle()
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Set password", isLoading: model.isBusy) {
                Task { await model.resetPassword() }
            }
        }
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// Enter the emailed code. Shown after registering, and from the app while unverified.
public struct VerifyEmailView: View {
    @Bindable var model: VerifyEmailModel
    let onDone: () -> Void

    public init(model: VerifyEmailModel, onDone: @escaping () -> Void) {
        self.model = model
        self.onDone = onDone
    }

    public var body: some View {
        NavigationStack {
            FormScreen(title: "Verify your email") {
                Text("Enter the 6-digit code we emailed you. You can play without it; the market and chat need it.")
                    .foregroundStyle(Palette.textSecondary)
                TextField("6-digit code", text: $model.code)
                    .textContentType(.oneTimeCode)
                    .keyboardType(.numberPad)
                    .fieldStyle()
                    .accessibilityIdentifier("verify.code")
                if let error = model.error { ErrorBanner(error) }
                if model.codeSent { NoticeBanner("A new code is on its way.") }
                PrimaryButton("Verify", isLoading: model.isBusy) {
                    Task { await model.verify() }
                }
                Button("Send a new code") { Task { await model.resend() } }
                    .font(.callout)
                    .disabled(model.isBusy)
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Later", action: onDone)
                        .accessibilityIdentifier("verify.later")
                }
            }
        }
        .onChange(of: model.verified) { if model.verified { onDone() } }
    }
}
