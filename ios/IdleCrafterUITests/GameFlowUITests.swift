import XCTest

/// The main game flows against a live backend with the fast UI-test content (IOS §9, D45):
/// the first three tutorial quests, then cook, eat and fight.
final class GameFlowUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// Craft a pickaxe → claim → run it until 25 stone → claim → quick-sell 10 → claim.
    @MainActor
    func testFirstThreeTutorialQuests() throws {
        try XCTSkipUnless(UITest.liveBackend, "needs a local backend (ios/scripts/ui-backend.sh)")
        let app = UITest.launch()
        UITest.register(app)

        // 1. A Real Tool: craft the pickaxe from the starting stone.
        UITest.openSkill("mining", app: app)
        let craft = app.buttons["craft.mining.pickaxe.1"]
        UITest.scrollTo(craft, in: app)
        UITest.tapWhenReady(craft, timeout: 10)
        UITest.claimQuest(app, timeout: 20)

        // 2. Strike the Rock: run the pickaxe (usable a moment after crafting).
        UITest.openSkill("mining", app: app)
        let toggle = app.switches["producer.toggle.mining.pickaxe"]
        UITest.scrollTo(toggle, in: app)
        // The pickaxe is usable a moment after crafting; until then the server refuses.
        let on = NSPredicate(format: "value == '1' OR value == 1")
        var running = false
        for _ in 0..<5 where !running {
            UITest.tapWhenReady(toggle, timeout: 15)
            // The element can span the row: tap the switch itself, at the trailing edge.
            if toggle.value as? String != "1" {
                toggle.coordinate(withNormalizedOffset: CGVector(dx: 0.95, dy: 0.5)).tap()
            }
            running = XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: on, object: toggle)], timeout: 5) == .completed
        }
        XCTAssertTrue(running, "the pickaxe never started")
        // Production settles on the next request: the quest card waits for a sync.
        claimWithResyncs(app, timeout: 180)

        // 3. First Sale: quick-sell 10 stone.
        UITest.tab("home", app).tap()
        // Tapping a running producer opens its skill.
        let bench = app.buttons["home.producer.mining.pickaxe"]
        UITest.scrollTo(bench, in: app)
        bench.tap()
        XCTAssertTrue(app.switches["producer.toggle.mining.pickaxe"].waitForExistence(timeout: 10))
        // Another one replaces that page.
        UITest.tab("home", app).tap()
        let hands = app.buttons["home.producer.core.player_hands"]
        UITest.scrollTo(hands, in: app)
        hands.tap()
        XCTAssertTrue(app.switches["producer.toggle.core.player_hands"].waitForExistence(timeout: 10))
        UITest.tab("home", app).tap()
        let bag = app.buttons["home.inventory"]
        UITest.scrollTo(bag, in: app)
        bag.tap()
        let stone = app.buttons["inventory.item.mining.stone"]
        UITest.scrollTo(stone, in: app)
        stone.tap()
        // Typed, not stepped: the quantity field takes a number (device-check follow-up).
        let qty = app.descendants(matching: .any)["item.sellQty"].textFields.firstMatch
        XCTAssertTrue(qty.waitForExistence(timeout: 5))
        // Holding + keeps counting.
        let plus = app.descendants(matching: .any)["item.sellQty"].buttons["Increase"]
        plus.press(forDuration: 1.5)
        let held = Int(qty.value as? String ?? "") ?? 0
        XCTAssertGreaterThan(held, 3)
        plus.tap()
        XCTAssertEqual(qty.value as? String, String(held + 1), "a tap is one step")
        // Holding up to the maximum disables the button under the finger: it must not carry on
        // by itself once it is enabled again (new stone arrives, or −).
        plus.press(forDuration: 6)
        let most = Int(qty.value as? String ?? "") ?? 0
        app.descendants(matching: .any)["item.sellQty"].buttons["Decrease"].tap()
        sleep(2)
        XCTAssertEqual(qty.value as? String, String(most - 1))
        qty.tap()
        // Focusing selects the number, so typing replaces it.
        qty.typeText("10")
        XCTAssertEqual(qty.value as? String, "10")
        // Put the number pad away (it covers Sell at the sheet's half height).
        UITest.tapWhenReady(app.buttons["quantity.done"], timeout: 5)
        let sell = app.buttons["item.sell"]
        UITest.scrollTo(sell, in: app)
        UITest.tapWhenReady(sell, timeout: 5)
        XCTAssertTrue(app.staticTexts["Sold 10."].waitForExistence(timeout: 10))
        app.buttons["Close"].tap()
        app.buttons["Done"].tap()
        // The quest is at the top of Home, the inventory at the bottom.
        app.swipeDown()
        app.swipeDown()
        claimWithResyncs(app, timeout: 30)
    }

    /// Cook grilled trout on the stove, eat one, fight in the forest and see the result.
    @MainActor
    func testCookEatAndFight() throws {
        try XCTSkipUnless(UITest.liveBackend, "needs a local backend (ios/scripts/ui-backend.sh)")
        let app = UITest.launch()
        UITest.register(app)

        // Cook: the UI-test starting kit has a stove and three trout.
        UITest.openSkill("cooking", app: app)
        let add = app.buttons["station.add.cooking.stove"]
        UITest.scrollTo(add, in: app)
        UITest.tapWhenReady(add, timeout: 10)
        app.buttons["recipe.cooking.grilled_trout"].tap()
        app.buttons["recipe.queue"].tap()

        // Eat: Home offers the best meal once one is cooked (the job finishes on its own).
        UITest.tab("home", app).tap()
        let eat = app.buttons["home.eat"]
        let appeared = XCTWaiter().wait(
            for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "exists == true"), object: eat)], timeout: 60)
        if appeared != .completed {
            // Pull to refresh if the timer-based resync hasn't landed yet.
            app.swipeDown()
        }
        UITest.tapWhenReady(eat, timeout: 30)

        // Fight in the forest and skip to the result.
        UITest.tab("combat", app).tap()
        let forest = app.buttons["combat.biome.forest"]
        UITest.tapWhenReady(forest, timeout: 15)
        let fight = app.buttons["combat.fight"]
        UITest.scrollTo(fight, in: app)
        fight.tap()
        let skip = app.buttons["battle.skip"]
        if skip.waitForExistence(timeout: 10) { skip.tap() }
        let result = app.staticTexts["battle.result"]
        XCTAssertTrue(result.waitForExistence(timeout: 10))
        XCTAssertTrue(["Victory!", "Defeated"].contains(result.label), result.label)
    }

    /// Profile → Encyclopaedia → an entry → one of its materials, then back the same way.
    @MainActor
    func testEncyclopediaLinks() throws {
        try XCTSkipUnless(UITest.liveBackend, "needs a local backend (ios/scripts/ui-backend.sh)")
        let app = UITest.launch()
        UITest.register(app)
        app.buttons["profile"].tap()
        let encyclopedia = app.buttons["profile.encyclopedia"]
        UITest.scrollTo(encyclopedia, in: app)
        encyclopedia.tap()

        let equipment = app.buttons["Equipment"]
        XCTAssertTrue(equipment.waitForExistence(timeout: 5))
        equipment.tap()
        let row = app.buttons["encyclopedia.row.mining.pickaxe"]
        UITest.scrollTo(row, in: app)
        row.tap()
        let pickaxe = app.descendants(matching: .any)["encyclopedia.entry.mining.pickaxe"]
        XCTAssertTrue(pickaxe.waitForExistence(timeout: 5), "the entry's page didn't open")

        let material = app.buttons["encyclopedia.link.mining.stone"].firstMatch
        UITest.scrollTo(material, in: app)
        material.tap()
        let stone = app.descendants(matching: .any)["encyclopedia.entry.mining.stone"]
        XCTAssertTrue(stone.waitForExistence(timeout: 5), "the material's page didn't open")

        app.buttons["Back"].firstMatch.tap()
        XCTAssertTrue(pickaxe.waitForExistence(timeout: 5))
        app.buttons["Back"].firstMatch.tap()
        XCTAssertTrue(row.waitForExistence(timeout: 5))
        app.buttons["Back"].firstMatch.tap()
        XCTAssertTrue(encyclopedia.waitForExistence(timeout: 5))
    }

    /// Waits for Home's claim button. Production only shows up when the state is read again
    /// (settle on read, no polling), so the app goes to the background and back now and then:
    /// returning to the foreground syncs (IOS §5).
    @MainActor
    private func claimWithResyncs(_ app: XCUIApplication, timeout: TimeInterval) {
        UITest.tab("home", app).tap()
        let claim = app.buttons["quest.claim"]
        let deadline = Date().addingTimeInterval(timeout)
        while !claim.waitForExistence(timeout: 10) && Date() < deadline {
            XCUIDevice.shared.press(.home)
            app.activate()
        }
        UITest.claimQuest(app, timeout: 10)
    }
}
