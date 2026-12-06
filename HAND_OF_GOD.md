# Hand of God for Starling (Android)

An unofficial port of **Hand of God**, the Forge 1.20.1 mod by **@onikoox**, to
[Starling](https://github.com/starling-client/starling), the Rust rewrite of Minecraft: Java Edition
that runs natively on Android. The mod is built into the APK: install it and the powers are there.

> All credit for the mod's design, art, sounds and effects goes to @onikoox. This port rewrites the code
> in Rust for Starling; the original is "All Rights Reserved".

## Install

1. Download `Starling-HandOfGod-<version>-arm64.apk` from the release page (64-bit ARM phones).
2. Open it and allow installing from this source if Android asks.
3. On first launch Starling downloads the Minecraft game data. Keep the app open until the title screen.
4. Create a world (Creative makes testing easier) and play.

If you had an older version, install over it: your worlds stay.

## Choosing a power

Every power uses your **empty main hand**: put nothing in the selected hotbar slot.

- **Ability wheel**: hold the middle mouse button (on touch: the `MMB (Pick)` button) and release it on a power.
- **Unlocking**: each power costs **30 XP levels** the first time. In Creative, or with `/hog op true`, all are free.
- **Combinations**: on the wheel, pick two powers to use both at once (each keeps its own keys). Up to 4 saved.
- The name of the chosen power shows in the top-left corner for a few seconds.

## Controls

Each power has its own key, as in the original mod. Choose the power on the wheel, then use its key.

| Power | Key | How to use |
|---|---|---|
| Celestial Manipulation | U | Look at the Sun (day) or the Moon (night), hold U to pull it into your hand. Aim and release to throw it. Sneak while releasing to put it back. |
| Telekinesis | Z | Look at a mob and hold: it floats in red energy and follows your aim. Release to throw. While holding: attack (left click) implodes it, use (right click) tears it apart. |
| Matter Manipulation | V | Look at a mob and tap: a finger snap turns it into dust. Sneak + V dusts everything around you. |
| Heat Vision | B | Hold: two beams from your eyes melt blocks, cut mobs in half and fell trees. |
| Super Speed | X | Tap to turn on: everything slows down five times while you move normally. Tap again to turn off. |
| Void | N | Look at a mob and tap: a flash erases it and burns its silhouette into the ground. Sneak + N: a cone. |
| Time Manipulation | H / G | Hold H to speed up the day. Tap G to set a marker; tap G again to rewind the world to it. With a marker set, dying rewinds time. |
| Reality Manipulation | Y | Look at the ground and hold: a wave rewrites the biome, ground and plants around you. |
| Electrokinesis | J | Look at the sky and hold to summon the storm: bolts fall around you, the last one hits your hand. Charged, you fly and each tap fires a bolt (10 per storm). Sneak + tap: chain lightning. Flying, look down and sneak + tap to dive. |

### On the phone (touch buttons)

Starling's on-screen controls can carry any key. Add a button for each power key you use (U, Z, V, B, X,
N, H, G, Y, J) and one for the **middle mouse button** (the wheel). Short taps work: a tap is enough for
Matter, Void, Super Speed and Electrokinesis bolts.

## Commands

| Command | What it does |
|---|---|
| `/hog reset` | Puts the Sun/Moon back in the sky, restores daylight and light |
| `/hog op true` | Unlocks every power for you (operators) |
| `/hog limpar_sombras` | Removes the silhouettes the Void burned into the ground |

`/handofgod` works the same as `/hog`.

## Language

The mod follows the game's language: **English** by default, **Portuguese (Brazil)** when the game is set
to it. Change it in Options → Language.

## Known differences from the original

- Built for Starling's renderer: some effects are approximations of the original shaders.
- The original's `/hog config` settings are not available yet: the port uses the original's defaults.

Report problems with a screenshot or a short video in the repository's issues.
