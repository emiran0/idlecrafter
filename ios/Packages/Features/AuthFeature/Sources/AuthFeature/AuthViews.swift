import AuthenticationServices
import Core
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
            SecureField(title, text: $text, prompt: Text(title).foregroundStyle(Palette.placeholder))
                .textContentType(.newPassword)
        } else {
            TextField(title, text: $text, prompt: Text(title).foregroundStyle(Palette.placeholder))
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
                    case .chooseName: ChooseNameView(model: model)
                    case .forgot: ForgotPasswordView(model: model)
                    case .reset: ResetPasswordView(model: model)
                    }
                }
        }
        .tint(Palette.accent)
        .onChange(of: model.path) { model.clearError() }
    }
}

/// A pushed form: the usual header with a column of fields.
private struct FormScreen<Content: View>: View {
    let title: LocalizedStringKey
    @ViewBuilder let content: Content

    var body: some View {
        GameScreen(Text(title), back: true, spacing: 14) { content.formColumn() }
    }
}

extension View {
    fileprivate func formColumn() -> some View {
        frame(maxWidth: 480).frame(maxWidth: .infinity)
    }
}

struct LoginView: View {
    @Bindable var model: AuthModel

    var body: some View {
        GameScroll(spacing: 14) {
            VStack(spacing: -26) {
                SceneView(key: nil, ambience: .embers)
                    .frame(height: 210)
                    .padding(4)
                    .panel(padding: 0)
                Text("IdleCrafter")
                    .font(Typography.display(38, relativeTo: .largeTitle))
                    .foregroundStyle(Palette.accentLight)
                    .lineLimit(1)
                    .minimumScaleFactor(0.6)
                    .padding(.horizontal, 22)
                    .padding(.vertical, 8)
                    .plate(.iron, step: 3)
                    .accessibilityAddTraits(.isHeader)
            }
            .padding(.bottom, 8)
            if model.didResetPassword {
                NoticeBanner("Password changed. Log in with your new password.")
            }
            TextField("Email or username", text: $model.identifier, prompt: Text("Email or username").foregroundStyle(Palette.placeholder))
                .textContentType(.username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.next)
                .fieldStyle()
                .accessibilityIdentifier("login.identifier")
            SecureField("Password", text: $model.password, prompt: Text("Password").foregroundStyle(Palette.placeholder))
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
            AppleButton(.signIn, model: model)
            Button("Create account") { model.path.append(.register) }
                .buttonStyle(.game(wide: true))
                .accessibilityIdentifier("login.register")
            Button("Forgot password?") { model.path.append(.forgot) }
                .font(.game(.callout))
                .foregroundStyle(Palette.accentLight)
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .frame(maxWidth: 520)
        .frame(maxWidth: .infinity)
        .background { PlankWall() }
        .font(.game(.body))
        .foregroundStyle(Palette.textPrimary)
        .toolbar(.hidden, for: .navigationBar)
    }
}

struct RegisterView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "Create account") {
            TextField("Username", text: $model.username, prompt: Text("Username").foregroundStyle(Palette.placeholder))
                .textContentType(.username)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .fieldStyle()
                .accessibilityIdentifier("register.username")
            Text("3–20 characters: a–z, 0–9 and _")
                .font(.game(.footnote))
                .foregroundStyle(Palette.textSecondary)
            TextField("Email", text: $model.email, prompt: Text("Email").foregroundStyle(Palette.placeholder))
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
                .font(.game(.footnote))
                .foregroundStyle(Palette.textSecondary)
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Create account", isLoading: model.isBusy) {
                Task { await model.register() }
            }
            .accessibilityIdentifier("register.submit")
            AppleButton(.signUp, model: model)
        }
    }
}

/// Apple's own button (its guidelines ask for it), cut to our corners.
struct AppleButton: View {
    let label: SignInWithAppleButton.Label
    let model: AuthModel
    @State private var signIn = AppleSignIn()

    init(_ label: SignInWithAppleButton.Label, model: AuthModel) {
        self.label = label
        self.model = model
    }

    var body: some View {
        SignInWithAppleButton(label) { request in
            signIn = AppleSignIn()
            signIn.prepare(request)
        } onCompletion: { result in
            let answer = Result {
                guard let apple = try result.get().credential as? ASAuthorizationAppleIDCredential else {
                    throw ASAuthorizationError(.invalidResponse)
                }
                return try signIn.credential(from: apple)
            }
            Task { await model.apple(answer) }
        }
        .signInWithAppleButtonStyle(.white)
        .frame(height: 46)
        // Fills the button's own rounded corners.
        .background(.white)
        .clipShape(NotchedRect(step: 3))
        .disabled(model.isBusy)
        .accessibilityIdentifier("apple")
    }
}

/// The last step for a new player who came with Apple.
struct ChooseNameView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "Choose your name") {
            Text("Other players see this name in chat, the market and the rankings.")
                .foregroundStyle(Palette.textSecondary)
            TextField("Username", text: $model.username, prompt: Text("Username").foregroundStyle(Palette.placeholder))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .submitLabel(.go)
                .onSubmit { Task { await model.createWithApple() } }
                .fieldStyle()
                .accessibilityIdentifier("apple.username")
            Text("3–20 characters: a–z, 0–9 and _")
                .font(.game(.footnote))
                .foregroundStyle(Palette.textSecondary)
            if let error = model.error { ErrorBanner(error) }
            PrimaryButton("Start playing", isLoading: model.isBusy) {
                Task { await model.createWithApple() }
            }
            .accessibilityIdentifier("apple.submit")
        }
    }
}

struct ForgotPasswordView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "Reset password") {
            Text("We'll email you a 6-digit code.")
                .foregroundStyle(Palette.textSecondary)
            TextField("Email", text: $model.email, prompt: Text("Email").foregroundStyle(Palette.placeholder))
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
    }
}

struct ResetPasswordView: View {
    @Bindable var model: AuthModel

    var body: some View {
        FormScreen(title: "New password") {
            Text("If an account exists for that email, a code is on its way.")
                .foregroundStyle(Palette.textSecondary)
            TextField("6-digit code", text: $model.code, prompt: Text("6-digit code").foregroundStyle(Palette.placeholder))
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
        GameScreen(Text("Verify your email"), spacing: 14) {
            Button("Later", action: onDone)
                .buttonStyle(.game())
                .accessibilityIdentifier("verify.later")
        } content: {
            Text("Enter the 6-digit code we emailed you. You can play without it; the market and chat need it.")
                .foregroundStyle(Palette.textSecondary)
            TextField("6-digit code", text: $model.code, prompt: Text("6-digit code").foregroundStyle(Palette.placeholder))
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
                .buttonStyle(.game(wide: true))
                .disabled(model.isBusy)
        }
        .onChange(of: model.verified) { if model.verified { onDone() } }
    }
}
