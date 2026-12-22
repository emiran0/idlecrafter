import AuthenticationServices
import Testing

import Core

struct AppleSignInTests {
    @Test func everySignInHasItsOwnNonce() {
        let a = AppleSignIn(), b = AppleSignIn()
        #expect(a.nonce.count == 64)
        #expect(a.nonce != b.nonce)
        #expect(a.hashedNonce.count == 64)
        #expect(a.hashedNonce != a.nonce)
        #expect(a.hashedNonce == a.hashedNonce.lowercased())
    }

    @Test func theRequestCarriesOnlyTheHash() {
        let signIn = AppleSignIn()
        let request = ASAuthorizationAppleIDProvider().createRequest()
        signIn.prepare(request)
        #expect(request.nonce == signIn.hashedNonce)
        #expect(request.requestedScopes == [.email])
    }

    @Test func closingTheSheetIsNoError() {
        #expect(AppleSignIn.error(ASAuthorizationError(.canceled)) == nil)
        #expect(AppleSignIn.error(ASAuthorizationError(.failed))?.code == "apple_invalid")
        #expect(AppleSignIn.error(AppError.offline) == .offline)
    }
}
