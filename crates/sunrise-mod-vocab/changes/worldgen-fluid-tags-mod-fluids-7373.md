# Fluid tags in world generation resolve a mod's world fluids

World generation's fluid tags resolve their entries against the whole fluid registry, as `TagLoader` does for `Registries.FLUID`: a tag (`data/<ns>/tags/fluid/`) may name a mod's `world` fluid and its `flowing_` form, in a tag of the mod's namespace, `c:` or `minecraft:` (`minecraft:water`, `minecraft:lava`). Before, only vanilla's five fluids resolved: a tag naming a mod fluid logged `names what is missing` and, with a required entry, was dropped from world generation, so a `minecraft:water` that named a mod fluid lost vanilla's own entries too. A required entry naming a fluid nobody registered is still refused, and vanilla's tags keep their entries and order.

A mod that set `"required": false` on every mod fluid entry to keep its tag can drop the flag.
