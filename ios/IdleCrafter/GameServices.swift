import AchievementsFeature
import APIClient
import ChatFeature
import CombatFeature
import Core
import Foundation
import FriendsFeature
import GameState
import LeaderboardFeature
import MarketFeature
import OpenAPIRuntime
import ProfileFeature
import Realtime

/// The features' service protocols over the generated client (IOS §4). A success case is
/// returned; any other documented or undocumented status becomes an `AppError` with the
/// server's stable `code` (`AppError(output:)`).
struct LiveGameService: StateService, GameActions {
    let client: Client

    func state() async throws -> GameResponse {
        let out = try await call { try await client.playerState() }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func setEnabled(instance: Int64, enabled: Bool) async throws -> GameResponse {
        let out = try await call {
            try await client.productionSetEnabled(path: .init(id: instance), body: .json(.init(enabled: enabled)))
        }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func queueJob(station: Int64, recipe: String, count: Int64) async throws -> GameResponse {
        let out = try await call {
            try await client.craftingQueueJob(path: .init(id: station), body: .json(.init(count: count, recipe: recipe)))
        }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func cancelJob(station: Int64, job: Int64) async throws -> GameResponse {
        let out = try await call { try await client.craftingCancelJob(path: .init(id: station, jobId: job)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func craftEquipment(key: String, tier: Int, instance: Int64?) async throws -> GameResponse {
        let out = try await call {
            try await client.craftingCraftEquipment(body: .json(.init(instance: instance, key: key, tier: Int32(tier))))
        }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func equip(instance: Int64) async throws -> GameResponse {
        let out = try await call { try await client.equipmentEquip(path: .init(id: instance)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func unequip(instance: Int64) async throws -> GameResponse {
        let out = try await call { try await client.equipmentUnequip(path: .init(id: instance)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func upgrade(instance: Int64) async throws -> GameResponse {
        let out = try await call { try await client.equipmentUpgrade(path: .init(id: instance)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func sell(item: String, qty: Int64) async throws -> GameResponse {
        let out = try await call { try await client.inventorySell(body: .json(.init(item: item, qty: qty))) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func use(item: String, qty: Int64) async throws -> GameResponse {
        let out = try await call { try await client.inventoryUseItem(path: .init(key: item), body: .json(.init(qty: qty))) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func claimQuest(key: String) async throws -> GameResponse {
        let out = try await call { try await client.questsClaim(path: .init(key: key)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func fight(biome: String, difficulty: String) async throws -> GameResponse {
        let out = try await call { try await client.combatFight(body: .json(.init(biome: biome, difficulty: difficulty))) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }
}

struct LiveFeatureServices: CombatService, AchievementsService, LeaderboardService, FriendsService, MarketService,
    ProfileService
{
    let client: Client

    // MARK: Combat

    func biomes() async throws -> BiomesView {
        let out = try await call { try await client.combatBiomes() }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    // MARK: Achievements

    func list() async throws -> [AchievementView] {
        let out = try await call { try await client.achievementsList() }
        if case .ok(let r) = out { return try r.body.json.achievements }
        throw AppError(output: out)
    }

    // MARK: Leaderboard

    func page(cursor: String?) async throws -> (entries: [LeaderboardEntry], next: String?) {
        let out = try await call { try await client.leaderboardPage(query: .init(cursor: cursor, limit: 50)) }
        if case .ok(let r) = out {
            let page = try r.body.json
            return (page.entries, page.nextCursor)
        }
        throw AppError(output: out)
    }

    func me() async throws -> MyRank {
        let out = try await call { try await client.leaderboardMe() }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    // MARK: Friends

    func friends() async throws -> [FriendView] {
        let out = try await call { try await client.friendsList() }
        if case .ok(let r) = out { return try r.body.json.friends }
        throw AppError(output: out)
    }

    func requests() async throws -> (incoming: [FriendRequest], outgoing: [FriendRequest]) {
        let out = try await call { try await client.friendsRequests() }
        if case .ok(let r) = out {
            let body = try r.body.json
            return (body.incoming, body.outgoing)
        }
        throw AppError(output: out)
    }

    func send(username: String) async throws -> Bool {
        let out = try await call { try await client.friendsSend(body: .json(.init(username: username))) }
        switch out {
        case .ok: return true
        case .created: return false
        default: throw AppError(output: out)
        }
    }

    func accept(_ id: String) async throws {
        let out = try await call { try await client.friendsAccept(path: .init(id: id)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    func decline(_ id: String) async throws {
        let out = try await call { try await client.friendsDecline(path: .init(id: id)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    func cancel(_ id: String) async throws {
        let out = try await call { try await client.friendsCancel(path: .init(id: id)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    func remove(userID: String) async throws {
        let out = try await call { try await client.friendsRemove(path: .init(userId: userID)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    // MARK: Market

    func browse(item: String?, cursor: String?) async throws -> (entries: [BrowseEntry], next: String?) {
        let out = try await call { try await client.marketBrowse(query: .init(item: item, cursor: cursor, limit: 50)) }
        if case .ok(let r) = out {
            let page = try r.body.json
            return (page.listings, page.nextCursor)
        }
        throw AppError(output: out)
    }

    func history(item: String) async throws -> [PriceDay] {
        let out = try await call { try await client.marketHistory(query: .init(item: item)) }
        if case .ok(let r) = out { return try r.body.json.days }
        throw AppError(output: out)
    }

    func mine() async throws -> (listings: [ListingView], trades: [MyTrade]) {
        let out = try await call { try await client.marketMe() }
        if case .ok(let r) = out {
            let body = try r.body.json
            return (body.listings, body.trades)
        }
        throw AppError(output: out)
    }

    func create(item: String?, qty: Int64?, instance: Int64?, unitPrice: Int64) async throws -> GameResponse {
        let out = try await call {
            try await client.marketCreate(body: .json(.init(instance: instance, item: item, qty: qty, unitPrice: unitPrice)))
        }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func cancel(listing: String) async throws -> GameResponse {
        let out = try await call { try await client.marketCancel(path: .init(id: listing)) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    func buy(listing: String, qty: Int64) async throws -> GameResponse {
        let out = try await call { try await client.marketBuy(path: .init(id: listing), body: .json(.init(qty: qty))) }
        if case .ok(let r) = out { return try r.body.json }
        throw AppError(output: out)
    }

    // MARK: Profile

    func me() async throws -> Me {
        try await LiveAuthService.me(client: client)
    }

    func changePassword(current: String, new: String) async throws -> Credentials {
        let out = try await call {
            try await client.accountChangePassword(body: .json(.init(currentPassword: current, newPassword: new)))
        }
        if case .ok(let r) = out { return Credentials(try r.body.json) }
        throw AppError(output: out)
    }

    func deleteAccount(_ proof: DeletionProof) async throws {
        let body: Components.Schemas.DeleteAccountRequest =
            switch proof {
            case .password(let password): .init(password: password)
            case .apple(let a):
                .init(apple: .init(
                    authorizationCode: a.authorizationCode, identityToken: a.identityToken, nonce: a.nonce))
            }
        let out = try await call { try await client.accountDeleteAccount(body: .json(body)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }
}

/// Chat reads over HTTP; sending goes over the socket (`chat.send`, D41).
struct LiveChatService: ChatService {
    let client: Client
    let realtime: RealtimeClient

    func history(before: Int64?) async throws -> (messages: [ChatMessage], nextBefore: Int64?) {
        let out = try await call { try await client.chatHistory(query: .init(before: before, limit: 50)) }
        if case .ok(let r) = out {
            let page = try r.body.json
            return (page.messages, page.nextBefore)
        }
        throw AppError(output: out)
    }

    func mutes() async throws -> [MutedUser] {
        let out = try await call { try await client.chatMutes() }
        if case .ok(let r) = out { return try r.body.json.mutes }
        throw AppError(output: out)
    }

    func mute(userID: String) async throws {
        let out = try await call { try await client.chatMute(body: .json(.init(userId: userID))) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    func unmute(userID: String) async throws {
        let out = try await call { try await client.chatUnmute(path: .init(userId: userID)) }
        if case .noContent = out { return }
        throw AppError(output: out)
    }

    func report(messageID: Int64, reason: String, note: String?) async throws {
        guard let reason = Components.Schemas.ReportReason(rawValue: reason) else { throw AppError.unexpected("reason") }
        let out = try await call {
            try await client.chatReport(body: .json(.init(messageId: messageID, note: note, reason: reason)))
        }
        if case .created = out { return }
        throw AppError(output: out)
    }

    func send(text: String, ref: String) async throws {
        do {
            try await realtime.send(type: "chat.send", data: .object(["text": .string(text)]), ref: ref)
        } catch {
            throw AppError.offline
        }
    }
}

/// Network and transport failures as `AppError`.
private func call<T>(_ body: () async throws -> T) async throws -> T {
    do {
        return try await body()
    } catch {
        throw AppError(error)
    }
}
