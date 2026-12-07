import Core
import Foundation

extension ContentBundle {
    /// A tiny bundle for SwiftUI previews and tests. Made-up entries in the content schema
    /// (CONTENT §3), never shipped data: the app always reads the real bundle from the server.
    public static let fixture: ContentBundle = {
        let json = #"""
        {"version":"fixture","config":{
           "equipment_slots":["weapon","chest"],"stats":["hp","attack","defence","speed","crit_chance","crit_mult"],
           "combat":{"category":"combat"},"market":{"quick_sell_mult":1.0,"max_unit_price":1000000},
           "chat":{"max_len":300}},
         "entries":{
          "category":[
            {"key":"mining","name":"Mining","icon":"category.mining","level_curve":{"kind":"table","xp":[0,100,300]}},
            {"key":"cooking","name":"Cooking","level_curve":{"kind":"geometric","first":50,"ratio":2,"max_level":4}},
            {"key":"combat","name":"Combat","level_curve":{"kind":"table","xp":[0,100]}}],
          "item":[
            {"key":"mining.stone","name":"Stone","category":"mining","gold_value":1,"tags":["rock"]},
            {"key":"mining.ore","name":"Ore","category":"mining","gold_value":4,"tags":["ore"]},
            {"key":"mining.bar","name":"Bar","category":"mining","gold_value":10},
            {"key":"cooking.stew","name":"Stew","category":"cooking","gold_value":6,"tags":["meal"]},
            {"key":"quest.gem","name":"Gem","category":"mining","untradable":true,"tags":["quest_material"]}],
          "equipment":[
            {"key":"mining.pick","name":"Pick","kind":"tool","category":"mining","max_instances":1,
             "tiers":[{"tier":1,"craft":{"inputs":{"mining.stone":10},"seconds":1}},
                      {"tier":2,"level_req":2,"craft":{"inputs":{"mining.bar":5},"seconds":5}}]},
            {"key":"mining.forge","name":"Forge","kind":"station","category":"mining",
             "tiers":[{"tier":1,"queue_slots":2,"craft":{"inputs":{"mining.stone":20},"seconds":2}}]},
            {"key":"combat.sword","name":"Sword","kind":"weapon","slot":"weapon","category":"combat",
             "upgrade_table":"weapons.standard",
             "tiers":[{"tier":1,"stats":{"attack":5},"craft":{"inputs":{"mining.bar":3},"seconds":3}}]}],
          "producer":[
            {"equipment":"mining.pick","tier":1,"tick_seconds":5,"storage_cap":500,
             "outputs":[{"item":"mining.stone","chance":0.5,"qty":1},{"item":"mining.ore","chance":0.25,"qty":1}]}],
          "recipe":[
            {"key":"mining.bar","station":"mining.forge","inputs":{"mining.ore":2},"outputs":{"mining.bar":1},"seconds":4},
            {"key":"cooking.stew","station":"mining.forge","level_req":{"cooking":2},"inputs":{"mining.ore":1},"outputs":{"cooking.stew":1},"seconds":3}],
          "consumable":[{"item":"cooking.stew","effects":[{"kind":"restore_energy","amount":10},
             {"kind":"stat_mod","stat":"attack","op":"mul","value":1.05,"duration_seconds":600}]}],
          "biome":[{"key":"forest","name":"Forest","unlock":{"level":{"combat":1}},
             "difficulties":[{"key":"normal","energy":5},{"key":"hard","energy":8,"unlock":{"level":{"combat":2}}}],
             "monsters":[{"monster":"forest.slime","weight":1}]}],
          "monster":[{"key":"forest.slime","name":"Slime","level":1,"stats":{"hp":20,"attack":3},"xp":8,"loot":"forest.slime"}],
          "loot_table":[{"key":"forest.slime","gold":{"min":1,"max":2},"drops":[{"item":"mining.ore","chance":0.5,"qty":[1,1]}]}],
          "quest_group":[{"key":"tutorial","name":"Tutorial","order":1},{"key":"guide","name":"Guide","order":2}],
          "quest":[
            {"key":"q.one","group":"tutorial","title":"First Pick","text":"Craft a pick.",
             "objectives":[{"kind":"craft_items","item":"mining.pick","qty":1}],"rewards":{"gold":10,"xp":{"mining":50}}},
            {"key":"q.two","group":"tutorial","title":"Dig","text":"Produce stone.",
             "objectives":[{"kind":"produce_items","item":"mining.stone","qty":25}],"rewards":{"items":{"mining.ore":2}}},
            {"key":"q.three","group":"guide","title":"Hoard","text":"Sell stone.",
             "objectives":[{"kind":"sell_items","item":"mining.stone","qty":10}],"rewards":{"gold":5}}],
          "achievement":[{"key":"mining.digger","name":"Digger","category":"mining","stat":"produced:mining.stone",
             "tiers":[{"at":10,"xp":5},{"at":100,"xp":50}]}]},
         "icons":{"mining.stone":"http://localhost:8080/assets/aaa.png"}}
        """#
        // A literal written above; decoding can't fail unless it is edited badly.
        return try! JSONDecoder().decode(ContentBundle.self, from: Data(json.utf8))
    }()
}
